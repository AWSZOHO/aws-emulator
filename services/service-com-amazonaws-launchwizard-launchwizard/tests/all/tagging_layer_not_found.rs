// SPDX-License-Identifier: CC0-1.0

//! Cover for the error IDENTITY a resource-tagging call gets when its `resourceArn`
//! names no resource, driven over HTTP through the same router the production emulator
//! serves with.
//!
//! The rule under test: a failure mode an operation's own model declares an error shape
//! for is answered THROUGH that shape, at that shape's modelled HTTP status — so a
//! tagging call whose `resourceArn` resolves no deployment is answered with the modelled
//! `ResourceNotFoundException` these operations declare, and not under a code of its own
//! that no client built from this model can deserialise. The message it carries is the
//! fixed one of the KIND of resource that is missing, which for a `resourceArn` naming a
//! deployment is the deployment message (the sibling
//! `tagging_not_found_is_the_deployments` suite is about that identity being the SAME one
//! this service's deployment reads answer with).
//!
//! Every assertion runs over a TABLE whose rows differ along what the rule generalises
//! over: the operation making the call (all three tagging APIs, each with its own HTTP
//! method and protocol binding), the FORM of the absent deployment id the ARN carries
//! (both hex cases, both extremes of the form, one that merely looks minted), and the
//! payload the call carries beside the ARN (no payload, one tag, many tags, a tag whose
//! own key or value the model would refuse). Nothing about the row may change the
//! identity of the answer, because the resource is decided first. The status each row
//! expects is read out of `smithy-model/` for the shape it expects, so no row can assert
//! a status the model does not declare.

use serde_json::{json, Value};
use service_com_amazonaws_launchwizard_launchwizard::state;

use crate::deployment_update::error_message;
use crate::harness::{Harness, Reply};
use crate::resource_tagging::{deployment_arn, deployment_to_tag, model, tags_path, untag_path};
use crate::tagging_error_shapes::declared_errors;

/// The three operations this service's model binds to `/tags/{resourceArn}`.
pub(crate) const TAGGING_OPERATIONS: [&str; 3] =
    ["ListTagsForResource", "TagResource", "UntagResource"];

/// The modelled error shape a lookup that resolves no resource is answered through, on
/// every operation of this service that resolves one — the tagging operations included
/// (`smithy_query(query="operation", operation="TagResource")` lists it with
/// `errorKind: client`, `httpError: 404`). The status comes from the model per operation
/// rather than being restated here (see [`declared_errors`]).
pub(crate) const NOT_FOUND: &str = "ResourceNotFoundException";

/// `resourceArn`s that PARSE as a Launch Wizard deployment ARN but name no deployment,
/// each labelled by the form of the id it carries. A `deploymentId` is minted as a
/// hyphenated UUID (five hex groups laid out 8-4-4-4-12), which is the form a deployment
/// ARN carries, so these rows span that form: both letter cases of its hex digits, the
/// all-zero and all-`f` extremes, and one that simply looks minted.
pub(crate) fn absent_deployment_ids() -> Vec<(&'static str, String)> {
    vec![
        (
            "a minted-looking id",
            "7c6b5a49-3821-4f0e-9d1c-2b3a4958677f".to_string(),
        ),
        (
            "every group at zero",
            "00000000-0000-0000-0000-000000000000".to_string(),
        ),
        (
            "every group at f",
            "ffffffff-ffff-ffff-ffff-ffffffffffff".to_string(),
        ),
        (
            "upper-case hex",
            "7C6B5A49-3821-4F0E-9D1C-2B3A4958677F".to_string(),
        ),
        (
            "mixed-case hex",
            "aB1c2D3e-4F5a-6b7C-8d9E-0f1A2b3C4d5E".to_string(),
        ),
    ]
}

/// The payloads a call carries beside the ARN, each labelled: one tag, a tag set well
/// inside the modelled `Tags` bound, and a key and a value the model itself would refuse
/// (from `smithy_query(query="shape", shape="Tags,TagKey,TagValue")`: `TagKey` is
/// `@length(min: 1, max: 128)` with `@pattern("^[a-zA-Z0-9 _.:/=+@-]+$")` and `TagValue`
/// is `@length(min: 0, max: 256)`). None of them may change the answer.
fn payloads() -> Vec<(&'static str, Vec<(String, String)>)> {
    vec![
        ("one tag", vec![("Owner".to_string(), "team".to_string())]),
        (
            "several tags",
            (0..8)
                .map(|index| (format!("Key{index}"), format!("value{index}")))
                .collect(),
        ),
        (
            "a key past its modelled length bound",
            vec![("k".repeat(129), "v".to_string())],
        ),
        (
            "a key outside its modelled pattern",
            vec![("no\u{a3}good".to_string(), "v".to_string())],
        ),
        (
            "a value past its modelled length bound",
            vec![("Owner".to_string(), "v".repeat(257))],
        ),
    ]
}

