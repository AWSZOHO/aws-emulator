// SPDX-License-Identifier: CC0-1.0

//! What the NETWORK ACL of a subnet does to a packet a program inside one instance's guest
//! sends to another machine of the account, driven through the one seam a program of a guest
//! runs through (`run_in_instance_guest`, which is what the agent inside a guest delivers a
//! script to), over a network built through this service's own API (`ec2Query`, through the
//! crate's shared [`super::ec2_query`] harness).
//!
//! RULE: a network ACL filters traffic at the EDGE of the subnet it is associated with, in each
//! direction separately and WITHOUT tracking a connection — the first entry matching the packet
//! in ascending rule-number order decides it, a packet no entry matches is denied, and the two
//! directions are two independent sets of rules — while a security group on an interface DOES
//! track it, so the reply to a request a group admitted comes back whatever that group's own
//! outbound rules say. A packet an ACL denies is DROPPED: nothing comes back at all, so the
//! client ends at its own deadline (curl's exit 28) rather than at a refusal (7).
//!
//! The rows differ along what the rule generalises over: WHICH of two contradicting entries
//! carries the lower rule number, WHICH direction and WHICH of the two subnets the deny is
//! written in (the request's way out, its way in, and either leg of the REPLY), what the entry
//! names (its protocol, its port range, its address range), whether an ACL holds any matching
//! entry at all, whether the packet crosses a subnet boundary in the first place, and the
//! security group's own tracking of the connection beside all of it. No row is the
//! specification.
//!
//! Nothing waits a fixed time for a state the clock owes: the guests' boots are looked for AGAIN
//! until the API reports them, under a deadline far past the service's own transition span.

use std::time::{Duration, Instant};

use base64::Engine as _;
use ec2::ops::types::{NetworkAclEntry, PortRange};
use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, EPHEMERAL_PORT_RANGE, ImageSpec, TRANSITION_DELAY,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element};
use super::wire::{Param, child_text, document, param, set_items};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The network the rows are built in: one VPC with a subnet for the client and one for the
/// server, in two availability zones.
const VPC_CIDR: &str = "10.71.0.0/16";
const CLIENT_SUBNET_CIDR: &str = "10.71.10.0/24";
const SERVER_SUBNET_CIDR: &str = "10.71.11.0/24";

/// A range of the VPC no machine of these rows sits in, for the row whose deny entry names
/// somebody else's addresses.
const UNUSED_SUBNET_CIDR: &str = "10.71.12.0/24";

/// Every IPv4 address, which an entry that narrows nothing names.
const EVERY_ADDRESS: &str = "0.0.0.0/0";

/// The protocol numbers an entry names: TCP, which the probe is carried over, and UDP, which it
/// is not ("the protocol number. A value of `-1` means all protocols",
/// `NetworkAclEntry$Protocol`).
const TCP: &str = "6";
const UDP: &str = "17";

/// Every protocol, the value that stands for all of them (same member).
const EVERY_PROTOCOL: &str = "-1";

/// The two actions an entry can take (`smithy_query(query="shape",shape="RuleAction")`).
const ALLOW: &str = "allow";
const DENY: &str = "deny";

/// The port the server its own program installs listens on, and a port nothing listens on that
/// a row's entry names instead.
const SERVED_PORT: u16 = 80;
const OTHER_PORT: u16 = 8_080;

/// The marker the server machines' own program writes into the document they serve, so a body
/// that came off one of those machines can be told from anything else.
const MARKER: &str = "served-behind-the-acl-91f3";

/// The document root the Amazon Linux family's web server serves out of.
const DOCUMENT_ROOT: &str = "/var/www/html";

/// The exit statuses the client answers with, as the curl manual's exit codes name them and as
/// the workspace's one reading of that client exports them.
const FETCHED: i32 = 0;
const TIMED_OUT: i32 = ::service_common::instance_metadata_service::OPERATION_TIMED_OUT;

/// What `%{http_code}` writes for a transfer that was never answered.
const NO_STATUS: &str = "000";

/// How long a row waits for a state the clock owes, and how often it looks again. Generous on
/// purpose: the deadline is only here so a failure is a failure rather than a hang.
fn deadline() -> Duration {
    TRANSITION_DELAY * 60
}

