// SPDX-License-Identifier: CC0-1.0

//! Cover for the error SHAPE every tagging refusal is answered through, driven over
//! HTTP through the same router the production emulator serves with.
//!
//! The rule under test: a failure mode an operation's own model declares an error shape
//! for is answered THROUGH that shape, at that shape's modelled HTTP status — a tag map
//! or tag-key list these operations cannot use through the modelled
//! `ValidationException` — EXCEPT the two failure modes the shared tagging layer in front
//! of the service answers in its own vocabulary: a `resourceArn` that layer cannot parse
//! is its `BadRequestException` at HTTP 400, and one that parses but resolves no resource
//! is its `NotFoundException` at HTTP 404 — neither declared by this service's model, and
//! the second distinct from the `ResourceNotFoundException` this service's own resource
//! reads give for the same missing deployment.
//!
//! Every assertion is made over a TABLE rather than one recorded call: the rows differ
//! along the operation making the call (all three tagging APIs, each with its own HTTP
//! method and protocol binding), the FORM of the `resourceArn` (which field of it is
//! wrong, and which well-formed-but-absent deployment id it carries) and the payload
//! the request carries beside it. The expected status is read out of `smithy-model/`
//! for the shape the row expects, so a row cannot assert a status the model does not
//! declare.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::deployment_lifecycle::ACCOUNT;
use crate::harness::{Harness, Reply, REGION};
use crate::resource_tagging::{deployment_arn, deployment_to_tag, model, tags_path, untag_path};

/// The three operations this service's model binds to `/tags/{resourceArn}`.
const TAGGING_OPERATIONS: [&str; 3] = ["ListTagsForResource", "TagResource", "UntagResource"];

/// The error shape a lookup that resolves no resource is answered through by this
/// service's resource READS.
const NOT_FOUND: &str = "ResourceNotFoundException";
/// The wire code the shared TAGGING layer answers the same condition with, which this
/// service's model declares no shape for.
const TAGGING_NOT_FOUND: &str = "NotFoundException";
/// The status it carries, and what it says — about "the resource", because the tagging
/// layer words its refusals without knowing the kind.
const TAGGING_NOT_FOUND_STATUS: u16 = 404;
const TAGGING_NOT_FOUND_MESSAGE: &str = "Resource was not found";
/// The error shape a tag map or tag-key list the service cannot use is answered through.
const VALIDATION: &str = "ValidationException";

/// The wire code the shared TAGGING layer answers a `resourceArn` it cannot parse with,
/// which this service's model declares no shape for either, and the status it carries.
const TAGGING_BAD_REQUEST: &str = "BadRequestException";
const TAGGING_BAD_REQUEST_STATUS: u16 = 400;

/// The fixed message a DEPLOYMENT lookup failure carries, mirrored by
/// `state::DEPLOYMENT_NOT_FOUND_MESSAGE` and asserted of the deployment reads by
/// `tests/all/not_found_contract.rs`.
const DEPLOYMENT_NOT_FOUND: &str = "The specified deployment does not exist.";

/// The fixed message a `resourceArn` this service cannot parse is refused with,
/// mirrored by `state::INVALID_RESOURCE_ARN_MESSAGE`.
const INVALID_RESOURCE_ARN: &str = "Invalid input resource arn";

/// The short names of the error shapes the model declares for `operation`, each with
/// the HTTP status its `@httpError` trait gives it.
///
/// Read straight off `smithy-model/`, so the expectations below are the model's own
/// rather than a second copy of it.
pub(crate) fn declared_errors(model: &Value, operation: &str) -> BTreeMap<String, u16> {
    let shape = &model["shapes"][format!("com.amazonaws.launchwizard#{operation}")];
    shape["errors"]
        .as_array()
        .unwrap_or_else(|| panic!("case {operation:?}: the model must declare an error list"))
        .iter()
        .map(|entry| {
            let target = entry["target"]
                .as_str()
                .unwrap_or_else(|| panic!("case {operation:?}: an error entry names a shape"));
            let short = target.split('#').next_back().unwrap_or(target).to_string();
            let status = model["shapes"][target]["traits"]["smithy.api#httpError"]
                .as_u64()
                .unwrap_or_else(|| {
                    panic!("case {operation:?}: {short} must declare an @httpError status")
                }) as u16;
            (short, status)
        })
        .collect()
}

