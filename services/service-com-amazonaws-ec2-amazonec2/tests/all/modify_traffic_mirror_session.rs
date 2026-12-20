// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `ModifyTrafficMirrorSession`, driven over the wire the service
//! actually speaks — `ec2Query`, an `application/x-www-form-urlencoded` POST whose body
//! carries `Action=<Operation>`, answered with XML (README.md / OPERATIONS.md "Wire
//! protocol") — through the crate's shared [`super::ec2_query`] harness.
//!
//! The rules under test:
//!
//! 1. "Modifies a Traffic Mirror session" (`ModifyTrafficMirrorSession`): the members the
//!    REQUEST carries are written into the stored session, every member it does not carry
//!    keeps the value the create left, and `DescribeTrafficMirrorSessions` reports the same
//!    record afterwards — so the answer is the store rather than the request object.
//! 2. "The properties that you want to remove from the Traffic Mirror session. When you
//!    remove a property from a Traffic Mirror session, the property is set to the default"
//!    (`ModifyTrafficMirrorSessionRequest$RemoveFields`): a removed `description` leaves the
//!    session carrying none, a removed `packet-length` goes back to the default the session's
//!    TARGET decides — 8500 for a Network Load Balancer target, no length at all for any
//!    other — and a removed `virtual-network-id` is replaced by an identifier no other
//!    session of the account uses, since "an account-wide unique ID is chosen"
//!    (`CreateTrafficMirrorSessionRequest$VirtualNetworkId`) is what a create that names none
//!    gets. A property the request both assigns and removes is refused
//!    `InvalidParameterCombination`, and a field outside the modelled
//!    `TrafficMirrorSessionField` catalog is refused `InvalidParameterValue`.
//! 3. The bounded integers are held to the ranges their members publish — `SessionNumber`
//!    "Valid values are 1-32766", `VirtualNetworkId` the 24-bit VXLAN network identifier of
//!    RFC 7348, and `PacketLength` both the range its parameter layer names at all and the
//!    documented maximum, "Valid values are 1-8500. Setting a PacketLength greater than 8500
//!    will result in an error response" — so each published bound is accepted, a value past a
//!    bound is refused `InvalidParameterValue` in the sentence that bound's layer words, and
//!    the stored session is left exactly as it was.
//! 4. A session, filter or target id this account holds no resource for is refused with the
//!    code that id is resolved under, and `DryRun` answers `DryRunOperation` (HTTP 412):
//!    neither changes the stored session.
//!
//! Each table row is a distinct input along what the rule generalises over — which members
//! the request assigns, which property it removes, which kind of target decides the default,
//! which bound is probed and which named resource is unresolvable — so no row is the
//! specification. The session every row starts from is minted by
//! `CreateTrafficMirrorSession` itself, over the same wire, so what this suite modifies is
//! what that create stores; the create's own rules are the subject of
//! [`super::create_traffic_mirror_session`], and what a describe and a delete do with a
//! stored session the subject of [`super::traffic_mirror_sessions`].

use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, INVALID_PARAMETER_COMBINATION,
    INVALID_PARAMETER_VALUE, INVALID_TRAFFIC_MIRROR_FILTER_ID_NOT_FOUND,
    INVALID_TRAFFIC_MIRROR_SESSION_ID_NOT_FOUND, INVALID_TRAFFIC_MIRROR_TARGET_ID_NOT_FOUND,
    NETWORK_LOAD_BALANCER_DEFAULT_PACKET_LENGTH, TRAFFIC_MIRROR_PACKET_LENGTH_PARAMETER_RANGE,
    TRAFFIC_MIRROR_PACKET_LENGTH_RANGE, TRAFFIC_MIRROR_SESSION_NUMBER_RANGE,
    TRAFFIC_MIRROR_VIRTUAL_NETWORK_ID_RANGE,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::create_traffic_mirror_session::{fixtures, Fixtures};