/// Call `operation` against `arn`, carrying `payload` the way that operation's modelled
/// HTTP binding carries it: `TagResource` as a tag map in its body, `UntagResource` as
/// `tagKeys` query parameters, `ListTagsForResource` with no payload at all.
pub(crate) async fn call(
    harness: &Harness,
    operation: &str,
    arn: &str,
    payload: &[(String, String)],
) -> Reply {
    match operation {
        "ListTagsForResource" => harness.send("GET", &tags_path(arn), None).await,
        "TagResource" => {
            let map: serde_json::Map<String, Value> = payload
                .iter()
                .map(|(key, value)| (key.clone(), json!(value)))
                .collect();
            harness
                .send("POST", &tags_path(arn), Some(&json!({"tags": map})))
                .await
        }
        "UntagResource" => {
            let keys: Vec<String> = payload.iter().map(|(key, _)| key.clone()).collect();
            harness.send("DELETE", &untag_path(arn, &keys), None).await
        }
        other => panic!("case {other:?}: not one of this service's tagging operations"),
    }
}

/// Require `reply` to be the modelled not-found of `operation`: the wire code of the
/// shape its model declares for a resource that resolves to nothing, the status the model
/// gives that shape, and the fixed message of the kind of resource the `resourceArn`
/// named — a deployment — with nothing the caller sent echoed back.
pub(crate) fn assert_modelled_not_found(
    case: &str,
    operation: &str,
    model: &Value,
    reply: &Reply,
    probe: &str,
) {
    let declared = declared_errors(model, operation);
    let expected_status = *declared.get(NOT_FOUND).unwrap_or_else(|| {
        panic!("case {case:?}: the model must declare {NOT_FOUND} on {operation}, got {declared:?}")
    });
    assert_eq!(
        reply.error_code.as_deref(),
        Some(NOT_FOUND),
        "case {case:?}: expected the modelled error {NOT_FOUND:?}, got {:?} with body {}",
        reply.error_code,
        reply.body
    );
    assert_eq!(
        reply.status, expected_status,
        "case {case:?}: expected the modelled HTTP {expected_status} of {NOT_FOUND}, got {} \
         with body {}",
        reply.status, reply.body
    );
    let actual = error_message(&reply.body);
    assert_eq!(
        actual,
        state::DEPLOYMENT_NOT_FOUND_MESSAGE,
        "case {case:?}: expected the fixed message {:?}, got {actual:?} (body {})",
        state::DEPLOYMENT_NOT_FOUND_MESSAGE,
        reply.body
    );
    assert!(
        !actual.contains(probe),
        "case {case:?}: the message must not render the requested identifier {probe:?}, \
         got {actual:?}"
    );
}

#[tokio::test]
async fn every_tagging_operation_answers_the_modelled_not_found() {
    let harness = Harness::new();
    let model = model();
    // A deployment exists throughout, so a 404 below is about the resource the ARN names
    // and not about an empty store.
    let live = deployment_to_tag(&harness, "tagging-not-found-neighbour").await;

    for (label, id) in absent_deployment_ids() {
        let arn = deployment_arn(&id);
        for operation in TAGGING_OPERATIONS {
            for (payload_label, payload) in payloads() {
                let case = format!("{operation} with {label} and {payload_label}");
                let reply = call(&harness, operation, &arn, &payload).await;
                assert_modelled_not_found(&case, operation, &model, &reply, &id);
            }
        }
    }

    // The deployment that does exist is still served by all three operations, so the
    // not-found answer is the answer to an absent resource and not to every call.
    let arn = deployment_arn(&live);
    for operation in TAGGING_OPERATIONS {
        let payload = vec![("Owner".to_string(), "team".to_string())];
        let reply = call(&harness, operation, &arn, &payload).await;
        assert_eq!(
            reply.status, 200,
            "case {operation:?}: the deployment that exists must still be served, got {} \
             with body {}",
            reply.status, reply.body
        );
    }
}

#[tokio::test]
async fn the_same_absent_resource_is_answered_the_same_way_every_time() {
    let harness = Harness::new();
    let model = model();
    deployment_to_tag(&harness, "tagging-not-found-repeat").await;
    let id = "13579bdf-2468-4ace-8bdf-13579bdf2468";
    let arn = deployment_arn(id);

    // A refusal is a pure read of the store: repeating it answers identically, so a
    // client retrying a tag write against a resource that is gone cannot be told two
    // different things about it.
    for operation in TAGGING_OPERATIONS {
        let payload = vec![("Owner".to_string(), "team".to_string())];
        let first = call(&harness, operation, &arn, &payload).await;
        let again = call(&harness, operation, &arn, &payload).await;
        let case = format!("{operation} repeated");
        assert_modelled_not_found(&case, operation, &model, &first, id);
        assert_modelled_not_found(&case, operation, &model, &again, id);
        assert_eq!(
            (again.status, again.error_code.as_deref(), &again.body),
            (first.status, first.error_code.as_deref(), &first.body),
            "case {case:?}: the second call must answer exactly as the first, got {} then {}",
            first.body,
            again.body
        );
    }
}