/// Call `operation` against `arn` the way its modelled HTTP binding is reached.
async fn call(harness: &Harness, operation: &str, arn: &str) -> Reply {
    match operation {
        "ListTagsForResource" => harness.send("GET", &tags_path(arn), None).await,
        "TagResource" => {
            harness
                .send(
                    "POST",
                    &tags_path(arn),
                    Some(&json!({"tags": {"Owner": "emulator-tests"}})),
                )
                .await
        }
        "UntagResource" => {
            harness
                .send("DELETE", &untag_path(arn, &["Owner".to_string()]), None)
                .await
        }
        other => panic!("case {other:?}: not one of this service's tagging operations"),
    }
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

/// Require `reply` to be the modelled `shape` at the status the model gives that shape
/// for `operation`, carrying `message` and rendering none of `probe`.
fn assert_modelled(
    case: &str,
    operation: &str,
    declared: &BTreeMap<String, u16>,
    reply: &Reply,
    shape: &str,
    message: &str,
    probe: &str,
) {
    let expected_status = *declared.get(shape).unwrap_or_else(|| {
        panic!("case {case:?}: the model must declare {shape} on {operation}, got {declared:?}")
    });
    assert_eq!(
        reply.error_code.as_deref(),
        Some(shape),
        "case {case:?}: expected the modelled error {shape:?}, got {:?} with body {}",
        reply.error_code,
        reply.body
    );
    assert!(
        reply
            .error_code
            .as_deref()
            .is_some_and(|code| declared.contains_key(code)),
        "case {case:?}: {operation} answered {:?}, which its model does not declare \
         (declared: {declared:?})",
        reply.error_code
    );
    assert_eq!(
        reply.status, expected_status,
        "case {case:?}: expected the modelled HTTP {expected_status} of {shape}, got {} with \
         body {}",
        reply.status, reply.body
    );
    let actual = error_message(&reply.body);
    assert_eq!(
        actual, message,
        "case {case:?}: expected the fixed message {message:?}, got {actual:?} (body {})",
        reply.body
    );
    assert!(
        !actual.contains(probe),
        "case {case:?}: the message must not render the requested identifier {probe:?}, \
         got {actual:?}"
    );
}

/// `resourceArn`s that cannot name a Launch Wizard deployment at all, with what is
/// wrong with each. `live` is a deployment id that EXISTS, so most rows differ from a
/// usable ARN in nothing but the field named.
fn unparseable_arns(live: &str) -> Vec<(String, String)> {
    vec![
        ("not an ARN at all".to_string(), "a-deployment".to_string()),
        (
            "too few ARN fields".to_string(),
            format!("arn:aws:launchwizard:{REGION}:deployment/{live}"),
        ),
        (
            "another service's ARN".to_string(),
            format!("arn:aws:ec2:{REGION}:{ACCOUNT}:deployment/{live}"),
        ),
        (
            "another resource type".to_string(),
            format!("arn:aws:launchwizard:{REGION}:{ACCOUNT}:workload/{live}"),
        ),
        (
            "an empty region".to_string(),
            format!("arn:aws:launchwizard::{ACCOUNT}:deployment/{live}"),
        ),
        (
            "an empty account".to_string(),
            format!("arn:aws:launchwizard:{REGION}::deployment/{live}"),
        ),
        (
            "a resource id that is no deployment id".to_string(),
            deployment_arn("not a deployment id"),
        ),
        ("an empty deployment id".to_string(), deployment_arn("")),
    ]
}

/// Deployment ids no deployment has, in the form this service mints and the form a
/// deployment ARN therefore carries (the canonical hyphenated UUID, five hex groups laid
/// out 8-4-4-4-12), so an ARN built over one PARSES and the resource it names is merely
/// absent. The rows span the hex digit range, both letter cases the form admits, and
/// the all-zero and all-`f` extremes. An id outside that form makes the ARN itself
/// unparseable, which is the row set [`unparseable_arns`] covers.
fn absent_deployment_ids() -> Vec<(&'static str, String)> {
    vec![
        (
            "a minted-looking id",
            "8f1a2b3c-4d5e-6f70-8192-a3b4c5d6e7f8".to_string(),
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
            "8F1A2B3C-4D5E-6F70-8192-A3B4C5D6E7F8".to_string(),
        ),
        (
            "mixed-case hex",
            "aB1c2D3e-4F5a-6b7C-8d9E-0f1A2b3C4d5E".to_string(),
        ),
    ]
}

#[tokio::test]
async fn the_model_declares_the_client_errors_these_operations_list() {
    // The rule's source: the refusals below expect the modelled `ValidationException` and
    // the modelled `ResourceNotFoundException` because the model declares both on the
    // operation — so a model refresh that changed either fails here rather than leaving a
    // suite asserting the wrong identity.
    let model = model();
    for operation in TAGGING_OPERATIONS {
        let declared = declared_errors(&model, operation);
        assert_eq!(
            declared.get(NOT_FOUND).copied(),
            Some(404),
            "case {operation:?}: the model must declare {NOT_FOUND} at HTTP 404, got {declared:?}"
        );
        assert_eq!(
            declared.get(VALIDATION).copied(),
            Some(400),
            "case {operation:?}: the model must declare {VALIDATION} at HTTP 400, got {declared:?}"
        );
    }
}

#[tokio::test]
async fn an_arn_that_cannot_be_parsed_is_the_tagging_layers_own_bad_request() {
    let harness = Harness::new();
    // A real deployment exists throughout, so a refusal is about the ARN sent and not
    // about an empty store.
    let live = deployment_to_tag(&harness, "arn-shape-subject").await;
    let model = model();

    for operation in TAGGING_OPERATIONS {
        let declared = declared_errors(&model, operation);
        for (reason, arn) in unparseable_arns(&live) {
            let case = format!("{operation} with {reason}");
            let reply = call(&harness, operation, &arn).await;
            let actual = error_message(&reply.body);
            assert_eq!(
                (
                    reply.status,
                    reply.error_code.as_deref(),
                    actual.as_str()
                ),
                (
                    TAGGING_BAD_REQUEST_STATUS,
                    Some(TAGGING_BAD_REQUEST),
                    INVALID_RESOURCE_ARN
                ),
                "case {case:?}: expected HTTP {TAGGING_BAD_REQUEST_STATUS} \
                 {TAGGING_BAD_REQUEST} {INVALID_RESOURCE_ARN:?}, got {} {:?} with body {}",
                reply.status,
                reply.error_code,
                reply.body
            );
            // The code is the tagging layer's own, so the model declares no shape for it:
            // that is the contrast against the tag-map refusals below, which ARE modelled.
            assert!(
                !declared.contains_key(TAGGING_BAD_REQUEST),
                "case {case:?}: {TAGGING_BAD_REQUEST} is the tagging layer's own code, which \
                 {operation}'s model must not declare (declared: {declared:?})"
            );
            assert!(
                !actual.contains(&arn),
                "case {case:?}: the message must not render the requested identifier \
                 {arn:?}, got {actual:?}"
            );
        }
    }
}

#[tokio::test]
async fn an_absent_resource_is_the_tagging_layers_own_not_found() {
    let harness = Harness::new();
    // A different deployment exists: "not found" is about the resource the ARN names.
    let live = deployment_to_tag(&harness, "not-found-shape-neighbour").await;
    let model = model();

    let read_declared = declared_errors(&model, "GetDeployment");
    for (label, id) in absent_deployment_ids() {
        let arn = deployment_arn(&id);
        // What the deployment READS answer for the very same absent id: the modelled
        // `ResourceNotFoundException` of this service, read from the service rather than
        // restated — and the answer the tagging APIs must give for it too, because the
        // resource their ARN names is that same deployment.
        let read = harness
            .call("/getDeployment", &json!({"deploymentId": id}))
            .await;
        let read_case = format!("GetDeployment with {label}");
        assert_modelled(
            &read_case,
            "GetDeployment",
            &read_declared,
            &read,
            NOT_FOUND,
            DEPLOYMENT_NOT_FOUND,
            &id,
        );

        for operation in TAGGING_OPERATIONS {
            let case = format!("{operation} with {label}");
            let reply = call(&harness, operation, &arn).await;
            assert_eq!(
                (
                    reply.status,
                    reply.error_code.as_deref(),
                    error_message(&reply.body).as_str()
                ),
                (
                    TAGGING_NOT_FOUND_STATUS,
                    Some(TAGGING_NOT_FOUND),
                    TAGGING_NOT_FOUND_MESSAGE
                ),
                "case {case:?}: expected HTTP {TAGGING_NOT_FOUND_STATUS} {TAGGING_NOT_FOUND} \
                 {TAGGING_NOT_FOUND_MESSAGE:?}, got body {}",
                reply.body
            );
            assert!(
                !error_message(&reply.body).contains(&id),
                "case {case:?}: the message must not render the requested identifier {id:?}, \
                 got body {}",
                reply.body
            );
            // The two surfaces word this one condition DIFFERENTLY, because the tagging
            // call is answered by the layer in front of the service and the read by the
            // service itself.
            assert_ne!(
                reply.error_code.as_deref(),
                read.error_code.as_deref(),
                "case {case:?}: the tagging layer answers its own code, got body {} against \
                 {}",
                reply.body,
                read.body
            );
        }
    }

    // The deployment that does exist is still served by all three operations, so the
    // not-found answer is the answer to an absent resource and not to every call.
    let arn = deployment_arn(&live);
    for operation in TAGGING_OPERATIONS {
        let reply = call(&harness, operation, &arn).await;
        assert_eq!(
            reply.status, 200,
            "case {operation:?}: the deployment that exists must still be served, got {} \
             with body {}",
            reply.status, reply.body
        );
    }
}

#[tokio::test]
async fn the_arn_is_read_before_the_payload_it_arrives_with() {
    let harness = Harness::new();
    let live = deployment_to_tag(&harness, "arn-before-payload").await;
    let model = model();
    let declared = declared_errors(&model, "TagResource");
    // The two refusals carry DIFFERENT codes: a tag map the model refuses is the modelled
    // `ValidationException`, while an unparseable ARN is the tagging layer's own
    // `BadRequestException`, whatever the tag map alongside it looks like, because the
    // ARN is read first.
    // The bounds come from `smithy_query(query="shape", shape="Tags,TagKey")`: `Tags` is
    // `@length(min: 1, max: 200)` and `TagKey` is `@length(min: 1, max: 128)` with
    // `@pattern("^[a-zA-Z0-9 _.:/=+@-]+$")`.
    let long_key = "k".repeat(129);
    let unusable_maps: Vec<(&str, Value)> = vec![
        ("an empty tag map", json!({})),
        (
            "a key past its length bound",
            json!({ long_key.clone(): "v" }),
        ),
        ("a key outside its pattern", json!({"no\u{a3}good": "v"})),
    ];
    for (reason, tags) in unusable_maps {
        // Against the deployment that EXISTS the map's own rules are what refuse it.
        let case = format!("TagResource on a live deployment with {reason}");
        let reply = harness
            .send(
                "POST",
                &tags_path(&deployment_arn(&live)),
                Some(&json!({"tags": tags})),
            )
            .await;
        assert_eq!(
            reply.error_code.as_deref(),
            Some(VALIDATION),
            "case {case:?}: expected {VALIDATION:?}, got {:?} with body {}",
            reply.error_code,
            reply.body
        );
        let message = error_message(&reply.body);
        assert_ne!(
            message, INVALID_RESOURCE_ARN,
            "case {case:?}: a usable ARN must not be refused as an ARN, got {message:?}"
        );

        // With an unparseable ARN the SAME payload is refused for the ARN instead, and
        // under the tagging layer's own code rather than the modelled one.
        let case = format!("TagResource on an unparseable ARN with {reason}");
        let reply = harness
            .send(
                "POST",
                &tags_path("arn:aws:launchwizard:eu-west-1:000000000000:workload/SAP"),
                Some(&json!({"tags": tags})),
            )
            .await;
        let message = error_message(&reply.body);
        assert_eq!(
            (
                reply.status,
                reply.error_code.as_deref(),
                message.as_str()
            ),
            (
                TAGGING_BAD_REQUEST_STATUS,
                Some(TAGGING_BAD_REQUEST),
                INVALID_RESOURCE_ARN
            ),
            "case {case:?}: expected HTTP {TAGGING_BAD_REQUEST_STATUS} {TAGGING_BAD_REQUEST} \
             {INVALID_RESOURCE_ARN:?}, got {} {:?} with body {}",
            reply.status,
            reply.error_code,
            reply.body
        );
        assert!(
            !message.contains("workload/SAP"),
            "case {case:?}: the message must not render the requested identifier, got \
             {message:?}"
        );
        assert!(
            !declared.contains_key(TAGGING_BAD_REQUEST),
            "case {case:?}: {TAGGING_BAD_REQUEST} is the tagging layer's own code, which \
             TagResource's model must not declare (declared: {declared:?})"
        );
    }
}
