// SPDX-License-Identifier: CC0-1.0

//! The TRANSIT-GATEWAY data plane as a client observes it through Run Command: two VPCs joined
//! by a transit gateway, and what the gateway's OWN route table does with the packets between
//! them — Systems Manager, Amazon EC2 and IAM on one engine
//! ([`super::ec2_instance_managed_nodes`]).
//!
//! RULE under test: a packet between two attachments of a transit gateway is forwarded only
//! where the route table the SENDING attachment is associated with holds a route for the
//! destination that forwards it, so a route pointed at a blackhole, and a destination the table
//! holds no route for at all, DROP the packet — which the sender observes as its own transfer
//! timeout rather than as a refused connection, and which leaves the far end's own request log
//! where it stood. Each direction is looked up on its own, so dropping only the RETURN route
//! stops the traffic just as dropping the forward one does. A packet the gateway DID forward
//! arrives with the address it left with, which is what the far end's log line names.
//!
//! The rows differ along what the rule generalises over: WHICH lookup of the two the route is
//! missing from (forward, return), and HOW it stopped forwarding (pointed at a blackhole, taken
//! out of the table altogether), with the route restored between rows so the traffic resuming is
//! part of the table too.
//!
//! Nothing here waits a fixed time: every span it crosses — the gateway's move to `available`,
//! each attachment's, the launches and the guests' first boot — is a stored due instant, so each
//! step LOOKS AGAIN until the condition holds or [`DEADLINE`] passes, and no assertion is made
//! about elapsed time.

use std::time::{Duration, Instant};

use serde_json::Value;

use super::ec2_instance_managed_nodes::{
    elements, launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION,
    SSM_CORE_POLICY_ARN,
};
use super::guest_instance_profile_identity::online;
use super::guest_program_machine_files::last_line;
use super::run_command_in_the_guest::{finish_due, finished, send};

/// The two networks the gateway joins, one subnet each, and the address each side's machine
/// answers at — pinned so the far end's own request log can be read for the address the request
/// was SOURCED at.
const CLIENT_VPC_CIDR: &str = "10.60.0.0/16";
const CLIENT_SUBNET_CIDR: &str = "10.60.1.0/24";
const CLIENT_ADDRESS: &str = "10.60.1.10";
const SERVER_VPC_CIDR: &str = "10.61.0.0/16";
const SERVER_SUBNET_CIDR: &str = "10.61.1.0/24";
const SERVER_ADDRESS: &str = "10.61.1.10";

/// The port the server's listener serves on, the directory it serves out of, the document it
/// serves and the file its own request log goes to.
const PORT: u16 = 8080;
const DOCUMENT_ROOT: &str = "/srv/pages";
const NONCE: &str = "tgw-forwarded-nonce-5c08";
const REQUEST_LOG: &str = "/var/log/listener.log";

/// The exit statuses the in-guest transfer program answers with, from the workspace's one
/// reading of that client: the transfer it made, its own timeout for packets nothing carried,
/// and the refusal a machine itself answers with.
const FETCHED: &str = "0";
const TIMED_OUT: &str = "28";

/// What `%{http_code}` writes for a transfer that was never answered.
const NO_STATUS: &str = "000";

/// How long a step is given for a condition the store's own clock owes, and how often it looks
/// again. Generous on purpose: every span is a stored due instant and nothing sleeps for one.
const DEADLINE: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(25);

/// The estate every row is observed over.
struct Estate {
    emulator: Emulator,
    client: String,
    server: String,
    /// The gateway's default ASSOCIATION route table, which both attachments are associated
    /// with and which every row writes its routes into.
    route_table: String,
    /// The attachment of each side, which a forwarding route names as its target.
    client_attachment: String,
    server_attachment: String,
}

/// One `ec2Query` call carrying owned fields, which must be served.
async fn ec2(emulator: &Emulator, case: &str, action: &str, fields: &[(&str, String)]) -> String {
    let params: Vec<(&str, &str)> = fields
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    emulator.ec2(case, action, &params).await
}

/// The first `<tag>` of an answer, or a panic naming the case.
fn only(case: &str, action: &str, body: &str, tag: &str) -> String {
    elements(body, tag)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: {action} must report <{tag}>, got {body}"))
}

