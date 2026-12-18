// SPDX-License-Identifier: CC0-1.0

//! The SECURITY-GROUP data plane as a client observes it through Run Command: a managed node's
//! own listener read over its loopback interface, and a peer node's probe of it — Systems
//! Manager, Amazon EC2 and IAM on one engine ([`super::ec2_instance_managed_nodes`]).
//!
//! RULE under test, in two halves:
//!
//! * a request a program makes to `127.0.0.1` never leaves the machine, so no security group
//!   decides it: a listener the guest itself started answers its own probe — and the server's own
//!   request log counts that probe — whatever the groups on that machine's interface admit;
//! * a packet from ANOTHER machine is admitted only where a rule of a group on the receiving
//!   interface names it, and a rule whose source is a managed prefix list names exactly the
//!   addresses that list's entries hold (`RevokeSecurityGroupIngress` lists "a CIDR range,
//!   security group, or prefix list" as the kinds of source). A packet no rule admits is
//!   DROPPED, which the sender's own transfer program reports as its TIMEOUT rather than as a
//!   refused connection.
//!
//! The first half's rows differ along the group posture the loopback probe is made under (no
//! inbound rule at all, a rule admitting a range the peer is not in, a rule admitting the peer's
//! own range, a rule on another port): the answer the machine gives itself is the same in every
//! one. Which addresses one rule admits is tabled where that reading lives, in the EC2 crate
//! (`src/state/security_group_admission.rs` and
//! `tests/all/prefix_list_source_admits_its_entries.rs`); what this suite adds is that a client
//! reading the same data plane THROUGH Run Command — the only way it can read inside a guest —
//! is told the same thing.

use serde_json::Value;

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::guest_instance_profile_identity::{online, read_in_guest};
use super::guest_program_machine_files::last_line;

/// The document the listener the first invocation starts serves.
const NONCE: &str = "sim2real-sgres-nonce-3d71";

/// The port it serves on, and the directory of the machine it serves out of.
const PORT: u16 = 8080;
const DOCUMENT_ROOT: &str = "/srv/pages";

/// Where the listener's own request log goes, which is what counts the requests it answered.
const REQUEST_LOG: &str = "/var/log/listener.log";

/// The network the cases are built in: the subnet the CLIENT node stands in, the subnet the
/// SERVER node stands in, a third range no node of these cases is in, and the address the server
/// answers at.
const VPC_CIDR: &str = "10.72.0.0/16";
const CLIENT_SUBNET_CIDR: &str = "10.72.10.0/24";
const SERVER_SUBNET_CIDR: &str = "10.72.11.0/24";
const OTHER_SUBNET_CIDR: &str = "10.72.12.0/24";
const SERVER_ADDRESS: &str = "10.72.11.10";

/// The exit statuses the in-guest transfer program answers with, read from the workspace's one
/// reading of that client: the transfer it made, and its own timeout for packets nothing
/// carried.
const FETCHED: &str = "0";
const TIMED_OUT: &str = "28";

/// What `%{http_code}` writes for a transfer that was never answered.
const NO_STATUS: &str = "000";

/// The estate both cases are observed over.
struct Estate {
    emulator: Emulator,
    server: String,
    client: String,
    server_group: String,
}