use super::ec2_query::{call, element, error_code, error_message};
use super::wire::{child_text, document};

/// The Region every call here is signed for. A Traffic Mirror session is named by an id
/// unique across this store and the modelled shape names no Region, so the Region only
/// selects the envelope.
const REGION: &str = "us-west-2";

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One request's form parameters, as the ec2Query harness takes them.
type Params = Vec<(String, String)>;

/// One Traffic Mirror session as a response REPORTED it: every member of the modelled
/// `TrafficMirrorSession` shape as XML text
/// (`smithy_query(query="shape",shape="TrafficMirrorSession")`), so a member the response
/// omits is `None` and one it reports empty is `Some("")` — the two cases an optional member
/// has to be told apart by, and a create, a modify and a describe of one session are compared
/// member for member.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Reported {
    id: Option<String>,
    traffic_mirror_target_id: Option<String>,
    traffic_mirror_filter_id: Option<String>,
    network_interface_id: Option<String>,
    owner_id: Option<String>,
    packet_length: Option<String>,
    session_number: Option<String>,
    virtual_network_id: Option<String>,
    description: Option<String>,
}

/// The one Traffic Mirror session `body` reports, or a panic naming the case.
fn one(case: &str, body: &str) -> Reported {
    let parsed = document(case, body);
    let mut found: Vec<Reported> = parsed
        .descendants()
        .filter(|node| node.is_element() && child_text(*node, "trafficMirrorSessionId").is_some())
        .map(|node| Reported {
            id: child_text(node, "trafficMirrorSessionId"),
            traffic_mirror_target_id: child_text(node, "trafficMirrorTargetId"),
            traffic_mirror_filter_id: child_text(node, "trafficMirrorFilterId"),
            network_interface_id: child_text(node, "networkInterfaceId"),
            owner_id: child_text(node, "ownerId"),
            packet_length: child_text(node, "packetLength"),
            session_number: child_text(node, "sessionNumber"),
            virtual_network_id: child_text(node, "virtualNetworkId"),
            description: child_text(node, "description"),
        })
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one Traffic Mirror session in {body}"
    );
    found.remove(0)
}

/// One `ModifyTrafficMirrorSession` call naming `id`, with `extra` form fields beside it.
async fn modify(
    router: &MultiServiceRouter,
    id: &str,
    extra: &[(String, String)],
) -> (u16, String) {
    let mut params = vec![p("TrafficMirrorSessionId", id)];
    params.extend_from_slice(extra);
    call(router, REGION, "ModifyTrafficMirrorSession", &params).await
}

