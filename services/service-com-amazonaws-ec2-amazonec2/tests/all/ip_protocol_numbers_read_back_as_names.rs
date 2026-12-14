// SPDX-License-Identifier: CC0-1.0

//! A security group rule authorized by a protocol NUMBER the model gives a name for reads
//! back under that NAME, through the wire the service speaks (`ec2Query`).
//!
//! The rule: "the IP protocol name (`tcp`, `udp`, `icmp`, `icmpv6`) or number (see Protocol
//! Numbers)" (`IpPermission$IpProtocol`) are two spellings of ONE protocol, so a rule stored
//! under either reads back under the name — and under the number only where the model names
//! no protocol for it. Everything that follows from the protocol follows with it: a rule on
//! TCP or UDP keeps the port range the request gave, whichever spelling named the protocol,
//! and a second authorize of the same rule under the OTHER spelling is the duplicate it is.
//!
//! The rows span what the rule generalises over: each of the four named protocols by its
//! number and by its name, a protocol number the model names nothing for, both ends of the
//! protocol-number range (`IpPermission$IpProtocol`, a single byte), and `-1` for every
//! protocol.

use super::ec2_query::{call, element, emulator, error_code, indexed};
use super::wire::{child_text, document, set_items};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The address range every rule under test grants, so no row's rule differs in its peer.
const CIDR: &str = "198.51.100.0/24";

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One call that must answer HTTP 200, answering its body.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// A VPC and a security group in it, answering the group's id.
async fn a_group(router: &MultiServiceRouter, case: &str, cidr_block: &str) -> String {
    let vpc = ok(router, case, "CreateVpc", &[p("CidrBlock", cidr_block)]).await;
    let vpc_id = element(&vpc, "vpcId").expect("the create reports the VPC it minted");
    let group = ok(
        router,
        case,
        "CreateSecurityGroup",
        &[
            p("VpcId", vpc_id),
            p("GroupName", format!("protocols-{cidr_block}")),
            p("GroupDescription", "the group the protocol rows authorize on"),
        ],
    )
    .await;
    element(&group, "groupId").expect("the create reports the group it minted")
}

/// The inbound permissions the group `group_id` reports, as
/// `(ipProtocol, fromPort, toPort)` triples read out of `ipPermissions`.
async fn reported_permissions(
    router: &MultiServiceRouter,
    case: &str,
    group_id: &str,
) -> Vec<(String, Option<String>, Option<String>)> {
    let body = ok(
        router,
        case,
        "DescribeSecurityGroups",
        &indexed("GroupId", &[group_id]),
    )
    .await;
    let parsed = document(case, &body);
    let group = parsed
        .descendants()
        .find(|node| node.is_element() && child_text(*node, "groupId").as_deref() == Some(group_id))
        .unwrap_or_else(|| panic!("case {case:?}: no group {group_id} in {body}"));
    set_items(group, "ipPermissions")
        .into_iter()
        .map(|item| {
            (
                child_text(item, "ipProtocol").unwrap_or_default(),
                child_text(item, "fromPort"),
                child_text(item, "toPort"),
            )
        })
        .collect()
}

/// One row: the protocol the request names, the port range it asks for, and the protocol and
/// port range the describe must report back.
struct Row {
    case: &'static str,
    /// The `IpProtocol` the authorize sends.
    requested: &'static str,
    /// The port range the authorize sends, where the protocol takes one.
    ports: Option<(i32, i32)>,
    /// The `ipProtocol` the describe must report.
    reported: &'static str,
    /// The `fromPort`/`toPort` the describe must report.
    reported_ports: Option<(i32, i32)>,
}

/// The number the model names each protocol by comes from `IpPermission$IpProtocol`'s
/// "or number (see Protocol Numbers)" and the numbers `CreateNetworkAclEntryRequest$Protocol`
/// states for the same protocols: 6 (TCP), 17 (UDP), 1 (ICMP) and 58 (ICMPv6).
const ROWS: &[Row] = &[
    Row {
        case: "TCP by its number",
        requested: "6",
        ports: Some((80, 80)),
        reported: "tcp",
        reported_ports: Some((80, 80)),
    },
    Row {
        case: "TCP by its name",
        requested: "tcp",
        ports: Some((443, 443)),
        reported: "tcp",
        reported_ports: Some((443, 443)),
    },
    Row {
        case: "UDP by its number",
        requested: "17",
        ports: Some((53, 53)),
        reported: "udp",
        reported_ports: Some((53, 53)),
    },
    Row {
        case: "UDP by its name",
        requested: "udp",
        ports: Some((123, 123)),
        reported: "udp",
        reported_ports: Some((123, 123)),
    },
    Row {
        case: "ICMP by its number",
        requested: "1",
        ports: Some((8, -1)),
        reported: "icmp",
        reported_ports: Some((8, -1)),
    },
    Row {
        case: "ICMPv6 by its number",
        requested: "58",
        ports: Some((-1, -1)),
        reported: "icmpv6",
        reported_ports: Some((-1, -1)),
    },
    Row {
        case: "a protocol number the model names nothing for",
        requested: "47",
        ports: None,
        reported: "47",
        reported_ports: None,
    },
    Row {
        case: "the first protocol number",
        requested: "0",
        ports: None,
        reported: "0",
        reported_ports: None,
    },
    Row {
        case: "the last protocol number",
        requested: "255",
        ports: None,
        reported: "255",
        reported_ports: None,
    },
    Row {
        case: "every protocol",
        requested: "-1",
        ports: None,
        reported: "-1",
        reported_ports: None,
    },
];

