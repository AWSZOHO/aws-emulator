// SPDX-License-Identifier: CC0-1.0

//! How a Voice Connector GROUP's CALL DISTRIBUTION is written, end to end over the wire.
//!
//! Two rules, each pinned over a SET of inputs rather than one request:
//!
//! 1. Calls reach the members of a load-balanced group EVENLY, so a per-item routing
//!    priority states an order such a group does not have: a group write that names
//!    `LoadBalancedDistribution` while any of its `VoiceConnectorItems` carries a `Priority`
//!    is refused `BadRequestException` (400) and writes nothing — neither the create nor the
//!    update, which are the two operations that write a group's routing. Naming that
//!    distribution type with no priority stated, or stating priorities under the other
//!    distribution type, is accepted: the refusal keys on the PAIRING.
//! 2. `CallDistributionType` is the one OPTIONAL written member of an update, so an update
//!    that does not name one says nothing about the group's distribution mode and the stored
//!    value stays; an update that names one replaces it. The `@required` `Name` and
//!    `VoiceConnectorItems` are replaced by every update either way.
//!
//! The rows differ along the dimensions the rules generalise over: how many connectors the
//! routing names, which of them states a priority, the priority's value, which distribution
//! type is stored before the write and which (if any) the write names, and whether the write
//! is the group's create or its update.
//!
//! The harness is the sibling suites' (`crate::voice_connector_lifecycle`): one shared
//! engine, the service, and the router dispatching signed restJson1 requests to it, so
//! routing, deserialization, the modelled constraints, the handler and the response envelope
//! are all exercised.

use serde_json::{json, Value};
use smithy_server_runtime::multi_service_router::MultiServiceRouter;

use crate::voice_connector_group_deletion::{
    create_group, fetch_group, seed_connectors, BAD_REQUEST_CODE, CALL_DISTRIBUTION_TYPES,
};
use crate::voice_connector_lifecycle::{call, emulator};

/// The distribution type that spreads calls evenly over a group's members, and the one that
/// routes them in the priority order its items state.
/// Source: `smithy_query(query="shape", shape="CallDistributionType")`, whose two values
/// `crate::voice_connector_group_deletion::CALL_DISTRIBUTION_TYPES` carries.
const LOAD_BALANCED: &str = CALL_DISTRIBUTION_TYPES[1];
const PRIORITY_WEIGHTED: &str = CALL_DISTRIBUTION_TYPES[0];

/// The error class a rule this operation enforces is refused under
/// (`smithy_query(query="operation", operation="UpdateVoiceConnectorGroup")` lists
/// `BadRequestException`, `@httpError 400`).
const BAD_REQUEST_CLASS: &str = "BadRequestException";

/// The sentence the service states for a load-balanced write that carries item priorities:
/// fixed text with no variable part — it names neither the items nor the priorities.
const PRIORITIES_NOT_LOAD_BALANCED: &str =
    "VoiceConnectorItems can not include priorities for a Load Balanced Call Distribution Type";