/// One successful call of `action`, as its body.
async fn ok_body(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One emulator over its own engine, with one AMI of the calling account seeded the way a
/// register operation would store it.
fn emulator() -> (
    MultiServiceRouter,
    std::sync::Arc<engine::InMemoryEngine>,
    String,
) {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = {
        let store = engine.state::<Ec2State>();
        let mut guard = store.lock();
        guard.insert_image(ImageSpec {
            name: "al2023-ami-2023.6.20241111.0-kernel-6.1-x86_64".to_string(),
            ..ImageSpec::default()
        })
    };
    (router, engine, image_id)
}

/// The VPC `CreateVpc` makes for `cidr_block`.
async fn create_vpc(case: &str, router: &MultiServiceRouter, cidr_block: &str) -> String {
    let body = ok_body(case, router, "CreateVpc", &[param("CidrBlock", cidr_block)]).await;
    element(&body, "vpcId").unwrap_or_else(|| panic!("CreateVpc answered no vpcId: {body}"))
}

/// The subnet `CreateSubnet` makes in `vpc_id`, in the zone `zone`.
async fn create_subnet(
    case: &str,
    router: &MultiServiceRouter,
    vpc_id: &str,
    cidr_block: &str,
    zone: &str,
) -> String {
    let body = ok_body(
        case,
        router,
        "CreateSubnet",
        &[
            param("VpcId", vpc_id),
            param("CidrBlock", cidr_block),
            param("AvailabilityZone", zone),
        ],
    )
    .await;
    element(&body, "subnetId").unwrap_or_else(|| panic!("CreateSubnet answered no subnetId: {body}"))
}

/// One security group of `vpc_id`, so the two machines' interfaces are judged by rules of their
/// own rather than by one group they share.
async fn create_group(
    case: &str,
    router: &MultiServiceRouter,
    vpc_id: &str,
    name: &str,
) -> String {
    let body = ok_body(
        case,
        router,
        "CreateSecurityGroup",
        &[
            param("VpcId", vpc_id),
            param("GroupName", name),
            param("GroupDescription", "a group of the ACL rows"),
        ],
    )
    .await;
    element(&body, "groupId")
        .unwrap_or_else(|| panic!("CreateSecurityGroup answered no groupId: {body}"))
}

/// Admit TCP `port` from `source_cidr` on the security group `group_id`.
async fn admit(case: &str, router: &MultiServiceRouter, group_id: &str, source_cidr: &str, port: u16) {
    ok_body(
        case,
        router,
        "AuthorizeSecurityGroupIngress",
        &[
            param("GroupId", group_id),
            param("IpPermissions.1.IpProtocol", "tcp"),
            param("IpPermissions.1.FromPort", &port.to_string()),
            param("IpPermissions.1.ToPort", &port.to_string()),
            param("IpPermissions.1.IpRanges.1.CidrIp", source_cidr),
        ],
    )
    .await;
}

/// One instance launched in `subnet_id` with the group `group_id` and `user_data` as its own
/// program — answered as its id and its private address.
async fn launch(
    case: &str,
    router: &MultiServiceRouter,
    image_id: &str,
    subnet_id: &str,
    group_id: &str,
    user_data: Option<&str>,
) -> (String, String) {
    let mut params = vec![
        param("ImageId", image_id),
        param("InstanceType", "t3.micro"),
        param("MinCount", "1"),
        param("MaxCount", "1"),
        param("SubnetId", subnet_id),
        param("SecurityGroupId.1", group_id),
    ];
    if let Some(user_data) = user_data {
        params.push(param(
            "UserData",
            &base64::engine::general_purpose::STANDARD.encode(user_data),
        ));
    }
    let body = ok_body(case, router, "RunInstances", &params).await;
    let instance_id = element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances answered no instance: {body}"));
    let private_ip = element(&body, "privateIpAddress").unwrap_or_else(|| {
        panic!("case {case:?}: the launch must report the instance's own address: {body}")
    });
    (instance_id, private_ip)
}

/// Look at the instance through the API until its guest has BOOTED — which is the write that
/// runs its user-data program — so a probe is made against a machine that is really up.
async fn await_boot(
    case: &str,
    router: &MultiServiceRouter,
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    instance_id: &str,
) {
    let give_up = Instant::now() + deadline();
    loop {
        ok_body(
            case,
            router,
            "DescribeInstances",
            &[param("InstanceId.1", instance_id)],
        )
        .await;
        let booted = {
            let store = engine.state::<Ec2State>();
            let guard = store.lock();
            guard
                .instances
                .get(instance_id)
                .is_some_and(|instance| !instance.boots.is_empty())
        };
        if booted {
            return;
        }
        assert!(
            Instant::now() < give_up,
            "case {case:?}: the guest of {instance_id} never came up"
        );
        tokio::time::sleep(TRANSITION_DELAY / 10).await;
    }
}

/// ONE entry a row writes onto the network ACL it builds.
#[derive(Debug, Clone, Copy)]
struct Entry {
    /// "The rule number for the entry" (`CreateNetworkAclEntryRequest$RuleNumber`), which is
    /// what decides WHICH matching entry applies.
    rule_number: i32,
    /// "Indicates whether this is an egress rule" (`$Egress`).
    egress: bool,
    /// "The protocol number" (`$Protocol`).
    protocol: &'static str,
    /// "Indicates whether to allow or deny the traffic that matches the rule" (`$RuleAction`).
    action: &'static str,
    /// "The IPv4 network range to allow or deny, in CIDR notation" (`$CidrBlock`).
    cidr: &'static str,
    /// "The range of ports the rule applies to" (`$PortRange`) — `None` for an entry over every
    /// protocol, which carries none.
    ports: Option<(u16, u16)>,
}

/// An entry over every address and every port of `protocol`, which is what a row writes as the
/// catch-all beneath a narrower rule.
const fn all(rule_number: i32, egress: bool, action: &'static str) -> Entry {
    Entry {
        rule_number,
        egress,
        protocol: EVERY_PROTOCOL,
        action,
        cidr: EVERY_ADDRESS,
        ports: None,
    }
}

/// An entry over `cidr` and `ports` of `protocol`.
const fn narrow(
    rule_number: i32,
    egress: bool,
    protocol: &'static str,
    action: &'static str,
    cidr: &'static str,
    ports: (u16, u16),
) -> Entry {
    Entry {
        rule_number,
        egress,
        protocol,
        action,
        cidr,
        ports: Some(ports),
    }
}

/// Create a network ACL in `vpc_id` holding `entries`, and answer its id.
async fn create_acl(
    case: &str,
    router: &MultiServiceRouter,
    vpc_id: &str,
    entries: &[Entry],
) -> String {
    let body = ok_body(case, router, "CreateNetworkAcl", &[param("VpcId", vpc_id)]).await;
    let network_acl_id = element(&body, "networkAclId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateNetworkAcl answered no id: {body}"));
    for entry in entries {
        let mut params = vec![
            param("NetworkAclId", &network_acl_id),
            param("RuleNumber", &entry.rule_number.to_string()),
            param("Egress", if entry.egress { "true" } else { "false" }),
            param("Protocol", entry.protocol),
            param("RuleAction", entry.action),
            param("CidrBlock", entry.cidr),
        ];
        if let Some((from, to)) = entry.ports {
            params.push(param("PortRange.From", &from.to_string()));
            params.push(param("PortRange.To", &to.to_string()));
        }
        ok_body(case, router, "CreateNetworkAclEntry", &params).await;
    }
    network_acl_id
}