/// The session `id` names, as `DescribeTrafficMirrorSessions` reports it — the read that says
/// what a LATER caller sees, which is what a modification has to have changed.
async fn described(router: &MultiServiceRouter, case: &str, id: &str) -> Reported {
    let (status, body) = call(
        router,
        REGION,
        "DescribeTrafficMirrorSessions",
        &[p("TrafficMirrorSessionId.1", id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeTrafficMirrorSessions must succeed, got {status} with body {body}"
    );
    one(case, &body)
}

/// Which of the account's two targets a session mirrors to. The KIND of destination is what
/// decides the default `PacketLength`, so it is part of every table here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TargetKind {
    /// A target whose destination is a network interface.
    Interface,
    /// A target whose destination is a Network Load Balancer.
    LoadBalancer,
}

impl TargetKind {
    /// The target id of this kind among the account's resources in `built`.
    fn id(self, built: &Fixtures) -> String {
        match self {
            TargetKind::Interface => built.interface_target_id.clone(),
            TargetKind::LoadBalancer => built.load_balancer_target_id.clone(),
        }
    }
}

/// The session every table row starts from: created through `CreateTrafficMirrorSession`
/// itself, so what is modified below is what that create stored.
///
/// `session_number` is given by the caller because a store may hold several of these at once,
/// and each row's starting session is a session of its own.
async fn created_session(
    router: &MultiServiceRouter,
    built: &Fixtures,
    case: &str,
    target: TargetKind,
    session_number: i32,
) -> Reported {
    let (status, body) = call(
        router,
        REGION,
        "CreateTrafficMirrorSession",
        &[
            p("NetworkInterfaceId", built.network_interface_id.clone()),
            p(
                "TrafficMirrorFilterId",
                built.traffic_mirror_filter_id.clone(),
            ),
            p("TrafficMirrorTargetId", target.id(built)),
            p("SessionNumber", session_number.to_string()),
            p("PacketLength", "100"),
            p("VirtualNetworkId", "7"),
            p("Description", "as created"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateTrafficMirrorSession must succeed, got {status} with body {body}"
    );
    one(case, &body)
}

/// The id of `session`, or a panic naming the case.
fn id_of(case: &str, session: &Reported) -> String {
    session
        .id
        .clone()
        .unwrap_or_else(|| panic!("case {case:?}: the created session must carry an id"))
}

/// One row of the assignment table: the members one `ModifyTrafficMirrorSession` assigns.
#[derive(Clone, Debug, Default)]
struct AssignRow {
    case: &'static str,
    /// The target the modification moves the session to, or `None` to leave it where it is.
    target: Option<TargetKind>,
    /// Whether the modification moves the session onto the account's SECOND filter.
    second_filter: bool,
    packet_length: Option<i32>,
    session_number: Option<i32>,
    virtual_network_id: Option<i32>,
    description: Option<&'static str>,
}

/// The rows the assignment table is driven over: one for each member the request can assign,
/// each bounded member at a published bound, and one row assigning every member at once — so
/// "only what the request carries changes" is asked of each member alone and of all together.
const ASSIGN_ROWS: &[AssignRow] = &[
    AssignRow {
        case: "a modification that assigns nothing at all",
        target: None,
        second_filter: false,
        packet_length: None,
        session_number: None,
        virtual_network_id: None,
        description: None,
    },
    AssignRow {
        case: "a new description",
        target: None,
        second_filter: false,
        packet_length: None,
        session_number: None,
        virtual_network_id: None,
        description: Some("mirror: ingress/egress — grün"),
    },
    AssignRow {
        case: "the lowest packet length",
        target: None,
        second_filter: false,
        packet_length: Some(1),
        session_number: None,
        virtual_network_id: None,
        description: None,
    },
    AssignRow {
        case: "the highest packet length and the highest session number",
        target: None,
        second_filter: false,
        packet_length: Some(8_500),
        session_number: Some(32_766),
        virtual_network_id: None,
        description: None,
    },
    AssignRow {
        case: "the widest virtual network id a VXLAN header carries",
        target: None,
        second_filter: false,
        packet_length: None,
        session_number: None,
        virtual_network_id: Some(16_777_215),
        description: None,
    },
    AssignRow {
        case: "another filter to mirror by",
        target: None,
        second_filter: true,
        packet_length: None,
        session_number: None,
        virtual_network_id: None,
        description: None,
    },
    AssignRow {
        case: "another target to mirror to",
        target: Some(TargetKind::LoadBalancer),
        second_filter: false,
        packet_length: None,
        session_number: None,
        virtual_network_id: None,
        description: None,
    },
    AssignRow {
        case: "every member the request can assign, at once",
        target: Some(TargetKind::LoadBalancer),
        second_filter: true,
        packet_length: Some(4_242),
        session_number: Some(2),
        virtual_network_id: Some(0),
        description: Some("d"),
    },
];

/// RULE 1: the members the request assigns are written into the stored session, every other
/// member keeps the value the create left, and the next describe reports exactly what the
/// modification answered.
#[tokio::test]
async fn assigned_members_are_written_and_every_other_member_is_kept() {
    let (router, engine) = super::ec2_query::emulator();
    let built = fixtures(&router, &engine, "the account's mirroring resources").await;
    let second_filter_id = {
        let (status, body) = call(&router, REGION, "CreateTrafficMirrorFilter", &[]).await;
        assert_eq!(
            status, 200,
            "CreateTrafficMirrorFilter must succeed for the second filter, got {status} with \
             body {body}"
        );
        element(&body, "trafficMirrorFilterId")
            .unwrap_or_else(|| panic!("no <trafficMirrorFilterId> in {body}"))
    };

    for (row_index, row) in ASSIGN_ROWS.iter().enumerate() {
        let case = row.case;
        // Each row starts from its own freshly created session, numbered so the rows can
        // share one store.
        let created = created_session(
            &router,
            &built,
            case,
            TargetKind::Interface,
            i32::try_from(row_index).expect("the table is short") + 1,
        )
        .await;
        let id = id_of(case, &created);

        let mut params: Params = Vec::new();
        let mut expected = created.clone();
        if let Some(target) = row.target {
            let target_id = target.id(&built);
            params.push(p("TrafficMirrorTargetId", target_id.clone()));
            expected.traffic_mirror_target_id = Some(target_id);
        }
        if row.second_filter {
            params.push(p("TrafficMirrorFilterId", second_filter_id.clone()));
            expected.traffic_mirror_filter_id = Some(second_filter_id.clone());
        }
        if let Some(packet_length) = row.packet_length {
            params.push(p("PacketLength", packet_length.to_string()));
            expected.packet_length = Some(packet_length.to_string());
        }
        if let Some(session_number) = row.session_number {
            params.push(p("SessionNumber", session_number.to_string()));
            expected.session_number = Some(session_number.to_string());
        }
        if let Some(virtual_network_id) = row.virtual_network_id {
            params.push(p("VirtualNetworkId", virtual_network_id.to_string()));
            expected.virtual_network_id = Some(virtual_network_id.to_string());
        }
        if let Some(description) = row.description {
            params.push(p("Description", description));
            expected.description = Some(description.to_string());
        }

        let (status, body) = modify(&router, &id, &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body}"
        );
        let answered = one(case, &body);
        assert_eq!(
            answered, expected,
            "case {case:?}: expected the modified session {expected:?}, got {answered:?}"
        );

        let read_back = described(&router, case, &id).await;
        assert_eq!(
            read_back, expected,
            "case {case:?}: the describe must report what the modification answered, got \
             {read_back:?}"
        );
    }
}

/// One row of the removal table: the property one request removes and the kind of target the
/// session mirrors to, since the target is what decides the default packet length.
#[derive(Clone, Copy, Debug)]
struct RemoveRow {
    case: &'static str,
    target: TargetKind,
    /// The members of the modelled `TrafficMirrorSessionField` enum the request names.
    fields: &'static [&'static str],
}

/// The rows the removal table is driven over: each property of the modelled
/// `TrafficMirrorSessionField` catalog alone (`smithy_query(query="shape",
/// shape="TrafficMirrorSessionField")`), over both kinds of target, and all three at once.
const REMOVE_ROWS: &[RemoveRow] = &[
    RemoveRow {
        case: "the description of a session to an interface target",
        target: TargetKind::Interface,
        fields: &["description"],
    },
    RemoveRow {
        case: "the packet length of a session to an interface target",
        target: TargetKind::Interface,
        fields: &["packet-length"],
    },
    RemoveRow {
        case: "the packet length of a session to a load balancer target",
        target: TargetKind::LoadBalancer,
        fields: &["packet-length"],
    },
    RemoveRow {
        case: "the virtual network id of a session to an interface target",
        target: TargetKind::Interface,
        fields: &["virtual-network-id"],
    },
    RemoveRow {
        case: "every removable property of a session to a load balancer target",
        target: TargetKind::LoadBalancer,
        fields: &["description", "packet-length", "virtual-network-id"],
    },
];

/// RULE 2: a property named in `RemoveFields` goes back to the default a create that named
/// none would have left it at — no description, the packet length the session's TARGET
/// decides, and an identifier no other session of the account uses for the virtual network id
/// — and the next describe reports the same.
#[tokio::test]
async fn a_removed_property_goes_back_to_its_default() {
    for (row_index, row) in REMOVE_ROWS.iter().enumerate() {
        let case = row.case;
        let (router, engine) = super::ec2_query::emulator();
        let built = fixtures(&router, &engine, case).await;
        // A neighbour session, so "an account-wide unique id" is asked of a store that holds
        // more than the session under test.
        created_session(&router, &built, case, TargetKind::Interface, 1).await;
        let created = created_session(
            &router,
            &built,
            case,
            row.target,
            i32::try_from(row_index).expect("the table is short") + 2,
        )
        .await;
        let id = id_of(case, &created);

        let params: Params = row
            .fields
            .iter()
            .enumerate()
            .map(|(index, field)| p(&format!("RemoveField.{}", index + 1), *field))
            .collect();
        let (status, body) = modify(&router, &id, &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body}"
        );
        let answered = one(case, &body);

        if row.fields.contains(&"description") {
            assert_eq!(
                answered.description, None,
                "case {case:?}: a removed description leaves the session carrying none, got \
                 {answered:?}"
            );
        }
        if row.fields.contains(&"packet-length") {
            // "For sessions with Network Load Balancer (NLB) Traffic Mirror targets the
            // default PacketLength will be set to 8500", and for any other target "do not
            // specify this parameter when you want to mirror the entire packet"
            // (`CreateTrafficMirrorSessionRequest$PacketLength`).
            let expected = match row.target {
                TargetKind::LoadBalancer => {
                    Some(NETWORK_LOAD_BALANCER_DEFAULT_PACKET_LENGTH.to_string())
                }
                TargetKind::Interface => None,
            };
            assert_eq!(
                answered.packet_length, expected,
                "case {case:?}: expected the packet length its target decides ({expected:?}), \
                 got {answered:?}"
            );
        }
        if row.fields.contains(&"virtual-network-id") {
            let chosen: i32 = answered
                .virtual_network_id
                .as_deref()
                .unwrap_or_default()
                .parse()
                .unwrap_or_else(|_| {
                    panic!("case {case:?}: expected a chosen virtual network id, got {answered:?}")
                });
            let (lowest, widest) = TRAFFIC_MIRROR_VIRTUAL_NETWORK_ID_RANGE;
            assert!(
                (lowest..=widest).contains(&chosen),
                "case {case:?}: expected an identifier a VXLAN header carries, got {chosen}"
            );
            assert_ne!(
                answered.virtual_network_id, created.virtual_network_id,
                "case {case:?}: a removed virtual network id is replaced rather than kept, got \
                 {answered:?}"
            );
            let sharing = engine
                .state::<Ec2State>()
                .lock()
                .traffic_mirror_sessions
                .values()
                .filter(|session| session.virtual_network_id == Some(chosen))
                .count();
            assert_eq!(
                sharing, 1,
                "case {case:?}: the chosen identifier must be account-wide unique, {sharing} \
                 sessions carry {chosen}"
            );
        }
        // The members the request named nothing about are untouched, whatever it removed.
        assert_eq!(
            (
                &answered.id,
                &answered.network_interface_id,
                &answered.owner_id,
                &answered.session_number,
                &answered.traffic_mirror_filter_id,
                &answered.traffic_mirror_target_id,
            ),
            (
                &created.id,
                &created.network_interface_id,
                &created.owner_id,
                &created.session_number,
                &created.traffic_mirror_filter_id,
                &created.traffic_mirror_target_id,
            ),
            "case {case:?}: a removal changes only the properties it names, got {answered:?} \
             from {created:?}"
        );

        let read_back = described(&router, case, &id).await;
        assert_eq!(
            read_back, answered,
            "case {case:?}: the describe must report what the removal answered, got \
             {read_back:?}"
        );
    }
}

