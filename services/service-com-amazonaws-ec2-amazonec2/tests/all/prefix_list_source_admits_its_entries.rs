// SPDX-License-Identifier: CC0-1.0

//! What a security-group rule whose SOURCE is a MANAGED PREFIX LIST admits, observed from
//! inside a guest — driven through the one seam a program of a guest runs through
//! (`run_in_instance_guest`, which is what the agent inside a guest delivers a script to) over
//! a network built through this service's own API (`ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness).
//!
//! RULE: a rule's source may be "a CIDR range, security group, or prefix list"
//! (`RevokeSecurityGroupIngress`), and a prefix list is a NAMED SET of address ranges held
//! elsewhere rather than a range of the rule's own — so such a rule admits exactly the addresses
//! the list's entries hold, resolved at the instant the packet is decided. A sender inside one
//! of those ranges is admitted exactly as it is by a rule naming that range directly, a sender
//! outside all of them is dropped as by a group with no rule at all, and an edit that adds a
//! range to the list admits the senders in it without any rule being rewritten.
//!
//! The rows differ along what the rule generalises over: which entry of the list holds the
//! sender (the only one, one of several, none), how many lists one rule names, whether the
//! source is the list or the CIDR twin of its entry, and the sender being admitted by nothing at
//! all. What the rule states beside its source — the protocol and the port range — is tabled
//! where that reading lives (`src/state/security_group_admission.rs`).
//!
//! Nothing waits a fixed time for a state the clock owes: the guests' boot and the prefix
//! list's own revision are looked for AGAIN until the API reports them, under a deadline far
//! past the service's own transition span.

use std::time::{Duration, Instant};

use base64::Engine as _;
use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec, TRANSITION_DELAY};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements};
use super::wire::{param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The network the rows are built in: one VPC, the subnet the CLIENT stands in, the subnet the
/// SERVER stands in, and a third subnet no machine of these rows is in — the range a list that
/// holds nothing of the sender carries.
const VPC_CIDR: &str = "10.72.0.0/16";
const CLIENT_SUBNET_CIDR: &str = "10.72.10.0/24";
const SERVER_SUBNET_CIDR: &str = "10.72.11.0/24";
const OTHER_SUBNET_CIDR: &str = "10.72.12.0/24";

/// The port the server the machine's own program starts listens on, and the document it serves
/// out of that machine's own storage.
const SERVED_PORT: u16 = 8080;
const DOCUMENT_ROOT: &str = "/srv/pages";
const MARKER: &str = "served-through-the-prefix-list-7b3c";

/// The exit statuses the client answers with, as the workspace's one reading of that client
/// exports them: the transfer it made, and its own TIMEOUT for packets nothing carried, which is
/// what a dropped packet looks like to the sender.
const FETCHED: i32 = 0;
const TIMED_OUT: i32 = ::service_common::instance_metadata_service::OPERATION_TIMED_OUT;

/// What `%{http_code}` writes for a transfer that was never answered.
const NO_STATUS: &str = "000";

/// How long a step waits for a state the clock owes. Generous on purpose: the deadline is only
/// here so a failure is a failure rather than a hang.
fn deadline() -> Duration {
    TRANSITION_DELAY * 120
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

/// The estate every case is observed over: the two machines, the address each answers at, and
/// the group on the SERVER's interface — which is the filter the rows write their rule on.
struct Estate {
    router: MultiServiceRouter,
    engine: std::sync::Arc<engine::InMemoryEngine>,
    client_id: String,
    client_address: String,
    server_address: String,
    server_group: String,
}

/// Build it: a VPC with the two subnets, one machine in each, and the server's own program
/// serving [`MARKER`] on [`SERVED_PORT`] out of its own storage.
async fn estate(case: &str) -> Estate {
    let (router, engine, image_id) = emulator();
    let vpc = ok_body(case, &router, "CreateVpc", &[param("CidrBlock", VPC_CIDR)]).await;
    let vpc = element(&vpc, "vpcId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVpc must mint a VPC"));
    let client_subnet = create_subnet(case, &router, &vpc, CLIENT_SUBNET_CIDR).await;
    let server_subnet = create_subnet(case, &router, &vpc, SERVER_SUBNET_CIDR).await;
    // A group of its own on each interface, so what admits the probe is the rule a row writes
    // on the server's group and nothing else: the VPC's DEFAULT group carries a rule admitting
    // every member of itself, which two machines left in it would be admitted by.
    let server_group = create_group(case, &router, &vpc, "sgres-server").await;
    let client_group = create_group(case, &router, &vpc, "sgres-client").await;

    let (server_id, server_address, _) = launch(
        case,
        &router,
        &image_id,
        &server_subnet,
        &server_group,
        Some(&server_program()),
    )
    .await;
    let (client_id, client_address, _) =
        launch(case, &router, &image_id, &client_subnet, &client_group, None).await;
    // Both guests have to be UP: the server's program runs when its own guest boots, and nothing
    // can be run in the client before its own.
    await_boot(case, &router, &engine, &server_id).await;
    await_boot(case, &router, &engine, &client_id).await;
    Estate {
        router,
        engine,
        client_id,
        client_address,
        server_address,
        server_group,
    }
}

/// The security group `CreateSecurityGroup` makes in `vpc_id`, which carries no inbound rule.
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
            param("GroupDescription", "a group of the prefix-list rows"),
        ],
    )
    .await;
    element(&body, "groupId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateSecurityGroup answered no groupId: {body}"))
}