/// The `(NetworkAclAssociationId, NetworkAclId)` the subnet `subnet_id` is associated with now,
/// read off the describe the way a client reads it.
async fn association_of(
    case: &str,
    router: &MultiServiceRouter,
    subnet_id: &str,
) -> (String, String) {
    let body = ok_body(
        case,
        router,
        "DescribeNetworkAcls",
        &[
            param("Filter.1.Name", "association.subnet-id"),
            param("Filter.1.Value.1", subnet_id),
        ],
    )
    .await;
    let parsed = document(case, &body);
    parsed
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "item")
        .flat_map(|item| set_items(item, "associationSet"))
        .find_map(|association| {
            (child_text(association, "subnetId").as_deref() == Some(subnet_id))
                .then(|| {
                    Some((
                        child_text(association, "networkAclAssociationId")?,
                        child_text(association, "networkAclId")?,
                    ))
                })
                .flatten()
        })
        .unwrap_or_else(|| panic!("case {case:?}: {subnet_id} is associated with no ACL: {body}"))
}

/// Put the network ACL `network_acl_id` in the place of the one `subnet_id` is associated with
/// now, the way a client moves a subnet onto another ACL.
async fn associate(case: &str, router: &MultiServiceRouter, subnet_id: &str, network_acl_id: &str) {
    let (association_id, held) = association_of(case, router, subnet_id).await;
    if held == network_acl_id {
        return;
    }
    ok_body(
        case,
        router,
        "ReplaceNetworkAclAssociation",
        &[
            param("AssociationId", &association_id),
            param("NetworkAclId", network_acl_id),
        ],
    )
    .await;
}

