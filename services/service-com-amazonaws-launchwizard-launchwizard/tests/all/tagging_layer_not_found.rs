// SPDX-License-Identifier: CC0-1.0

//! Cover for the error IDENTITY a resource-tagging call gets when its `resourceArn`
//! names no resource, driven over HTTP through the same router the production emulator
//! serves with.
//!
//! The rule under test: the resource-tagging operations are served by the shared tagging
//! layer, so a well-formed resource ARN that resolves no resource is answered with THAT
//! layer's not-found — HTTP 404 under the wire code and the fixed message
//! `state::TAGGING_NOT_FOUND_CODE`/`_MESSAGE` name — rather than with the resource-lookup
//! error this service's own readers answer. A client dispatches on the wire code, so the
//! code and the message are each part of the answer.
//!
//! Every assertion runs over a TABLE whose rows differ along what the rule generalises
//! over: the operation making the call (all three tagging APIs, each with its own HTTP
//! method and protocol binding), the FORM of the absent deployment id the ARN carries
//! (both hex cases, both extremes of the form, one that merely looks minted), and the
//! payload the call carries beside the ARN (no payload, one tag, many tags, a tag whose
//! own key or value the model would refuse). Nothing about the row may change the
//! identity of the answer, because the resource is decided first.

use serde_json::{json, Value};
use service_com_amazonaws_launchwizard_launchwizard::state;

use crate::harness::Harness;
use crate::resource_tagging::{deployment_arn, deployment_to_tag, tags_path, untag_path};

/// The three operations this service's model binds to `/tags/{resourceArn}`.
const TAGGING_OPERATIONS: [&str; 3] = ["ListTagsForResource", "TagResource", "UntagResource"];