/// Build the estate: the two networks, the gateway, an attachment per VPC associated with its
/// default association route table, the static routes for both ranges, a VPC route in each table
/// sending the peer's range to the gateway, and one managed node in each subnet.
async fn estate(case: &str, name: &str) -> Estate {
    let emulator = Emulator::new();

    let client_vpc = only(
        case,
        "CreateVpc",
        &ec2(
            &emulator,
            case,
            "CreateVpc",
            &[("CidrBlock", CLIENT_VPC_CIDR.to_string())],
        )
        .await,
        "vpcId",
    );
    let server_vpc = only(
        case,
        "CreateVpc",
        &ec2(
            &emulator,
            case,
            "CreateVpc",
            &[("CidrBlock", SERVER_VPC_CIDR.to_string())],
        )
        .await,
        "vpcId",
    );
    let client_subnet = subnet(&emulator, case, &client_vpc, CLIENT_SUBNET_CIDR).await;
    let server_subnet = subnet(&emulator, case, &server_vpc, SERVER_SUBNET_CIDR).await;
    let client_table = route_table(&emulator, case, &client_vpc, &client_subnet).await;
    let server_table = route_table(&emulator, case, &server_vpc, &server_subnet).await;

    // The gateway, created the way the scenario creates one — with automatic propagation off,
    // so the only routes its table holds are the static ones written below.
    let gateway = only(
        case,
        "CreateTransitGateway",
        &ec2(
            &emulator,
            case,
            "CreateTransitGateway",
            &[
                ("Description", format!("{name} gateway")),
                (
                    "Options.DefaultRouteTablePropagation",
                    "disable".to_string(),
                ),
            ],
        )
        .await,
        "transitGatewayId",
    );
    let route_table = gateway_available(&emulator, case, &gateway).await;

    let client_attachment = attachment(
        &emulator,
        case,
        &gateway,
        &client_vpc,
        &client_subnet,
        &route_table,
    )
    .await;
    let server_attachment = attachment(
        &emulator,
        case,
        &gateway,
        &server_vpc,
        &server_subnet,
        &route_table,
    )
    .await;

    // The gateway's own static routes: each VPC's range forwarded to that VPC's attachment.
    for (destination, target) in [
        (CLIENT_VPC_CIDR, &client_attachment),
        (SERVER_VPC_CIDR, &server_attachment),
    ] {
        ec2(
            &emulator,
            case,
            "CreateTransitGatewayRoute",
            &[
                ("TransitGatewayRouteTableId", route_table.clone()),
                ("DestinationCidrBlock", destination.to_string()),
                ("TransitGatewayAttachmentId", target.clone()),
            ],
        )
        .await;
    }

    // ... and each VPC's own table sending the peer's range to the gateway.
    for (table, destination) in [
        (&client_table, SERVER_VPC_CIDR),
        (&server_table, CLIENT_VPC_CIDR),
    ] {
        ec2(
            &emulator,
            case,
            "CreateRoute",
            &[
                ("RouteTableId", table.to_string()),
                ("DestinationCidrBlock", destination.to_string()),
                ("TransitGatewayId", gateway.clone()),
            ],
        )
        .await;
    }

    let server_group = group(&emulator, case, &server_vpc, &format!("{name}-server")).await;
    let client_group = group(&emulator, case, &client_vpc, &format!("{name}-client")).await;
    // The server admits the client VPC's range on the served port and nothing else, which is the
    // posture the scenario builds: what the rows differ in is the ROUTING, not the groups.
    ec2(
        &emulator,
        case,
        "AuthorizeSecurityGroupIngress",
        &[
            ("GroupId", server_group.clone()),
            ("IpPermissions.1.IpProtocol", "tcp".to_string()),
            ("IpPermissions.1.FromPort", PORT.to_string()),
            ("IpPermissions.1.ToPort", PORT.to_string()),
            (
                "IpPermissions.1.IpRanges.1.CidrIp",
                CLIENT_VPC_CIDR.to_string(),
            ),
        ],
    )
    .await;

    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile = emulator
        .profile(case, name, &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    let server = only(
        case,
        "RunInstances",
        &ec2(
            &emulator,
            case,
            "RunInstances",
            &[
                ("ImageId", image.clone()),
                ("InstanceType", "t3.micro".to_string()),
                ("MinCount", "1".to_string()),
                ("MaxCount", "1".to_string()),
                ("SubnetId", server_subnet.clone()),
                ("PrivateIpAddress", SERVER_ADDRESS.to_string()),
                ("SecurityGroupId.1", server_group.clone()),
                ("IamInstanceProfile.Name", profile.clone()),
            ],
        )
        .await,
        "instanceId",
    );
    let client = only(
        case,
        "RunInstances",
        &ec2(
            &emulator,
            case,
            "RunInstances",
            &[
                ("ImageId", image.clone()),
                ("InstanceType", "t3.micro".to_string()),
                ("MinCount", "1".to_string()),
                ("MaxCount", "1".to_string()),
                ("SubnetId", client_subnet.clone()),
                ("PrivateIpAddress", CLIENT_ADDRESS.to_string()),
                ("SecurityGroupId.1", client_group.clone()),
                ("IamInstanceProfile.Name", profile.clone()),
            ],
        )
        .await,
        "instanceId",
    );
    emulator.launched_ago(&server, launched_long_enough_ago());
    emulator.launched_ago(&client, launched_long_enough_ago());
    online(&emulator, case, &server).await;
    online(&emulator, case, &client).await;

    Estate {
        emulator,
        client,
        server,
        route_table,
        client_attachment,
        server_attachment,
    }
}

/// The subnet `CreateSubnet` makes in `vpc`.
async fn subnet(emulator: &Emulator, case: &str, vpc: &str, cidr: &str) -> String {
    only(
        case,
        "CreateSubnet",
        &ec2(
            emulator,
            case,
            "CreateSubnet",
            &[
                ("VpcId", vpc.to_string()),
                ("CidrBlock", cidr.to_string()),
                ("AvailabilityZone", format!("{REGION}a")),
            ],
        )
        .await,
        "subnetId",
    )
}

/// A route table of `vpc` associated with `subnet`, which is where that subnet's traffic is
/// routed by.
async fn route_table(emulator: &Emulator, case: &str, vpc: &str, subnet: &str) -> String {
    let table = only(
        case,
        "CreateRouteTable",
        &ec2(
            emulator,
            case,
            "CreateRouteTable",
            &[("VpcId", vpc.to_string())],
        )
        .await,
        "routeTableId",
    );
    ec2(
        emulator,
        case,
        "AssociateRouteTable",
        &[
            ("RouteTableId", table.clone()),
            ("SubnetId", subnet.to_string()),
        ],
    )
    .await;
    table
}

/// The security group `CreateSecurityGroup` makes in `vpc`, carrying no inbound rule of its own.
async fn group(emulator: &Emulator, case: &str, vpc: &str, name: &str) -> String {
    only(
        case,
        "CreateSecurityGroup",
        &ec2(
            emulator,
            case,
            "CreateSecurityGroup",
            &[
                ("VpcId", vpc.to_string()),
                ("GroupName", name.to_string()),
                (
                    "GroupDescription",
                    "a group of the transit gateway cases".to_string(),
                ),
            ],
        )
        .await,
        "groupId",
    )
}

/// Look until the gateway reports `available` with a default association route table, and answer
/// that table's id.
async fn gateway_available(emulator: &Emulator, case: &str, gateway: &str) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let body = ec2(
            emulator,
            case,
            "DescribeTransitGateways",
            &[("TransitGatewayIds.1", gateway.to_string())],
        )
        .await;
        let state = elements(&body, "state").into_iter().next().unwrap_or_default();
        let table = elements(&body, "associationDefaultRouteTableId")
            .into_iter()
            .next()
            .unwrap_or_default();
        if state == "available" && !table.is_empty() {
            return table;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the transit gateway to settle available with an \
             association route table, got state {state:?} and table {table:?}: {body}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Attach `vpc` to the gateway and look until that attachment reports `available` and
/// `associated` with `route_table`; answer the attachment id.
async fn attachment(
    emulator: &Emulator,
    case: &str,
    gateway: &str,
    vpc: &str,
    subnet: &str,
    route_table: &str,
) -> String {
    let attachment = only(
        case,
        "CreateTransitGatewayVpcAttachment",
        &ec2(
            emulator,
            case,
            "CreateTransitGatewayVpcAttachment",
            &[
                ("TransitGatewayId", gateway.to_string()),
                ("VpcId", vpc.to_string()),
                ("SubnetIds.1", subnet.to_string()),
            ],
        )
        .await,
        "transitGatewayAttachmentId",
    );
    let deadline = Instant::now() + DEADLINE;
    loop {
        let body = ec2(
            emulator,
            case,
            "DescribeTransitGatewayAttachments",
            &[("TransitGatewayAttachmentIds.1", attachment.clone())],
        )
        .await;
        // The attachment's own state comes first and the association's second, as
        // `TransitGatewayAttachment` lays its members out.
        let states = elements(&body, "state");
        let associated_table = elements(&body, "transitGatewayRouteTableId")
            .into_iter()
            .next()
            .unwrap_or_default();
        if states.first().map(String::as_str) == Some("available")
            && states.get(1).map(String::as_str) == Some("associated")
            && associated_table == route_table
        {
            return attachment;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the attachment of {vpc} to settle available and associated \
             with {route_table}, got {states:?} and {associated_table:?}: {body}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Send `commands` to a node's guest and answer what it wrote on standard output, with the span
/// the clock owes the invocation moved to now the way every clock-owed suite of this crate moves
/// an owed instant rather than waiting on the host to reach it.
async fn ran(estate: &Estate, case: &str, instance: &str, commands: &[&str]) -> String {
    let command_id = send(&estate.emulator, case, instance, commands).await;
    finish_due(&estate.emulator, &command_id);
    let invocation = finished(&estate.emulator, case, &command_id, instance).await;
    assert_eq!(
        invocation["Status"].as_str(),
        Some("Success"),
        "case {case:?}: expected the script to succeed in the guest, got {invocation}"
    );
    invocation["StandardOutputContent"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Start the listener in the server's guest, serving [`NONCE`] and writing its own request log.
async fn start_listener(estate: &Estate, case: &str) {
    let started = ran(
        estate,
        case,
        &estate.server,
        &[
            "set -e",
            &format!("mkdir -p {DOCUMENT_ROOT}"),
            &format!("echo {NONCE} > {DOCUMENT_ROOT}/index.html"),
            &format!(
                "nohup python3 -m http.server {PORT} --directory {DOCUMENT_ROOT} \
                 > {REQUEST_LOG} 2>&1 &"
            ),
            "echo STARTED",
        ],
    )
    .await;
    assert!(
        started.contains("STARTED"),
        "case {case:?}: the invocation that starts the listener must run, got {started:?}"
    );
}

/// What the FAR END reports about itself: how many requests its listener has logged BEFORE this
/// read made one of its own, the LAST of those lines, and the document that listener then served
/// the machine's own probe of its loopback interface.
///
/// The count is read first and the loopback request made after it, so this read never moves the
/// number it reports: a caller knows exactly how much the log advances for it. The loopback
/// request is the far end's own health — a guest answering its own listener is a guest whose
/// stack is up, whatever the network between the two machines carries.
async fn far_end(estate: &Estate, case: &str) -> Value {
    let read = ran(
        estate,
        case,
        &estate.server,
        &[
            "set -uo pipefail",
            &format!("HITS=$(grep -c 'GET /' {REQUEST_LOG} || true)"),
            &format!("LAST=$(grep 'GET /' {REQUEST_LOG} | tail -1 || true)"),
            &format!("LOCAL=$(curl -s -m 8 http://127.0.0.1:{PORT}/index.html)"),
            "export LOCAL HITS LAST",
            "python3 - <<'JEOF'",
            "import json, os",
            "print(json.dumps({\"local\": os.environ.get(\"LOCAL\", \"\").strip(), \
             \"hits\": os.environ.get(\"HITS\", \"\").strip(), \
             \"last\": os.environ.get(\"LAST\", \"\").strip()}))",
            "JEOF",
        ],
    )
    .await;
    serde_json::from_str(last_line(&read)).unwrap_or_else(|error| {
        panic!("case {case:?}: the far end must print one JSON line ({error}): {read:?}")
    })
}

/// What the CLIENT's probes of the far VPC's private address came to: `attempts` transfers in a
/// row, each reporting the status the transfer program exited with, the response code it wrote
/// and the document it saved.
///
/// Several attempts in ONE script, because a drop is a drop every time: what the second attempt
/// adds is that nothing about the first changed the answer.
async fn probe_across(estate: &Estate, case: &str, attempts: usize) -> Vec<Value> {
    let mut script: Vec<String> = vec!["set -uo pipefail".to_string()];
    for attempt in 1..=attempts {
        script.push(format!("rm -f /tmp/body{attempt}"));
        script.push(format!(
            "CODE{attempt}=$(curl -s -m 8 -o /tmp/body{attempt} -w '%{{http_code}}' \
             http://{SERVER_ADDRESS}:{PORT}/index.html) ; RC{attempt}=$?"
        ));
        script.push(format!(
            "BODY{attempt}=$(cat /tmp/body{attempt} 2>/dev/null || true)"
        ));
        script.push(format!("export CODE{attempt} RC{attempt} BODY{attempt}"));
    }
    script.push("python3 - <<'JEOF'".to_string());
    script.push("import json, os".to_string());
    script.push(format!(
        "print(json.dumps([{{\"rc\": os.environ.get(\"RC\" + str(n), \"\").strip(), \
         \"code\": os.environ.get(\"CODE\" + str(n), \"\").strip(), \
         \"body\": os.environ.get(\"BODY\" + str(n), \"\").strip()}} \
         for n in range(1, {end})]))",
        end = attempts + 1
    ));
    script.push("JEOF".to_string());
    let lines: Vec<&str> = script.iter().map(String::as_str).collect();
    let read = ran(estate, case, &estate.client, &lines).await;
    serde_json::from_str(last_line(&read)).unwrap_or_else(|error| {
        panic!("case {case:?}: the probe must print one JSON line ({error}): {read:?}")
    })
}

/// Which of the two lookups a row takes the route out of.
#[derive(Clone, Copy)]
enum Direction {
    /// The route for the SERVER's range, which the client's packet is forwarded by.
    Forward,
    /// The route for the CLIENT's range, which the answer is forwarded by.
    Return,
}

/// How a row stops that route forwarding.
#[derive(Clone, Copy)]
enum Stop {
    /// Pointed at a blackhole, so the gateway drops what it matches.
    Blackhole,
    /// Taken out of the table, so the gateway has no route for the range at all.
    Deleted,
}

/// One row of the table: which lookup, stopped how.
struct Row {
    case: &'static str,
    direction: Direction,
    stop: Stop,
}

impl Row {
    /// The range the row's route matches.
    fn destination(&self) -> &'static str {
        match self.direction {
            Direction::Forward => SERVER_VPC_CIDR,
            Direction::Return => CLIENT_VPC_CIDR,
        }
    }
}

/// Stop the row's route forwarding.
async fn stop_route(estate: &Estate, row: &Row) {
    match row.stop {
        Stop::Blackhole => {
            ec2(
                &estate.emulator,
                row.case,
                "ReplaceTransitGatewayRoute",
                &[
                    ("TransitGatewayRouteTableId", estate.route_table.clone()),
                    ("DestinationCidrBlock", row.destination().to_string()),
                    ("Blackhole", "true".to_string()),
                ],
            )
            .await;
        }
        Stop::Deleted => {
            ec2(
                &estate.emulator,
                row.case,
                "DeleteTransitGatewayRoute",
                &[
                    ("TransitGatewayRouteTableId", estate.route_table.clone()),
                    ("DestinationCidrBlock", row.destination().to_string()),
                ],
            )
            .await;
        }
    }
}

/// Point the row's route back at the attachment it forwards to.
async fn restore_route(estate: &Estate, row: &Row) {
    let attachment = match row.direction {
        Direction::Forward => &estate.server_attachment,
        Direction::Return => &estate.client_attachment,
    };
    let action = match row.stop {
        Stop::Blackhole => "ReplaceTransitGatewayRoute",
        Stop::Deleted => "CreateTransitGatewayRoute",
    };
    ec2(
        &estate.emulator,
        row.case,
        action,
        &[
            ("TransitGatewayRouteTableId", estate.route_table.clone()),
            ("DestinationCidrBlock", row.destination().to_string()),
            ("TransitGatewayAttachmentId", attachment.clone()),
        ],
    )
    .await;
}

/// Drive the rule over `rows`, which every one of them is one way of stopping a route of the
/// gateway's own table from forwarding.
///
/// The estate is built once per caller and the routes are restored between rows, so the traffic
/// RESUMING is part of the table as much as its stopping is.
async fn forwarding_table(case: &'static str, name: &str, rows: &[Row]) {
    let estate = estate(case, name).await;
    start_listener(&estate, case).await;

    // How many requests the far end's listener has answered so far, which is what tells a probe
    // the gateway carried from one it dropped.
    let mut answered = 0_usize;

    // The estate as built forwards both directions: the client reads the far machine's document
    // off the far machine's own storage.
    let served = probe_across(&estate, "both static routes forwarding", 1).await;
    assert_served(case, "both static routes forwarding", &served[0]);
    answered += 1;
    let far = far_end(&estate, case).await;
    assert_eq!(
        far["hits"].as_str(),
        Some(answered.to_string().as_str()),
        "case {case:?}: expected the far listener to have logged the forwarded probe, got {far}"
    );
    // ... and the line it logged names the CLIENT's own private address: the packet crossed the
    // gateway with the source address it left with, nothing rewriting it on the way.
    let logged = far["last"].as_str().unwrap_or_default();
    assert!(
        logged.starts_with(CLIENT_ADDRESS) && logged.contains("\"GET /index.html"),
        "case {case:?}: expected the far listener's line to name {CLIENT_ADDRESS} as the address \
         the request came from, got {logged:?}"
    );
    answered += 1;

    for row in rows {
        stop_route(&estate, row).await;

        let dropped = probe_across(&estate, row.case, 2).await;
        for (attempt, answer) in dropped.iter().enumerate() {
            assert_eq!(
                answer["rc"].as_str(),
                Some(TIMED_OUT),
                "case {:?} (attempt {}): expected the dropped probe to time out rather than be \
                 refused, got {answer}",
                row.case,
                attempt + 1
            );
            assert_eq!(
                answer["code"].as_str(),
                Some(NO_STATUS),
                "case {:?} (attempt {}): a transfer nothing answered reports no status, got \
                 {answer}",
                row.case,
                attempt + 1
            );
            assert_eq!(
                answer["body"].as_str(),
                Some(""),
                "case {:?} (attempt {}): a transfer nothing answered saves no document, got \
                 {answer}",
                row.case,
                attempt + 1
            );
        }

        // The far end is untouched: its log has not moved for the dropped probes, and it still
        // answers its own listener.
        let far = far_end(&estate, row.case).await;
        assert_eq!(
            far["hits"].as_str(),
            Some(answered.to_string().as_str()),
            "case {:?}: expected the far listener's log not to have moved for the dropped \
             probes, got {far}",
            row.case
        );
        assert_eq!(
            far["local"].as_str(),
            Some(NONCE),
            "case {:?}: the far end must still answer its own listener, got {far}",
            row.case
        );
        answered += 1;

        restore_route(&estate, row).await;

        let resumed = probe_across(&estate, row.case, 1).await;
        assert_served(case, row.case, &resumed[0]);
        answered += 1;
    }
}

/// Every reading of a probe the gateway CARRIED: the transfer the client made, the status the far
/// end answered and the document that end's own storage holds.
fn assert_served(case: &str, row: &str, answer: &Value) {
    assert_eq!(
        answer["rc"].as_str(),
        Some(FETCHED),
        "case {case:?} / {row:?}: expected the forwarded probe to be served, got {answer}"
    );
    assert_eq!(
        answer["code"].as_str(),
        Some("200"),
        "case {case:?} / {row:?}: expected the far end's own status, got {answer}"
    );
    assert_eq!(
        answer["body"].as_str(),
        Some(NONCE),
        "case {case:?} / {row:?}: expected the document the far listener serves, got {answer}"
    );
}

/// RULE: the gateway forwards the client's packet only where the route table its attachment is
/// associated with holds a route for the far range that forwards — so pointing that route at a
/// blackhole, and taking it out of the table, both DROP the packet: the sender's transfer times
/// out rather than being refused, the far end's log does not move, the far end still answers
/// itself, and restoring the route resumes the traffic.
#[tokio::test]
async fn a_transit_gateway_drops_what_the_forward_route_stops_forwarding() {
    forwarding_table(
        "the forward lookup",
        "tgw-forward-role",
        &[
            Row {
                case: "the forward route pointed at a blackhole",
                direction: Direction::Forward,
                stop: Stop::Blackhole,
            },
            Row {
                case: "the forward route taken out of the table",
                direction: Direction::Forward,
                stop: Stop::Deleted,
            },
        ],
    )
    .await;
}

/// RULE: each direction is a lookup of its own, in the table of the attachment the packet comes
/// in on — so stopping ONLY the route the answer is forwarded by stops the flow exactly as
/// stopping the forward one does, with the same timeout, the same unmoved log and the same
/// healthy far end, and restoring it resumes the traffic.
#[tokio::test]
async fn a_transit_gateway_drops_what_the_return_route_stops_forwarding() {
    forwarding_table(
        "the return lookup",
        "tgw-return-role",
        &[
            Row {
                case: "only the return route pointed at a blackhole",
                direction: Direction::Return,
                stop: Stop::Blackhole,
            },
            Row {
                case: "only the return route taken out of the table",
                direction: Direction::Return,
                stop: Stop::Deleted,
            },
        ],
    )
    .await;
}