/// What one script came to in the guest of `instance_id`: the status its last command exited
/// with, and the lines it wrote.
fn run_in_guest(
    case: &str,
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    instance_id: &str,
    script: &[String],
) -> (i32, Vec<String>) {
    let store = engine.state::<Ec2State>();
    let mut guard = store.lock();
    let run = guard
        .run_in_instance_guest(instance_id, script)
        .unwrap_or_else(|| panic!("case {case:?}: the running guest must perform the script"));
    (run.status, run.output)
}

/// The program the client machine probes with: silent, bounded by its own deadline, saving the
/// document and writing the response code.
fn probe(address: &str, port: u16) -> String {
    format!("curl -s -m 8 -o /tmp/body -w '%{{http_code}}' http://{address}:{port}/index.html")
}

/// The user-data program the SERVER machines run: it installs the Amazon Linux family's web
/// server, starts its unit and writes the document it serves out of the machine's own storage.
fn server_program() -> String {
    format!(
        "#!/bin/bash\nyum install -y httpd\nsystemctl start httpd\necho \"{MARKER}\" > \
         {DOCUMENT_ROOT}/index.html\n"
    )
}

/// Which machine a row probes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    /// The server in the OTHER subnet, so the packets cross both subnets' ACLs.
    AnotherSubnet,
    /// The server in the client's OWN subnet, whose packets cross no subnet edge at all.
    SameSubnet,
}

/// One row: the ACLs the two subnets carry, whether the far machine's own group still lets
/// anything out, which machine is probed, and what the client must then report.
struct Row {
    case: &'static str,
    /// The entries of the ACL the CLIENT's subnet is associated with, and `None` to leave it on
    /// the VPC's default ACL.
    client_acl: Option<&'static [Entry]>,
    /// The same for the SERVER's subnet.
    server_acl: Option<&'static [Entry]>,
    /// Whether the far machine's security group keeps its outbound rules; `false` revokes them
    /// all, which is the leg a stateful filter admits anyway.
    server_egress: bool,
    target: Target,
    /// The status the client must exit with, and what `%{http_code}` must say.
    status: i32,
    code: &'static str,
}

/// The entry sets the rows are written with. Each is one ACL's rules, in the order a client
/// wrote them — the order is deliberately NOT the rule-number order, so nothing passes by
/// accident of insertion.
const ALLOW_BOTH_WAYS: &[Entry] = &[all(100, true, ALLOW), all(100, false, ALLOW)];
const DENY_BELOW_ALLOW_OUT: &[Entry] = &[
    all(200, true, ALLOW),
    narrow(100, true, TCP, DENY, SERVER_SUBNET_CIDR, (SERVED_PORT, SERVED_PORT)),
    all(100, false, ALLOW),
];
const ALLOW_BELOW_DENY_OUT: &[Entry] = &[
    narrow(200, true, TCP, DENY, SERVER_SUBNET_CIDR, (SERVED_PORT, SERVED_PORT)),
    all(100, true, ALLOW),
    all(100, false, ALLOW),
];
const DENY_ANOTHER_PROTOCOL_OUT: &[Entry] = &[
    all(200, true, ALLOW),
    narrow(100, true, UDP, DENY, SERVER_SUBNET_CIDR, (SERVED_PORT, SERVED_PORT)),
    all(100, false, ALLOW),
];
const DENY_ANOTHER_PORT_OUT: &[Entry] = &[
    all(200, true, ALLOW),
    narrow(100, true, TCP, DENY, SERVER_SUBNET_CIDR, (OTHER_PORT, OTHER_PORT)),
    all(100, false, ALLOW),
];
const DENY_ANOTHER_RANGE_OUT: &[Entry] = &[
    all(200, true, ALLOW),
    narrow(100, true, TCP, DENY, UNUSED_SUBNET_CIDR, (SERVED_PORT, SERVED_PORT)),
    all(100, false, ALLOW),
];
const DENY_THE_REPLY_IN: &[Entry] = &[
    all(200, false, ALLOW),
    narrow(100, false, TCP, DENY, SERVER_SUBNET_CIDR, EPHEMERAL_RETURN_PORTS),
    all(100, true, ALLOW),
];
const DENY_THE_REQUEST_IN: &[Entry] = &[
    all(200, false, ALLOW),
    narrow(100, false, TCP, DENY, CLIENT_SUBNET_CIDR, (SERVED_PORT, SERVED_PORT)),
    all(100, true, ALLOW),
];
const DENY_THE_REPLY_OUT: &[Entry] = &[
    all(200, true, ALLOW),
    narrow(100, true, TCP, DENY, CLIENT_SUBNET_CIDR, EPHEMERAL_RETURN_PORTS),
    all(100, false, ALLOW),
];