/// RULE 2, the refusals: a property the request both assigns and removes asks two
/// incompatible things of one field, and a field outside the modelled catalog names no
/// property at all. Neither changes the stored session.
#[tokio::test]
async fn a_field_both_assigned_and_removed_or_outside_the_catalog_is_refused() {
    let (router, engine) = super::ec2_query::emulator();
    let built = fixtures(&router, &engine, "the account's mirroring resources").await;
    let created = created_session(
        &router,
        &built,
        "the session every refusal is asked about",
        TargetKind::Interface,
        1,
    )
    .await;
    let id = id_of("the session every refusal is asked about", &created);

    // Each removable property, named beside the member that assigns it.
    let conflicts: [(&str, &str, &str); 3] = [
        ("description", "Description", "a new description"),
        ("packet-length", "PacketLength", "250"),
        ("virtual-network-id", "VirtualNetworkId", "9"),
    ];
    for (field, member, value) in conflicts {
        let case = format!("{member} assigned and {field} removed");
        let (status, body) = modify(
            &router,
            &id,
            &[p(member, value), p("RemoveField.1", field)],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_PARAMETER_COMBINATION,
            "case {case:?}: expected {INVALID_PARAMETER_COMBINATION}, got {body}"
        );
        assert_eq!(
            described(&router, &case, &id).await,
            created,
            "case {case:?}: a refused modification changes nothing"
        );
    }

    // A word the modelled `TrafficMirrorSessionField` catalog does not carry: the catalog is
    // `description | packet-length | virtual-network-id`, so a field of ANOTHER Traffic
    // Mirror catalog is outside this one too.
    for field in ["protocol", "source-port-range", "Description", "not-a-field"] {
        let case = format!("the field {field:?}");
        let (status, body) = modify(&router, &id, &[p("RemoveField.1", field)]).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_PARAMETER_VALUE,
            "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            format!("No Field exists with name: {field}"),
            "case {case:?}: expected the sentence EC2 words an unreadable field with, got {body}"
        );
        assert_eq!(
            described(&router, &case, &id).await,
            created,
            "case {case:?}: a refused modification changes nothing"
        );
    }
}