/// The subnet `CreateSubnet` makes in `vpc_id`.
async fn create_subnet(
    case: &str,
    router: &MultiServiceRouter,
    vpc_id: &str,
    cidr_block: &str,
) -> String {
    let body = ok_body(
        case,
        router,
        "CreateSubnet",
        &[
            param("VpcId", vpc_id),
            param("CidrBlock", cidr_block),
            param("AvailabilityZone", "us-west-2a"),
        ],
    )
    .await;
    element(&body, "subnetId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateSubnet answered no subnetId: {body}"))
}

/// One instance launched in `subnet_id`, with `user_data` as its own program — answered as its
/// id, its private address and the security group its interface is in.
async fn launch(
    case: &str,
    router: &MultiServiceRouter,
    image_id: &str,
    subnet_id: &str,
    group_id: &str,
    user_data: Option<&str>,
) -> (String, String, String) {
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
    let group_id = element(&body, "groupId").unwrap_or_else(|| {
        panic!("case {case:?}: the launch must report the interface's group: {body}")
    });
    (instance_id, private_ip, group_id)
}

/// The program the SERVER machine runs: it writes the document it serves out of the machine's
/// own storage and starts the interpreter's own HTTP server on the port the rows probe.
fn server_program() -> String {
    format!(
        "#!/bin/bash\nmkdir -p {DOCUMENT_ROOT}\necho \"{MARKER}\" > \
         {DOCUMENT_ROOT}/index.html\npython3 -m http.server {SERVED_PORT} --directory \
         {DOCUMENT_ROOT} &\n"
    )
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
        // The look is `DescribeInstances`, so the boot the launch owes is materialised exactly
        // as it is for any other caller.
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

/// The managed prefix list `CreateManagedPrefixList` makes over `entries`, looked at again until
/// the API reports every one of them — the entry set a rule naming the list resolves to.
async fn prefix_list(
    case: &str,
    router: &MultiServiceRouter,
    name: &str,
    entries: &[&str],
) -> String {
    let mut params = vec![
        param("PrefixListName", name),
        param("AddressFamily", "IPv4"),
        param("MaxEntries", "8"),
    ];
    for (index, cidr) in entries.iter().enumerate() {
        params.push(param(&format!("Entry.{}.Cidr", index + 1), cidr));
    }
    let body = ok_body(case, router, "CreateManagedPrefixList", &params).await;
    let prefix_list_id = element(&body, "prefixListId")
        .unwrap_or_else(|| panic!("case {case:?}: the create answered no prefixListId: {body}"));
    // The create is answered `create-in-progress` and the list SETTLES a transition span later;
    // until it has, nothing revises it. Looked for again rather than slept for.
    await_settled(case, router, &prefix_list_id).await;
    await_entries(case, router, &prefix_list_id, entries).await;
    prefix_list_id
}

/// Look at the list AGAIN until the describe reports a state that is not one the clock still
/// owes a move from — which is when a revision of it is accepted.
async fn await_settled(case: &str, router: &MultiServiceRouter, prefix_list_id: &str) {
    let give_up = Instant::now() + deadline();
    loop {
        let body = ok_body(
            case,
            router,
            "DescribeManagedPrefixLists",
            &[param("PrefixListId.1", prefix_list_id)],
        )
        .await;
        let state = element(&body, "state").unwrap_or_default();
        if !state.ends_with("-in-progress") {
            return;
        }
        assert!(
            Instant::now() < give_up,
            "case {case:?}: the list {prefix_list_id} never settled, last state {state:?}"
        );
        tokio::time::sleep(TRANSITION_DELAY / 10).await;
    }
}

/// Look at the list's entries AGAIN until the API reports every CIDR of `wanted`.
async fn await_entries(
    case: &str,
    router: &MultiServiceRouter,
    prefix_list_id: &str,
    wanted: &[&str],
) {
    let give_up = Instant::now() + deadline();
    loop {
        let body = ok_body(
            case,
            router,
            "GetManagedPrefixListEntries",
            &[param("PrefixListId", prefix_list_id)],
        )
        .await;
        let held = elements(&body, "cidr");
        if wanted
            .iter()
            .all(|cidr| held.iter().any(|entry| entry == cidr))
        {
            return;
        }
        assert!(
            Instant::now() < give_up,
            "case {case:?}: the list {prefix_list_id} never reported {wanted:?}, got {held:?}"
        );
        tokio::time::sleep(TRANSITION_DELAY / 10).await;
    }
}

/// The ec2Query fields of ONE inbound rule on [`SERVED_PORT`] whose source is what `source`
/// names.
fn rule_params(group_id: &str, source: &[Param]) -> Vec<Param> {
    let mut params = vec![
        param("GroupId", group_id),
        param("IpPermissions.1.IpProtocol", "tcp"),
        param("IpPermissions.1.FromPort", &SERVED_PORT.to_string()),
        param("IpPermissions.1.ToPort", &SERVED_PORT.to_string()),
    ];
    params.extend(source.iter().cloned());
    params
}

/// The source fields naming the prefix lists `ids`.
fn from_prefix_lists(ids: &[&str]) -> Vec<Param> {
    ids.iter()
        .enumerate()
        .map(|(index, id)| {
            param(
                &format!("IpPermissions.1.PrefixListIds.{}.PrefixListId", index + 1),
                id,
            )
        })
        .collect()
}

/// The source fields naming the address range `cidr` directly — the CIDR twin of a one-entry
/// list.
fn from_cidr(cidr: &str) -> Vec<Param> {
    vec![param("IpPermissions.1.IpRanges.1.CidrIp", cidr)]
}

/// What the client machine's probe of the server came to: the status its program exited with and
/// what it wrote — the response code, and the document where one came back.
fn probe(estate: &Estate, case: &str) -> (i32, Vec<String>) {
    run_in_guest(
        case,
        &estate.engine,
        &estate.client_id,
        &[format!(
            "rm -f /tmp/body; curl -s -m 8 -o /tmp/body -w '%{{http_code}}' \
             http://{}:{SERVED_PORT}/index.html",
            estate.server_address
        )],
    )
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

/// What the document the probe saved on the client's own storage holds — the empty string where
/// the probe saved none, since each probe takes the previous document off the machine first.
fn saved_document(estate: &Estate, case: &str) -> String {
    let (_, lines) = run_in_guest(
        case,
        &estate.engine,
        &estate.client_id,
        &["cat /tmp/body 2>/dev/null || true".to_string()],
    );
    lines.join("\n")
}

/// Assert what one probe came to, and what it saved.
fn assert_probe(estate: &Estate, case: &str, served: bool) {
    let (status, output) = probe(estate, case);
    let (expected_status, expected_code) = if served {
        (FETCHED, "200")
    } else {
        (TIMED_OUT, NO_STATUS)
    };
    assert_eq!(
        status, expected_status,
        "case {case:?}: expected the client to exit {expected_status}, got {status} and \
         {output:?}"
    );
    assert_eq!(
        output.last().map(String::as_str),
        Some(expected_code),
        "case {case:?}: expected the response code {expected_code:?}, got {output:?}"
    );
    let saved = saved_document(estate, case);
    assert_eq!(
        saved.contains(MARKER),
        served,
        "case {case:?}: expected the server's own document to come back={served}, got {saved:?}"
    );
}

/// RULE: a rule whose source is a managed prefix list admits exactly the senders the list's
/// entries hold — the same packet a rule naming the entry's range directly admits, and no other.
#[tokio::test]
async fn a_prefix_list_source_admits_exactly_the_senders_its_entries_hold() {
    let case = "the prefix-list source table";
    let estate = estate(case).await;
    let router = &estate.router;
    let client_address = estate.client_address.clone();
    let client_host = format!("{client_address}/32");

    // Three lists: one holding the sender's whole subnet, one holding its single address, and
    // one holding a range no machine of this estate is in.
    let subnet_list = prefix_list(case, router, "sgres-client-subnet", &[CLIENT_SUBNET_CIDR]).await;
    let host_list = prefix_list(case, router, "sgres-client-host", &[client_host.as_str()]).await;
    let other_list = prefix_list(case, router, "sgres-other-subnet", &[OTHER_SUBNET_CIDR]).await;

    // (what the case is, the rule's source, whether the server's document must come back)
    let rows: Vec<(&str, Vec<Param>, bool)> = vec![
        (
            "a list whose only entry is the sender's subnet",
            from_prefix_lists(&[subnet_list.as_str()]),
            true,
        ),
        (
            "a list whose only entry is the sender's own address",
            from_prefix_lists(&[host_list.as_str()]),
            true,
        ),
        (
            "a list holding a range the sender is not in",
            from_prefix_lists(&[other_list.as_str()]),
            false,
        ),
        (
            "a rule naming two lists, the second of which holds the sender",
            from_prefix_lists(&[other_list.as_str(), subnet_list.as_str()]),
            true,
        ),
        (
            "the CIDR twin of the list's own entry, named directly",
            from_cidr(CLIENT_SUBNET_CIDR),
            true,
        ),
        (
            "an address range the sender is not in, named directly",
            from_cidr(OTHER_SUBNET_CIDR),
            false,
        ),
    ];

    // Before any rule is written the group admits nothing, which is what a new group is.
    assert_probe(&estate, "a group carrying no inbound rule", false);

    for (row, source, served) in rows {
        let params = rule_params(&estate.server_group, &source);
        ok_body(row, router, "AuthorizeSecurityGroupIngress", &params).await;
        assert_probe(&estate, row, served);
        // ... and the rule goes off the group again, so the next row is decided by its own
        // source alone.
        ok_body(row, router, "RevokeSecurityGroupIngress", &params).await;
        assert_probe(&estate, &format!("{row}, revoked"), false);
    }
}

/// RULE: the reference is resolved when the packet is decided, so an entry ADDED to the list
/// admits the senders it holds without the rule being rewritten — and one REMOVED from it stops
/// admitting them.
#[tokio::test]
async fn editing_the_list_changes_what_the_rule_that_names_it_admits() {
    let case = "a list edited under a rule that names it";
    let estate = estate(case).await;
    let router = &estate.router;
    let list = prefix_list(case, router, "sgres-edited", &[OTHER_SUBNET_CIDR]).await;
    let params = rule_params(&estate.server_group, &from_prefix_lists(&[list.as_str()]));
    ok_body(case, router, "AuthorizeSecurityGroupIngress", &params).await;
    assert_probe(
        &estate,
        "a list holding no range of the sender's",
        false,
    );

    // The list gains the sender's subnet. The rule is untouched.
    ok_body(
        case,
        router,
        "ModifyManagedPrefixList",
        &[
            param("PrefixListId", &list),
            param("AddEntry.1.Cidr", CLIENT_SUBNET_CIDR),
        ],
    )
    .await;
    await_settled(case, router, &list).await;
    await_entries(case, router, &list, &[CLIENT_SUBNET_CIDR]).await;
    assert_probe(&estate, "the same rule once the list holds it", true);

    // ... and taking the range back off the list takes the admission with it.
    ok_body(
        case,
        router,
        "ModifyManagedPrefixList",
        &[
            param("PrefixListId", &list),
            param("RemoveEntry.1.Cidr", CLIENT_SUBNET_CIDR),
        ],
    )
    .await;
    await_settled(case, router, &list).await;
    let give_up = Instant::now() + deadline();
    loop {
        let body = ok_body(
            case,
            router,
            "GetManagedPrefixListEntries",
            &[param("PrefixListId", &list)],
        )
        .await;
        if !elements(&body, "cidr")
            .iter()
            .any(|cidr| cidr == CLIENT_SUBNET_CIDR)
        {
            break;
        }
        assert!(
            Instant::now() < give_up,
            "case {case:?}: the list {list} never gave up {CLIENT_SUBNET_CIDR}: {body}"
        );
        tokio::time::sleep(TRANSITION_DELAY / 10).await;
    }
    assert_probe(&estate, "the same rule once the list holds it no longer", false);
}