/// The authorize `row` describes, on the group `group_id`. Answers the HTTP status and body
/// so a caller can assert on a refusal too.
async fn authorize(
    router: &MultiServiceRouter,
    group_id: &str,
    row: &Row,
) -> (u16, String) {
    let mut params = vec![
        p("GroupId", group_id),
        p("IpPermissions.1.IpProtocol", row.requested),
        p("IpPermissions.1.IpRanges.1.CidrIp", CIDR),
    ];
    if let Some((from, to)) = row.ports {
        params.push(p("IpPermissions.1.FromPort", from.to_string()));
        params.push(p("IpPermissions.1.ToPort", to.to_string()));
    }
    call(router, REGION, "AuthorizeSecurityGroupIngress", &params).await
}

#[tokio::test]
async fn a_rule_reads_back_under_the_name_of_the_protocol_it_names() {
    let (router, _engine) = emulator();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // One group per row, so no row's rules are read beside another's.
        let group_id = a_group(&router, case, &format!("10.{}.0.0/16", 40 + index)).await;
        let (status, body) = authorize(&router, &group_id, row).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from the authorize, got {status} with body {body}"
        );
        // The authorize's own answer names the protocol the rule was stored under.
        assert_eq!(
            element(&body, "referencedGroupInfo"),
            None,
            "case {case:?}: a rule on an address range references no group, got {body}"
        );
        assert_eq!(
            element(&body, "ipProtocol").as_deref(),
            Some(row.reported),
            "case {case:?}: expected the authorize to answer protocol {:?}, got {body}",
            row.reported
        );

        let reported = reported_permissions(&router, case, &group_id).await;
        let expected = vec![(
            row.reported.to_string(),
            row.reported_ports.map(|(from, _)| from.to_string()),
            row.reported_ports.map(|(_, to)| to.to_string()),
        )];
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the described permissions {expected:?}, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn one_protocol_under_two_spellings_is_one_rule() {
    let (router, _engine) = emulator();
    // The pairs of spellings the model gives one protocol: the number and the name.
    struct Spelling {
        case: &'static str,
        number: &'static str,
        name: &'static str,
        ports: Option<(i32, i32)>,
    }
    let pairs: [Spelling; 4] = [
        Spelling {
            case: "TCP",
            number: "6",
            name: "tcp",
            ports: Some((8080, 8080)),
        },
        Spelling {
            case: "UDP",
            number: "17",
            name: "udp",
            ports: Some((5000, 5000)),
        },
        Spelling {
            case: "ICMP",
            number: "1",
            name: "icmp",
            ports: Some((0, -1)),
        },
        Spelling {
            case: "ICMPv6",
            number: "58",
            name: "icmpv6",
            ports: Some((-1, -1)),
        },
    ];
    for (
        index,
        Spelling {
            case,
            number,
            name,
            ports,
        },
    ) in pairs.into_iter().enumerate()
    {
        let group_id = a_group(&router, case, &format!("10.{}.0.0/16", 60 + index)).await;
        let by_number = Row {
            case,
            requested: number,
            ports,
            reported: name,
            reported_ports: ports,
        };
        let (status, body) = authorize(&router, &group_id, &by_number).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 authorizing by number, got {status} with {body}"
        );
        // The SAME rule, named by the protocol's other spelling: the group would hold it
        // twice, which is the duplicate refusal.
        let by_name = Row {
            case,
            requested: name,
            ports,
            reported: name,
            reported_ports: ports,
        };
        let (status, body) = authorize(&router, &group_id, &by_name).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 re-authorizing by name, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidPermission.Duplicate",
            "case {case:?}: expected the duplicate class, got {body}"
        );
        // And the group still holds the one rule.
        let reported = reported_permissions(&router, case, &group_id).await;
        assert_eq!(
            reported.len(),
            1,
            "case {case:?}: expected the group to hold one rule, got {reported:?}"
        );
    }
}