/// RULE 3: each bounded member is accepted at every published bound and refused one past it,
/// in the sentence this surface words a range refusal with, and a refusal leaves the stored
/// session exactly as it was.
#[tokio::test]
async fn a_bounded_member_is_held_to_its_published_range() {
    let (lowest_number, highest_number) = TRAFFIC_MIRROR_SESSION_NUMBER_RANGE;
    let (shortest_packet, longest_packet) = TRAFFIC_MIRROR_PACKET_LENGTH_RANGE;
    let (shortest_parameter, longest_parameter) = TRAFFIC_MIRROR_PACKET_LENGTH_PARAMETER_RANGE;
    let (lowest_network, widest_network) = TRAFFIC_MIRROR_VIRTUAL_NETWORK_ID_RANGE;

    /// What one probe expects: the value accepted, or the message the refusal carries.
    enum Expect {
        Accepted,
        Refused(String),
    }

    // The sentence the Traffic Mirror modifications word a bounded member's range refusal
    // with, built for the member and the bounds of the range that refused the value.
    let out_of_range = |member: &str, (min, max): (i32, i32)| {
        Expect::Refused(format!("{member} is outside the allowed range of {min}-{max}"))
    };
    // The sentence this crate words a value above the member's DOCUMENTED maximum with — the
    // one `CreateTrafficMirrorSession` refuses the same member above the same maximum with.
    let above_documented_maximum = |value: i64| {
        Expect::Refused(format!(
            "Value ({value}) for parameter packetLength is invalid. Valid values are from \
             {shortest_packet} to {longest_packet}."
        ))
    };

    // Each member at both published bounds, at the value one past each bound, and — for the
    // packet length, which publishes a parameter range wider than its documented maximum —
    // inside the parameter range but above that maximum, and past the parameter range too.
    let probes: Vec<(&str, i64, Expect)> = vec![
        ("SessionNumber", i64::from(lowest_number), Expect::Accepted),
        ("SessionNumber", i64::from(highest_number), Expect::Accepted),
        (
            "SessionNumber",
            i64::from(lowest_number) - 1,
            out_of_range("SessionNumber", TRAFFIC_MIRROR_SESSION_NUMBER_RANGE),
        ),
        (
            "SessionNumber",
            i64::from(highest_number) + 1,
            out_of_range("SessionNumber", TRAFFIC_MIRROR_SESSION_NUMBER_RANGE),
        ),
        ("PacketLength", i64::from(shortest_packet), Expect::Accepted),
        ("PacketLength", i64::from(longest_packet), Expect::Accepted),
        (
            "PacketLength",
            i64::from(shortest_parameter) - 1,
            out_of_range("PacketLength", TRAFFIC_MIRROR_PACKET_LENGTH_PARAMETER_RANGE),
        ),
        (
            "PacketLength",
            i64::from(longest_packet) + 1,
            above_documented_maximum(i64::from(longest_packet) + 1),
        ),
        (
            "PacketLength",
            i64::from(longest_parameter),
            above_documented_maximum(i64::from(longest_parameter)),
        ),
        (
            "PacketLength",
            i64::from(longest_parameter) + 1,
            out_of_range("PacketLength", TRAFFIC_MIRROR_PACKET_LENGTH_PARAMETER_RANGE),
        ),
        (
            "VirtualNetworkId",
            i64::from(lowest_network),
            Expect::Accepted,
        ),
        (
            "VirtualNetworkId",
            i64::from(widest_network),
            Expect::Accepted,
        ),
        (
            "VirtualNetworkId",
            i64::from(lowest_network) - 1,
            out_of_range(
                "VirtualNetworkId",
                TRAFFIC_MIRROR_VIRTUAL_NETWORK_ID_RANGE,
            ),
        ),
        (
            "VirtualNetworkId",
            i64::from(widest_network) + 1,
            out_of_range(
                "VirtualNetworkId",
                TRAFFIC_MIRROR_VIRTUAL_NETWORK_ID_RANGE,
            ),
        ),
    ];

    let (router, engine) = super::ec2_query::emulator();
    let built = fixtures(&router, &engine, "the account's mirroring resources").await;

    for (member, value, expect) in probes {
        let case = format!("{member} = {value}");
        let created =
            created_session(&router, &built, &case, TargetKind::Interface, 1_000).await;
        let id = id_of(&case, &created);

        let (status, body) = modify(&router, &id, &[p(member, value.to_string())]).await;
        match expect {
            Expect::Accepted => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a published bound is accepted, got {status} with body {body}"
                );
                let answered = one(&case, &body);
                let mut expected = created.clone();
                match member {
                    "SessionNumber" => expected.session_number = Some(value.to_string()),
                    "PacketLength" => expected.packet_length = Some(value.to_string()),
                    _ => expected.virtual_network_id = Some(value.to_string()),
                }
                assert_eq!(
                    answered, expected,
                    "case {case:?}: expected {expected:?}, got {answered:?}"
                );
            }
            Expect::Refused(message) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: a value past the bound is refused, got {status} with body \
                     {body}"
                );
                assert_eq!(
                    error_code(&body),
                    INVALID_PARAMETER_VALUE,
                    "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got {body}"
                );
                assert_eq!(
                    error_message(&body),
                    message,
                    "case {case:?}: expected the sentence this surface words the refusal with, \
                     got {body}"
                );
                assert_eq!(
                    described(&router, &case, &id).await,
                    created,
                    "case {case:?}: a refused modification changes nothing"
                );
            }
        }

        // The session this probe modified is removed, so the next probe starts from a store
        // holding only what it created.
        let (status, body) = call(
            &router,
            REGION,
            "DeleteTrafficMirrorSession",
            &[p("TrafficMirrorSessionId", id.clone())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteTrafficMirrorSession must succeed, got {status} with body \
             {body}"
        );
    }
}