/// Every group this account currently holds, as the listing reports them, so a refused
/// create can be shown to have created nothing.
async fn listed_group_ids(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let reply = call(router, "GET", "/voice-connector-groups?max-results=100", None).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected HTTP 200 from the listing, got {} with body {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    reply.json(case)["VoiceConnectorGroups"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the listing reported no group list"))
        .iter()
        .map(|group| group["VoiceConnectorGroupId"].to_string())
        .collect()
}

/// Assert `reply` is the refusal a load-balanced write carrying item priorities is answered
/// with: the status, the class, the code and the sentence a client branches on.
fn assert_priorities_refused(
    reply: &crate::voice_connector_lifecycle::Reply,
    case: &str,
    expected_status: u16,
) {
    assert_eq!(
        reply.status, expected_status,
        "case {case:?}: expected HTTP {expected_status}, got {} with body {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    assert_eq!(
        reply.error_code(case),
        BAD_REQUEST_CLASS,
        "case {case:?}: expected the {BAD_REQUEST_CLASS} class, got {:?}",
        reply.error_code(case)
    );
    assert_eq!(
        reply.error_type.as_deref(),
        Some(BAD_REQUEST_CLASS),
        "case {case:?}: expected the x-amzn-errortype header to name {BAD_REQUEST_CLASS}, got {:?}",
        reply.error_type
    );
    let body = reply.json(case);
    assert_eq!(
        body["Code"],
        json!(BAD_REQUEST_CODE),
        "case {case:?}: expected the {BAD_REQUEST_CODE} code, got {body}"
    );
    assert_eq!(
        body["Message"],
        json!(PRIORITIES_NOT_LOAD_BALANCED),
        "case {case:?}: expected {PRIORITIES_NOT_LOAD_BALANCED:?}, got {body}"
    );
}

/// The item lists that pair a routing priority with the group's membership, as
/// `(case, items)`: one item with each priority a group's positions admit, the priority on
/// the first, middle and last of several items, and a list where every item states one.
fn items_stating_a_priority(connectors: &[String]) -> Vec<(String, Value)> {
    let mut rows: Vec<(String, Value)> = Vec::new();
    for priority in 1..=3 {
        rows.push((
            format!("one item with priority {priority}"),
            json!([{ "VoiceConnectorId": connectors[0], "Priority": priority }]),
        ));
    }
    rows.push((
        "the priority is on the first of two items".to_string(),
        json!([
            { "VoiceConnectorId": connectors[0], "Priority": 2 },
            { "VoiceConnectorId": connectors[1] },
        ]),
    ));
    rows.push((
        "the priority is on the last of two items".to_string(),
        json!([
            { "VoiceConnectorId": connectors[0] },
            { "VoiceConnectorId": connectors[1], "Priority": 3 },
        ]),
    ));
    rows.push((
        "the priority is on the middle of three items".to_string(),
        json!([
            { "VoiceConnectorId": connectors[0] },
            { "VoiceConnectorId": connectors[1], "Priority": 1 },
            { "VoiceConnectorId": connectors[2] },
        ]),
    ));
    rows.push((
        "every one of three items states a priority".to_string(),
        json!([
            { "VoiceConnectorId": connectors[0], "Priority": 3 },
            { "VoiceConnectorId": connectors[1], "Priority": 2 },
            { "VoiceConnectorId": connectors[2], "Priority": 1 },
        ]),
    ));
    rows
}

/// RULE 1 (the refusal, on the CREATE path): a group whose create names the load-balanced
/// distribution while its items state priorities is refused 400, and no group is created.
#[tokio::test]
async fn a_load_balanced_create_refuses_stated_item_priorities() {
    let router = emulator();
    let connectors = seed_connectors(&router, 3).await;

    for (case, items) in items_stating_a_priority(&connectors) {
        let before = listed_group_ids(&router, &case).await;
        let reply = call(
            &router,
            "POST",
            "/voice-connector-groups",
            Some(json!({
                "Name": "group-load-balanced",
                "CallDistributionType": LOAD_BALANCED,
                "VoiceConnectorItems": items,
            })),
        )
        .await;
        assert_priorities_refused(&reply, &case, 400);
        assert_eq!(
            listed_group_ids(&router, &case).await,
            before,
            "case {case:?}: the refused create added a group"
        );
    }
}

/// RULE 1 (the refusal, on the UPDATE path): the same pairing is refused 400 by an update,
/// and the stored group — its name, its routing with its priorities, and its distribution
/// type — is left exactly as it was.
#[tokio::test]
async fn a_load_balanced_update_refuses_stated_item_priorities() {
    let router = emulator();
    let connectors = seed_connectors(&router, 3).await;

    for (case, items) in items_stating_a_priority(&connectors) {
        // The group the refused update must leave untouched: a priority-weighted group whose
        // own items state priorities, so a committed write would be visible in three members.
        let (id, created) = create_group(
            &router,
            &case,
            json!({
                "Name": "group-before-the-refusal",
                "CallDistributionType": PRIORITY_WEIGHTED,
                "VoiceConnectorItems": [
                    { "VoiceConnectorId": connectors[0], "Priority": 3 },
                ],
            }),
        )
        .await;

        let reply = call(
            &router,
            "PUT",
            &format!("/voice-connector-groups/{id}"),
            Some(json!({
                "Name": "group-after-the-refusal",
                "CallDistributionType": LOAD_BALANCED,
                "VoiceConnectorItems": items,
            })),
        )
        .await;
        assert_priorities_refused(&reply, &case, 400);
        assert_eq!(
            fetch_group(&router, &case, &id).await,
            created,
            "case {case:?}: the refused update changed the stored group"
        );
    }
}

/// RULE 1 (the other half): the refusal keys on the PAIRING, so a load-balanced write whose
/// items state no priority and a priority-stating write under the other distribution type are
/// both accepted and both read back.
#[tokio::test]
async fn the_refusal_keys_on_the_pairing_and_not_on_either_half() {
    let router = emulator();
    let connectors = seed_connectors(&router, 3).await;

    // Each row: a label, the distribution type the write names, and the items it carries.
    let rows: Vec<(String, &str, Value)> = vec![
        (
            "load balanced with no items at all".to_string(),
            LOAD_BALANCED,
            json!([]),
        ),
        (
            "load balanced with one item stating no priority".to_string(),
            LOAD_BALANCED,
            json!([{ "VoiceConnectorId": connectors[0] }]),
        ),
        (
            "load balanced with three items stating no priority".to_string(),
            LOAD_BALANCED,
            json!([
                { "VoiceConnectorId": connectors[0] },
                { "VoiceConnectorId": connectors[1] },
                { "VoiceConnectorId": connectors[2] },
            ]),
        ),
        (
            "priority weighted with one stated priority".to_string(),
            PRIORITY_WEIGHTED,
            json!([{ "VoiceConnectorId": connectors[0], "Priority": 2 }]),
        ),
        (
            "priority weighted with three stated priorities".to_string(),
            PRIORITY_WEIGHTED,
            json!([
                { "VoiceConnectorId": connectors[0], "Priority": 3 },
                { "VoiceConnectorId": connectors[1], "Priority": 2 },
                { "VoiceConnectorId": connectors[2], "Priority": 1 },
            ]),
        ),
    ];

    for (case, distribution_type, items) in rows {
        let (id, created) = create_group(
            &router,
            &case,
            json!({
                "Name": "group-accepted",
                "CallDistributionType": distribution_type,
                "VoiceConnectorItems": items.clone(),
            }),
        )
        .await;
        assert_eq!(
            created["CallDistributionType"],
            json!(distribution_type),
            "case {case:?}: expected the create to report {distribution_type:?}, got {created}"
        );
        assert_eq!(
            fetch_group(&router, &case, &id).await,
            created,
            "case {case:?}: the read-back does not match the create's answer"
        );

        // The same body through the UPDATE path, which writes the same record.
        let updated = call(
            &router,
            "PUT",
            &format!("/voice-connector-groups/{id}"),
            Some(json!({
                "Name": "group-accepted-again",
                "CallDistributionType": distribution_type,
                "VoiceConnectorItems": items,
            })),
        )
        .await;
        assert_eq!(
            updated.status, 202,
            "case {case:?}: expected HTTP 202, got {} with body {:?}",
            updated.status,
            String::from_utf8_lossy(&updated.body)
        );
        let group = updated.json(&case)["VoiceConnectorGroup"].clone();
        assert_eq!(
            group["CallDistributionType"],
            json!(distribution_type),
            "case {case:?}: expected the update to report {distribution_type:?}, got {group}"
        );
        assert_eq!(
            fetch_group(&router, &case, &id).await,
            group,
            "case {case:?}: the read-back does not match the update's answer"
        );
    }
}

/// One row of the distribution-type merge table.
struct MergeCase {
    /// What the row is called in every assertion of it.
    label: String,
    /// The type the group is CREATED with, `None` for a create that names none.
    created_type: Option<&'static str>,
    /// The type the UPDATE names, `None` for an update that names none.
    update_type: Option<&'static str>,
    /// The `VoiceConnectorItems` the update carries.
    items: Value,
    /// The type the update's own answer and every later read must report.
    expected_type: Option<&'static str>,
}

/// The merge table: every distribution type a group can be holding (including none) against
/// an update that names one and an update that does not.
fn merge_cases(connectors: &[String]) -> Vec<MergeCase> {
    vec![
        MergeCase {
            label: "a group with no type, updated without one".to_string(),
            created_type: None,
            update_type: None,
            items: json!([{ "VoiceConnectorId": connectors[0], "Priority": 2 }]),
            expected_type: None,
        },
        MergeCase {
            label: "a priority-weighted group, updated without one".to_string(),
            created_type: Some(PRIORITY_WEIGHTED),
            update_type: None,
            items: json!([{ "VoiceConnectorId": connectors[1], "Priority": 3 }]),
            expected_type: Some(PRIORITY_WEIGHTED),
        },
        MergeCase {
            label: "a load-balanced group, updated without one".to_string(),
            created_type: Some(LOAD_BALANCED),
            update_type: None,
            items: json!([{ "VoiceConnectorId": connectors[1] }]),
            expected_type: Some(LOAD_BALANCED),
        },
        MergeCase {
            label: "a load-balanced group, its membership emptied".to_string(),
            created_type: Some(LOAD_BALANCED),
            update_type: None,
            items: json!([]),
            expected_type: Some(LOAD_BALANCED),
        },
        MergeCase {
            // An update that names no type states nothing about the distribution mode, so the
            // pairing RULE 1 refuses is judged on the type the REQUEST names: this one names
            // none, is accepted, and the stored load-balanced mode is still reported.
            label: "a load-balanced group, updated with stated priorities and no type"
                .to_string(),
            created_type: Some(LOAD_BALANCED),
            update_type: None,
            items: json!([{ "VoiceConnectorId": connectors[2], "Priority": 1 }]),
            expected_type: Some(LOAD_BALANCED),
        },
        MergeCase {
            label: "a group with no type, given one by the update".to_string(),
            created_type: None,
            update_type: Some(PRIORITY_WEIGHTED),
            items: json!([{ "VoiceConnectorId": connectors[0], "Priority": 1 }]),
            expected_type: Some(PRIORITY_WEIGHTED),
        },
        MergeCase {
            label: "a priority-weighted group, made load balanced".to_string(),
            created_type: Some(PRIORITY_WEIGHTED),
            update_type: Some(LOAD_BALANCED),
            items: json!([{ "VoiceConnectorId": connectors[0] }]),
            expected_type: Some(LOAD_BALANCED),
        },
        MergeCase {
            label: "a load-balanced group, made priority weighted".to_string(),
            created_type: Some(LOAD_BALANCED),
            update_type: Some(PRIORITY_WEIGHTED),
            items: json!([{ "VoiceConnectorId": connectors[2], "Priority": 2 }]),
            expected_type: Some(PRIORITY_WEIGHTED),
        },
    ]
}

/// RULE 2: an update that does not name a `CallDistributionType` leaves the stored one as it
/// stands — in its own answer and in every later read — while one that names a type replaces
/// it. Driven over every distribution type a group can be holding, including none.
#[tokio::test]
async fn an_update_without_a_distribution_type_keeps_the_stored_one() {
    let router = emulator();
    let connectors = seed_connectors(&router, 3).await;

    for MergeCase {
        label: case,
        created_type,
        update_type,
        items,
        expected_type,
    } in merge_cases(&connectors)
    {
        let mut create_body = json!({
            "Name": "group-distribution-probe",
            "VoiceConnectorItems": [{ "VoiceConnectorId": connectors[0] }],
        });
        if let Some(distribution_type) = created_type {
            create_body["CallDistributionType"] = json!(distribution_type);
        }
        let (id, created) = create_group(&router, &case, create_body).await;
        assert_eq!(
            created["CallDistributionType"],
            created_type.map_or(Value::Null, |t| json!(t)),
            "case {case:?}: expected the create to report {created_type:?}, got {created}"
        );

        let mut update_body = json!({
            "Name": "group-distribution-probe-updated",
            "VoiceConnectorItems": items,
        });
        if let Some(distribution_type) = update_type {
            update_body["CallDistributionType"] = json!(distribution_type);
        }
        let reply = call(
            &router,
            "PUT",
            &format!("/voice-connector-groups/{id}"),
            Some(update_body),
        )
        .await;
        assert_eq!(
            reply.status, 202,
            "case {case:?}: expected HTTP 202, got {} with body {:?}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        let answered = reply.json(&case)["VoiceConnectorGroup"].clone();
        let want = expected_type.map_or(Value::Null, |t| json!(t));
        assert_eq!(
            answered["CallDistributionType"], want,
            "case {case:?}: expected the update to report {want}, got {answered}"
        );
        // The stored value, not just the answer: the following read reports the same.
        assert_eq!(
            fetch_group(&router, &case, &id).await,
            answered,
            "case {case:?}: the read-back does not match the update's answer"
        );
        // The members the update DOES carry are replaced either way.
        assert_eq!(
            answered["Name"],
            json!("group-distribution-probe-updated"),
            "case {case:?}: expected the submitted Name, got {answered}"
        );
    }
}