/// The ports a REPLY to one of this machine's connections is addressed to: the range the
/// kernel of these images picks a connection's own port out of, which the guest reads at
/// `/proc/sys/net/ipv4/ip_local_port_range` and this crate publishes as `EPHEMERAL_PORT_RANGE`.
const EPHEMERAL_RETURN_PORTS: (u16, u16) = EPHEMERAL_PORT_RANGE;

/// An ACL a caller created and wrote no entry onto: it holds nothing but the catch-all deny
/// every ACL ends with, which is what "a custom network ACL denies all traffic until you add
/// rules" means.
const NOTHING_BUT_THE_CATCH_ALL: &[Entry] = &[];

/// The rows the rule is asserted over.
const ROWS: &[Row] = &[
    Row {
        case: "both subnets on the VPC's own default ACL",
        client_acl: None,
        server_acl: None,
        server_egress: true,
        target: Target::AnotherSubnet,
        status: FETCHED,
        code: "200",
    },
    Row {
        case: "a custom ACL on the client's subnet allowing both directions",
        client_acl: Some(ALLOW_BOTH_WAYS),
        server_acl: None,
        server_egress: true,
        target: Target::AnotherSubnet,
        status: FETCHED,
        code: "200",
    },
    Row {
        case: "a deny on the client subnet's way out, below the allow",
        client_acl: Some(DENY_BELOW_ALLOW_OUT),
        server_acl: None,
        server_egress: true,
        target: Target::AnotherSubnet,
        status: TIMED_OUT,
        code: NO_STATUS,
    },
    Row {
        case: "the same two entries with the allow below the deny",
        client_acl: Some(ALLOW_BELOW_DENY_OUT),
        server_acl: None,
        server_egress: true,
        target: Target::AnotherSubnet,
        status: FETCHED,
        code: "200",
    },
    Row {
        case: "a custom ACL holding nothing but the catch-all deny",
        client_acl: Some(NOTHING_BUT_THE_CATCH_ALL),
        server_acl: None,
        server_egress: true,
        target: Target::AnotherSubnet,
        status: TIMED_OUT,
        code: NO_STATUS,
    },
    Row {
        case: "a deny naming another protocol",
        client_acl: Some(DENY_ANOTHER_PROTOCOL_OUT),
        server_acl: None,
        server_egress: true,
        target: Target::AnotherSubnet,
        status: FETCHED,
        code: "200",
    },
    Row {
        case: "a deny naming another port",
        client_acl: Some(DENY_ANOTHER_PORT_OUT),
        server_acl: None,
        server_egress: true,
        target: Target::AnotherSubnet,
        status: FETCHED,
        code: "200",
    },
    Row {
        case: "a deny naming another address range",
        client_acl: Some(DENY_ANOTHER_RANGE_OUT),
        server_acl: None,
        server_egress: true,
        target: Target::AnotherSubnet,
        status: FETCHED,
        code: "200",
    },
    Row {
        case: "a deny on the far subnet's way IN",
        client_acl: None,
        server_acl: Some(DENY_THE_REQUEST_IN),
        server_egress: true,
        target: Target::AnotherSubnet,
        status: TIMED_OUT,
        code: NO_STATUS,
    },
    Row {
        case: "the far subnet admits the request but not the reply back out",
        client_acl: None,
        server_acl: Some(DENY_THE_REPLY_OUT),
        server_egress: true,
        target: Target::AnotherSubnet,
        status: TIMED_OUT,
        code: NO_STATUS,
    },
    Row {
        case: "the client's subnet admits the request but not the reply coming in",
        client_acl: Some(DENY_THE_REPLY_IN),
        server_acl: None,
        server_egress: true,
        target: Target::AnotherSubnet,
        status: TIMED_OUT,
        code: NO_STATUS,
    },
    Row {
        case: "the far machine's security group letting nothing out at all",
        client_acl: None,
        server_acl: None,
        server_egress: false,
        target: Target::AnotherSubnet,
        status: FETCHED,
        code: "200",
    },
    Row {
        case: "a machine in the client's own subnet, under an ACL that denies everything",
        client_acl: Some(NOTHING_BUT_THE_CATCH_ALL),
        server_acl: None,
        server_egress: true,
        target: Target::SameSubnet,
        status: FETCHED,
        code: "200",
    },
];