/// RULE 4: a session, filter or target id this account holds no resource for is refused with
/// the code that id is resolved under, and `DryRun` answers `DryRunOperation`. Neither
/// changes the stored session.
#[tokio::test]
async fn an_unresolvable_id_or_a_dry_run_changes_nothing() {
    let (router, engine) = super::ec2_query::emulator();
    let built = fixtures(&router, &engine, "the account's mirroring resources").await;
    let created = created_session(
        &router,
        &built,
        "the session every refusal is asked about",
        TargetKind::Interface,
        1,
    )
    .await;
    let id = id_of("the session every refusal is asked about", &created);

    // The shapes of an id that names no Traffic Mirror session: the long 17-hex form the
    // store mints, the all-zero suffix of it, the short 8-hex form of EC2's older ids, a
    // non-hex suffix, a suffix-less prefix, another resource kind's id, and text that is no
    // id at all. `TrafficMirrorSessionId` publishes no pattern, so one code covers them all.
    for unknown in [
        "tms-0123456789abcdef0",
        "tms-00000000000000000",
        "tms-00000000",
        "tms-not-hex",
        "tms-",
        "tmf-0123456789abcdef0",
        "not-an-id-at-all",
    ] {
        let case = format!("the session id {unknown:?}");
        let (status, body) = modify(&router, unknown, &[p("Description", "ignored")]).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_TRAFFIC_MIRROR_SESSION_ID_NOT_FOUND,
            "case {case:?}: expected {INVALID_TRAFFIC_MIRROR_SESSION_ID_NOT_FOUND}, got {body}"
        );
        assert!(
            error_message(&body).contains(unknown),
            "case {case:?}: the message names the id the request gave, got {body}"
        );
    }

    // A filter and a target the account does not hold, each refused under its own code.
    let unresolvable: [(&str, &str, &str); 2] = [
        (
            "TrafficMirrorFilterId",
            "tmf-0123456789abcdef0",
            INVALID_TRAFFIC_MIRROR_FILTER_ID_NOT_FOUND,
        ),
        (
            "TrafficMirrorTargetId",
            "tmt-0123456789abcdef0",
            INVALID_TRAFFIC_MIRROR_TARGET_ID_NOT_FOUND,
        ),
    ];
    for (member, value, code) in unresolvable {
        let case = format!("{member} = {value}");
        let (status, body) = modify(&router, &id, &[p(member, value)]).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            code,
            "case {case:?}: expected {code}, got {body}"
        );
        assert_eq!(
            described(&router, &case, &id).await,
            created,
            "case {case:?}: a refused modification changes nothing"
        );
    }

    // DryRun over a modification that WOULD have succeeded: answered `DryRunOperation`, with
    // the session left as it was.
    let case = "a dry run over a modification that would have succeeded";
    let (status, body) = modify(
        &router,
        &id,
        &[
            p("Description", "never stored"),
            p("PacketLength", "250"),
            p("DryRun", "true"),
        ],
    )
    .await;
    assert_eq!(
        status, 412,
        "case {case:?}: expected HTTP 412, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        "DryRunOperation",
        "case {case:?}: expected DryRunOperation, got {body}"
    );
    assert_eq!(
        described(&router, case, &id).await,
        created,
        "case {case:?}: a dry run changes nothing"
    );

    // DryRun over a modification that would have been REFUSED is answered with that refusal
    // instead, so the flag reports what the call would really have done.
    let case = "a dry run over a modification that would have been refused";
    let (status, body) = modify(
        &router,
        &id,
        &[p("PacketLength", "8501"), p("DryRun", "true")],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        INVALID_PARAMETER_VALUE,
        "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got {body}"
    );
}