/// Build it: a VPC with the two subnets, a group of its own on each node's interface, and one
/// managed node in each subnet — the server at [`SERVER_ADDRESS`].
///
/// Each node carries a group of its own because the VPC's DEFAULT group admits every member of
/// itself: two nodes left in it would be admitted by that rule rather than by what a case writes.
async fn estate(case: &str, name: &str) -> Estate {
    let emulator = Emulator::new();
    let vpc = Emulator::answered(
        &emulator
            .ec2(case, "CreateVpc", &[("CidrBlock", VPC_CIDR)])
            .await,
        "vpcId",
    )
    .unwrap_or_else(|| panic!("case {case:?}: CreateVpc must mint a VPC"));
    let client_subnet = subnet(&emulator, case, &vpc, CLIENT_SUBNET_CIDR).await;
    let server_subnet = subnet(&emulator, case, &vpc, SERVER_SUBNET_CIDR).await;
    let server_group = group(&emulator, case, &vpc, &format!("{name}-server")).await;
    let client_group = group(&emulator, case, &vpc, &format!("{name}-client")).await;

    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile = emulator
        .profile(case, name, &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    let server = Emulator::answered(
        &emulator
            .ec2(
                case,
                "RunInstances",
                &[
                    ("ImageId", image.as_str()),
                    ("InstanceType", "t3.micro"),
                    ("MinCount", "1"),
                    ("MaxCount", "1"),
                    ("SubnetId", server_subnet.as_str()),
                    ("PrivateIpAddress", SERVER_ADDRESS),
                    ("SecurityGroupId.1", server_group.as_str()),
                    ("IamInstanceProfile.Name", profile.as_str()),
                ],
            )
            .await,
        "instanceId",
    )
    .unwrap_or_else(|| panic!("case {case:?}: RunInstances must mint the server"));
    let client = Emulator::answered(
        &emulator
            .ec2(
                case,
                "RunInstances",
                &[
                    ("ImageId", image.as_str()),
                    ("InstanceType", "t3.micro"),
                    ("MinCount", "1"),
                    ("MaxCount", "1"),
                    ("SubnetId", client_subnet.as_str()),
                    ("SecurityGroupId.1", client_group.as_str()),
                    ("IamInstanceProfile.Name", profile.as_str()),
                ],
            )
            .await,
        "instanceId",
    )
    .unwrap_or_else(|| panic!("case {case:?}: RunInstances must mint the client"));
    // Both launches are moved far enough into the past that every span they are owed — the
    // instance's own move and the first boot of its guest — is already due, so a case about what
    // a COMMAND does is not a race with how fast the host runs.
    emulator.launched_ago(&server, launched_long_enough_ago());
    emulator.launched_ago(&client, launched_long_enough_ago());
    online(&emulator, case, &server).await;
    online(&emulator, case, &client).await;
    Estate {
        emulator,
        server,
        client,
        server_group,
    }
}

/// The subnet `CreateSubnet` makes in `vpc`.
async fn subnet(emulator: &Emulator, case: &str, vpc: &str, cidr: &str) -> String {
    Emulator::answered(
        &emulator
            .ec2(
                case,
                "CreateSubnet",
                &[
                    ("VpcId", vpc),
                    ("CidrBlock", cidr),
                    ("AvailabilityZone", format!("{REGION}a").as_str()),
                ],
            )
            .await,
        "subnetId",
    )
    .unwrap_or_else(|| panic!("case {case:?}: CreateSubnet must mint a subnet"))
}

/// The security group `CreateSecurityGroup` makes in `vpc`, which carries no inbound rule.
async fn group(emulator: &Emulator, case: &str, vpc: &str, name: &str) -> String {
    Emulator::answered(
        &emulator
            .ec2(
                case,
                "CreateSecurityGroup",
                &[
                    ("VpcId", vpc),
                    ("GroupName", name),
                    ("GroupDescription", "a group of the resolution cases"),
                ],
            )
            .await,
        "groupId",
    )
    .unwrap_or_else(|| panic!("case {case:?}: CreateSecurityGroup must mint a group"))
}

/// Start the listener in the server's guest through Run Command, serving [`NONCE`] and writing
/// its own request log.
async fn start_listener(estate: &Estate, case: &str) {
    let started = read_in_guest(
        &estate.emulator,
        case,
        &estate.server,
        &[
            "set -e".to_string(),
            format!("mkdir -p {DOCUMENT_ROOT}"),
            format!("echo {NONCE} > {DOCUMENT_ROOT}/index.html"),
            format!(
                "nohup python3 -m http.server {PORT} --directory {DOCUMENT_ROOT} \
                 > {REQUEST_LOG} 2>&1 &"
            ),
            "echo STARTED".to_string(),
        ],
    )
    .await;
    assert!(
        started.contains("STARTED"),
        "case {case:?}: the invocation that starts the listener must run, got {started:?}"
    );
}

/// What the SERVER's own loopback probe read, as the one-line JSON document its program printed:
/// the body the listener served it, and how many requests that listener has logged.
async fn loopback_probe(estate: &Estate, case: &str) -> Value {
    let read = read_in_guest(
        &estate.emulator,
        case,
        &estate.server,
        &[
            "set -uo pipefail".to_string(),
            format!("LOCAL=$(curl -s -m 8 http://127.0.0.1:{PORT}/index.html)"),
            format!("HITS=$(grep -c 'GET /' {REQUEST_LOG} || true)"),
            "export LOCAL HITS".to_string(),
            "python3 - <<'JEOF'".to_string(),
            "import json, os".to_string(),
            "print(json.dumps({\"local\": os.environ.get(\"LOCAL\", \"\").strip(), \
             \"hits\": os.environ.get(\"HITS\", \"\").strip()}))"
                .to_string(),
            "JEOF".to_string(),
        ],
    )
    .await;
    serde_json::from_str(last_line(&read)).unwrap_or_else(|error| {
        panic!("case {case:?}: the probe must print one JSON line ({error}): {read:?}")
    })
}

/// What the CLIENT node's probe of the server came to, as the one-line JSON document its program
/// printed: the status the transfer program exited with, the response code it reported and the
/// document it saved.
async fn peer_probe(estate: &Estate, case: &str) -> Value {
    let read = read_in_guest(
        &estate.emulator,
        case,
        &estate.client,
        &[
            "set -uo pipefail".to_string(),
            "rm -f /tmp/body".to_string(),
            format!(
                "CODE=$(curl -s -m 8 -o /tmp/body -w '%{{http_code}}' \
                 http://{SERVER_ADDRESS}:{PORT}/index.html) ; RC=$?"
            ),
            "BODY=$(cat /tmp/body 2>/dev/null || true)".to_string(),
            "export CODE RC BODY".to_string(),
            "python3 - <<'JEOF'".to_string(),
            "import json, os".to_string(),
            "print(json.dumps({\"rc\": os.environ.get(\"RC\", \"\").strip(), \
             \"code\": os.environ.get(\"CODE\", \"\").strip(), \
             \"body\": os.environ.get(\"BODY\", \"\").strip()}))"
                .to_string(),
            "JEOF".to_string(),
        ],
    )
    .await;
    serde_json::from_str(last_line(&read)).unwrap_or_else(|error| {
        panic!("case {case:?}: the probe must print one JSON line ({error}): {read:?}")
    })
}

/// The ec2Query fields of ONE inbound rule on `port` of `group` whose source is `source`.
fn rule(group: &str, port: u16, source: &(&str, String)) -> Vec<(String, String)> {
    let (member, value) = source;
    vec![
        ("GroupId".to_string(), group.to_string()),
        (
            "IpPermissions.1.IpProtocol".to_string(),
            "tcp".to_string(),
        ),
        ("IpPermissions.1.FromPort".to_string(), port.to_string()),
        ("IpPermissions.1.ToPort".to_string(), port.to_string()),
        ((*member).to_string(), value.clone()),
    ]
}

/// One ec2Query call carrying `fields`, which must be served.
async fn ec2_ok(emulator: &Emulator, case: &str, action: &str, fields: &[(String, String)]) {
    let params: Vec<(&str, &str)> = fields
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    emulator.ec2(case, action, &params).await;
}

/// RULE: a request to `127.0.0.1` never leaves the machine, so a listener the guest itself
/// started answers its own probe — and its request log counts that probe — whatever the security
/// groups on that machine's interface admit.
#[tokio::test]
async fn a_guests_own_listener_answers_its_own_probe_under_every_group_posture() {
    let case = "the loopback posture table";
    let estate = estate(case, "sgres-loopback-role").await;
    start_listener(&estate, case).await;

    // (what the case is, the inbound rule written on the server's group before the probe)
    let rows: &[(&str, Option<(&str, String)>)] = &[
        ("a group carrying no inbound rule at all", None),
        (
            "a rule admitting a range no node of this estate is in",
            Some((
                "IpPermissions.1.IpRanges.1.CidrIp",
                OTHER_SUBNET_CIDR.to_string(),
            )),
        ),
        (
            "a rule admitting the peer's own range on the served port",
            Some((
                "IpPermissions.1.IpRanges.1.CidrIp",
                CLIENT_SUBNET_CIDR.to_string(),
            )),
        ),
    ];

    for (index, (row, source)) in rows.iter().enumerate() {
        if let Some(source) = source {
            let fields = rule(&estate.server_group, PORT, source);
            ec2_ok(
                &estate.emulator,
                row,
                "AuthorizeSecurityGroupIngress",
                &fields,
            )
            .await;
        }
        let document = loopback_probe(&estate, row).await;
        assert_eq!(
            document["local"].as_str(),
            Some(NONCE),
            "case {row:?}: expected the loopback probe to read the document the listener \
             serves, got {document}"
        );
        // Every probe so far is a request that listener answered, this one included.
        let expected_hits = (index + 1).to_string();
        assert_eq!(
            document["hits"].as_str(),
            Some(expected_hits.as_str()),
            "case {row:?}: expected the listener's own log to count {expected_hits} requests, \
             got {document}"
        );
        if let Some(source) = source {
            let fields = rule(&estate.server_group, PORT, source);
            ec2_ok(&estate.emulator, row, "RevokeSecurityGroupIngress", &fields).await;
        }
    }
}

/// RULE: a peer node's packet is admitted only where a rule of a group on the receiving interface
/// names it — and a rule whose source is a managed prefix list names exactly the addresses that
/// list's entries hold, so authorizing one naming the sender's subnet is what admits the sender.
/// A packet no rule admits is dropped, which the sender reports as its own transfer timeout.
#[tokio::test]
async fn a_peer_is_admitted_once_a_prefix_list_naming_its_subnet_is_authorized() {
    let case = "the peer leg of the resolution flow";
    let estate = estate(case, "sgres-peer-role").await;
    start_listener(&estate, case).await;

    // Nothing admits the sender yet: the packets are dropped, so the transfer ends at its own
    // deadline with no status and no document.
    let dropped = peer_probe(&estate, "no rule admitting the peer").await;
    assert_eq!(
        dropped["rc"].as_str(),
        Some(TIMED_OUT),
        "case {case:?}: expected the unadmitted probe to time out, got {dropped}"
    );
    assert_eq!(
        dropped["code"].as_str(),
        Some(NO_STATUS),
        "case {case:?}: a transfer nothing answered reports no status, got {dropped}"
    );
    assert_eq!(
        dropped["body"].as_str(),
        Some(""),
        "case {case:?}: a transfer nothing answered saves no document, got {dropped}"
    );

    // A managed prefix list naming the sender's subnet, authorized on the server's group as the
    // rule's SOURCE: what the rule admits is what the list holds.
    let list = Emulator::answered(
        &estate
            .emulator
            .ec2(
                case,
                "CreateManagedPrefixList",
                &[
                    ("PrefixListName", "sgres-clients"),
                    ("MaxEntries", "4"),
                    ("AddressFamily", "IPv4"),
                    ("Entry.1.Cidr", CLIENT_SUBNET_CIDR),
                    ("Entry.1.Description", "the client subnet"),
                ],
            )
            .await,
        "prefixListId",
    )
    .unwrap_or_else(|| panic!("case {case:?}: CreateManagedPrefixList must mint a list"));
    let fields = rule(
        &estate.server_group,
        PORT,
        &("IpPermissions.1.PrefixListIds.1.PrefixListId", list),
    );
    ec2_ok(
        &estate.emulator,
        case,
        "AuthorizeSecurityGroupIngress",
        &fields,
    )
    .await;

    let admitted = peer_probe(&estate, "a prefix list naming the peer's subnet").await;
    assert_eq!(
        admitted["rc"].as_str(),
        Some(FETCHED),
        "case {case:?}: expected the admitted probe to be served, got {admitted}"
    );
    assert_eq!(
        admitted["code"].as_str(),
        Some("200"),
        "case {case:?}: expected the server's own status, got {admitted}"
    );
    assert_eq!(
        admitted["body"].as_str(),
        Some(NONCE),
        "case {case:?}: expected the document the listener serves, got {admitted}"
    );

    // ... and the probe that was admitted is a request the server's own listener logged, while
    // the dropped one never reached it: one request, not two.
    let document = loopback_probe(&estate, case).await;
    assert_eq!(
        document["hits"].as_str(),
        Some("2"),
        "case {case:?}: expected the listener to have logged the admitted probe and this one \
         alone, got {document}"
    );
}