/// The rule, over every row.
#[tokio::test]
async fn a_network_acl_filters_each_direction_of_each_subnets_edge_on_its_own() {
    let case = "the fixture";
    let (router, engine, image_id) = emulator();

    // The network: one VPC, a subnet for the client and one for the server, each in its own
    // availability zone, and a security group per side so the two interfaces are judged by
    // rules of their own.
    let vpc = create_vpc(case, &router, VPC_CIDR).await;
    let client_subnet = create_subnet(case, &router, &vpc, CLIENT_SUBNET_CIDR, "us-west-2a").await;
    let server_subnet = create_subnet(case, &router, &vpc, SERVER_SUBNET_CIDR, "us-west-2b").await;
    let client_group = create_group(case, &router, &vpc, "acl-rows-client").await;
    let server_group = create_group(case, &router, &vpc, "acl-rows-server").await;
    admit(case, &router, &server_group, VPC_CIDR, SERVED_PORT).await;

    // The machines: one that SERVES in the other subnet, one that serves in the client's own
    // subnet, and the one that PROBES.
    let (server_id, server_address) = launch(
        case,
        &router,
        &image_id,
        &server_subnet,
        &server_group,
        Some(&server_program()),
    )
    .await;
    let (neighbour_id, neighbour_address) = launch(
        case,
        &router,
        &image_id,
        &client_subnet,
        &server_group,
        Some(&server_program()),
    )
    .await;
    let (client_id, _client_address) = launch(
        case,
        &router,
        &image_id,
        &client_subnet,
        &client_group,
        None,
    )
    .await;
    for instance_id in [&server_id, &neighbour_id, &client_id] {
        await_boot(case, &router, &engine, instance_id).await;
    }

    // The ACL each subnet is associated with when a row asks for nothing of its own: the one
    // the VPC came with, which allows all inbound and outbound traffic.
    let (_, default_acl) = association_of(case, &router, &client_subnet).await;

    for row in ROWS {
        let case = row.case;
        for (subnet, entries) in [
            (&client_subnet, row.client_acl),
            (&server_subnet, row.server_acl),
        ] {
            let network_acl_id = match entries {
                Some(entries) => create_acl(case, &router, &vpc, entries).await,
                None => default_acl.clone(),
            };
            associate(case, &router, subnet, &network_acl_id).await;
        }
        if !row.server_egress {
            revoke_all_egress(case, &router, &server_group).await;
        }

        let address = match row.target {
            Target::AnotherSubnet => &server_address,
            Target::SameSubnet => &neighbour_address,
        };
        let (status, output) = run_in_guest(
            case,
            &engine,
            &client_id,
            &[probe(address, SERVED_PORT)],
        );
        assert_eq!(
            status, row.status,
            "case {case:?}: expected the client to exit {expected}, got {status} and {output:?}",
            expected = row.status
        );
        assert_eq!(
            output.last().map(String::as_str),
            Some(row.code),
            "case {case:?}: expected the response code {code:?}, got {output:?}",
            code = row.code
        );

        // What came back is read off the client machine's own storage, where the probe saved
        // it: the document is the one the serving machine's own program wrote, and a probe
        // nothing answered saved none.
        let (_, saved) = run_in_guest(case, &engine, &client_id, &["cat /tmp/body".to_string()]);
        let saved = saved.join("\n");
        assert_eq!(
            saved.contains(MARKER),
            row.status == FETCHED,
            "case {case:?}: expected the served document to be there={}, got {saved:?}",
            row.status == FETCHED
        );

        // The row leaves the fixture as it found it: both subnets back on the default ACL and
        // the far machine's group letting its traffic out again.
        for subnet in [&client_subnet, &server_subnet] {
            associate(case, &router, subnet, &default_acl).await;
        }
        if !row.server_egress {
            allow_all_egress(case, &router, &server_group).await;
        }
        run_in_guest(case, &engine, &client_id, &["rm -f /tmp/body".to_string()]);
    }
}