/// `resourceArn`s that PARSE as a Launch Wizard deployment ARN but name no deployment,
/// each labelled by the form of the id it carries. A `deploymentId` is minted as a
/// hyphenated UUID (five hex groups laid out 8-4-4-4-12), which is the form a deployment
/// ARN carries, so these rows span that form: both letter cases of its hex digits, the
/// all-zero and all-`f` extremes, and one that simply looks minted.
fn absent_deployment_ids() -> Vec<(&'static str, String)> {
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

/// The payloads a call carries beside the ARN, each labelled: none at all, one tag, a
/// tag set well inside the modelled `Tags` bound, and a key and a value the model itself
/// would refuse (from `smithy_query(query="shape", shape="Tags,TagKey,TagValue")`:
/// `TagKey` is `@length(min: 1, max: 128)` with `@pattern("^[a-zA-Z0-9 _.:/=+@-]+$")` and
/// `TagValue` is `@length(min: 0, max: 256)`). None of them may change the answer.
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

/// The `message` an error body carries (restJson1 serialises the modelled `message`
/// member; the capitalised spelling is accepted so the assertion is about the text).
fn error_message(body: &Value) -> String {
    body["message"]
        .as_str()
        .or_else(|| body["Message"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// Call `operation` against `arn`, carrying `payload` the way that operation's modelled
/// HTTP binding carries it: `TagResource` as a tag map in its body, `UntagResource` as
/// `tagKeys` query parameters, `ListTagsForResource` with no payload at all.
async fn call(
    harness: &Harness,
    operation: &str,
    arn: &str,
    payload: &[(String, String)],
) -> crate::harness::Reply {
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

/// Require `reply` to be the tagging layer's not-found: its status, its wire code and its
/// fixed message, with nothing the caller sent echoed back.
fn assert_tagging_not_found(case: &str, reply: &crate::harness::Reply, probe: &str) {
    assert_eq!(
        reply.status,
        state::TAGGING_NOT_FOUND_STATUS,
        "case {case:?}: expected HTTP {}, got {} with body {}",
        state::TAGGING_NOT_FOUND_STATUS,
        reply.status,
        reply.body
    );
    assert_eq!(
        reply.error_code.as_deref(),
        Some(state::TAGGING_NOT_FOUND_CODE),
        "case {case:?}: expected the wire code {:?}, got {:?} with body {}",
        state::TAGGING_NOT_FOUND_CODE,
        reply.error_code,
        reply.body
    );
    let actual = error_message(&reply.body);
    assert_eq!(
        actual,
        state::TAGGING_NOT_FOUND_MESSAGE,
        "case {case:?}: expected the fixed message {:?}, got {actual:?} (body {})",
        state::TAGGING_NOT_FOUND_MESSAGE,
        reply.body
    );
    assert!(
        !actual.contains(probe),
        "case {case:?}: the message must not render the requested identifier {probe:?}, \
         got {actual:?}"
    );
}

#[tokio::test]
async fn every_tagging_operation_answers_the_tagging_layers_not_found() {
    let harness = Harness::new();
    // A deployment exists throughout, so a 404 below is about the resource the ARN names
    // and not about an empty store.
    let live = deployment_to_tag(&harness, "tagging-not-found-neighbour").await;

    for (label, id) in absent_deployment_ids() {
        let arn = deployment_arn(&id);
        for operation in TAGGING_OPERATIONS {
            for (payload_label, payload) in payloads() {
                let case = format!("{operation} with {label} and {payload_label}");
                let reply = call(&harness, operation, &arn, &payload).await;
                assert_tagging_not_found(&case, &reply, &id);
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
async fn the_tagging_not_found_is_not_the_identity_of_a_resource_read() {
    let harness = Harness::new();
    let live = deployment_to_tag(&harness, "tagging-not-found-identity").await;

    for (label, id) in absent_deployment_ids() {
        // What this service's own resource READ answers for the very same absent id, read
        // from the service rather than restated.
        let read = harness
            .call("/getDeployment", &json!({"deploymentId": id}))
            .await;
        let read_message = error_message(&read.body);
        assert_eq!(
            read.status,
            state::TAGGING_NOT_FOUND_STATUS,
            "case {label:?}: a deployment read of an absent id must answer the same status, \
             got {} with body {}",
            read.status,
            read.body
        );
        assert_ne!(
            read.error_code.as_deref(),
            Some(state::TAGGING_NOT_FOUND_CODE),
            "case {label:?}: the resource read must keep its own wire code, got {:?}",
            read.error_code
        );
        assert_ne!(
            read_message.as_str(),
            state::TAGGING_NOT_FOUND_MESSAGE,
            "case {label:?}: the resource read must keep its own message, got {read_message:?}"
        );

        let arn = deployment_arn(&id);
        for operation in TAGGING_OPERATIONS {
            let payload = vec![("Owner".to_string(), "team".to_string())];
            let reply = call(&harness, operation, &arn, &payload).await;
            let case = format!("{operation} with {label}");
            assert_tagging_not_found(&case, &reply, &id);
            assert_ne!(
                (
                    reply.error_code.as_deref(),
                    error_message(&reply.body).as_str()
                ),
                (read.error_code.as_deref(), read_message.as_str()),
                "case {case:?}: a tagging call must not answer the resource read's error \
                 identity, got body {} against {}",
                reply.body,
                read.body
            );
        }
    }

    // None of those refusals wrote anything: the store still holds the one deployment,
    // with the tag set it was created with.
    let listed = harness
        .ok("after the refusals", "/listDeployments", json!({}))
        .await;
    let deployments = listed["deployments"]
        .as_array()
        .unwrap_or_else(|| panic!("ListDeployments must report a deployments list: {listed}"));
    assert_eq!(
        deployments.len(),
        1,
        "a refused tagging call must create nothing, got {listed}"
    );
    assert_eq!(
        deployments[0]["id"],
        json!(live),
        "the one stored deployment must still be the one created, got {listed}"
    );
}

#[tokio::test]
async fn the_same_absent_resource_is_answered_the_same_way_every_time() {
    let harness = Harness::new();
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
        assert_tagging_not_found(&case, &first, id);
        assert_tagging_not_found(&case, &again, id);
        assert_eq!(
            (again.status, again.error_code.as_deref(), &again.body),
            (first.status, first.error_code.as_deref(), &first.body),
            "case {case:?}: the second call must answer exactly as the first, got {} then {}",
            first.body,
            again.body
        );
    }
}