/// Revoke every outbound rule the group `group_id` holds — the all-traffic rule a new group
/// carries, which is the whole of its egress.
async fn revoke_all_egress(case: &str, router: &MultiServiceRouter, group_id: &str) {
    ok_body(
        case,
        router,
        "RevokeSecurityGroupEgress",
        &[
            param("GroupId", group_id),
            param("IpPermissions.1.IpProtocol", "-1"),
            param("IpPermissions.1.IpRanges.1.CidrIp", EVERY_ADDRESS),
        ],
    )
    .await;
}

/// Put that rule back, so the next row starts from the group a create answers with.
async fn allow_all_egress(case: &str, router: &MultiServiceRouter, group_id: &str) {
    ok_body(
        case,
        router,
        "AuthorizeSecurityGroupEgress",
        &[
            param("GroupId", group_id),
            param("IpPermissions.1.IpProtocol", "-1"),
            param("IpPermissions.1.IpRanges.1.CidrIp", EVERY_ADDRESS),
        ],
    )
    .await;
}

/// RULE, the other half of "the first matching entry decides": an entry is read against the
/// packet's ports as the range it names, so the published ephemeral range a reply is addressed
/// to is covered by an entry naming that range and by nothing narrower than it.
///
/// Asserted on the ENTRIES this crate decides a packet by
/// (`ec2::state::network_acl_admits`) rather than through a guest, so the bounds of the
/// range — each published end of it, and one port past either end — are each a case of their
/// own rather than a second estate.
#[test]
fn an_entry_covers_exactly_the_ports_its_range_names() {
    let (low, high) = EPHEMERAL_PORT_RANGE;
    let ports = |from: u16, to: u16| {
        Some(PortRange {
            from: Some(i32::from(from)),
            to: Some(i32::from(to)),
        })
    };
    // The deny over the published range, with the catch-all allow BENEATH it, so what each case
    // reads is whether the deny's own range covers the port rather than what an ACL holding no
    // matching entry does.
    let entries = vec![
        NetworkAclEntry {
            cidr_block: Some(EVERY_ADDRESS.to_string()),
            egress: Some(true),
            icmp_type_code: None,
            ipv6_cidr_block: None,
            port_range: ports(low, high),
            protocol: Some(TCP.to_string()),
            rule_action: Some(DENY.to_string()),
            rule_number: Some(100),
        },
        NetworkAclEntry {
            cidr_block: Some(EVERY_ADDRESS.to_string()),
            egress: Some(true),
            icmp_type_code: None,
            ipv6_cidr_block: None,
            port_range: None,
            protocol: Some(EVERY_PROTOCOL.to_string()),
            rule_action: Some(ALLOW.to_string()),
            rule_number: Some(200),
        },
    ];
    // (case, the port, whether the entry covers it and so denies the packet)
    let rows: [(&str, u16, bool); 5] = [
        ("the first port of the published range", low, true),
        ("a port inside it", low + 1, true),
        ("the last port of the published range", high, true),
        ("one port below the range", low - 1, false),
        ("one port above the range", high + 1, false),
    ];
    for (case, port, denied) in rows {
        let admitted = ec2::state::network_acl_admits(&entries, true, "tcp", "10.71.11.10", port);
        assert_eq!(
            admitted, !denied,
            "case {case:?}: expected the entry to leave the packet admitted={}, got {admitted}",
            !denied
        );
    }
}
