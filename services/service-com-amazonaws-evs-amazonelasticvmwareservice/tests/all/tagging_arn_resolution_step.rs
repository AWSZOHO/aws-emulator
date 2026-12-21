// SPDX-License-Identifier: CC0-1.0

//! The ONE step the ARN-addressed operations of this service resolve a `resourceArn`
//! through.
//!
//! The rule under test: `ListTagsForResource`, `TagResource` and `UntagResource` — the
//! three operations the model binds `resourceArn` to
//! (`smithy_query(query="operation",operation="ListTagsForResource,TagResource,UntagResource")`)
//! — resolve that ARN by ONE rule and refuse an ARN that resolves to nothing with ONE
//! body. An ARN names a resource of this endpoint only while this service holds a
//! matching environment at the endpoint of the Region the request was signed for whose
//! state has not reached `DELETED`; any other ARN draws HTTP 400
//! `ResourceNotFoundException` with the fixed resource-agnostic message and the
//! request's `resourceArn` echoed, and nothing else.
//!
//! So the three operations cannot disagree: for every ARN below, the status, error code,
//! message and echoed members they answer are compared AGAINST EACH OTHER as well as
//! against the expected refusal, and an ARN that does resolve resolves to the same stored
//! record for all three (a tag one writes is the tag the next reports and the third
//! removes). That agreement is what the state module's shared
//! `tagged_environment(_mut)` step exists for.
//!
//! The rows differ along what the rule generalises over: the Region an ARN was minted in
//! and the endpoint it is sent to, the account it names, whether the record behind it is
//! still being built, is deployed or has reached `DELETED`, and the form of the
//! environment id it carries. The body itself is owned by `tests/all/tagging_not_found.rs`
//! and the addressing rule by `tests/all/tagging_resource_arn_resolution.rs`; this suite
//! pins that all three operations reach both through one step.
//!
//! The harness (`emulator`, `call_in_region`, `settle`) is the one
//! `environment_lifecycle` owns, so every call goes over the wire the way a client's does.

use serde_json::{json, Value};

use crate::environment_lifecycle::{
    call_in_region, emulator, error_type, settle, Emulator, ACCOUNT, REGION,
};

/// A second endpoint of this service, so a row can send an ARN to an endpoint other than
/// the one that minted it. A three-segment Region token, the form the modelled `Arn`
/// pattern `^arn:aws:evs:[a-z]{2}-[a-z]+-[0-9]:[0-9]{12}:environment/[a-zA-Z0-9_-]+$`
/// admits (`smithy_query(query="shape",shape="Arn")`).
const OTHER_REGION: &str = "eu-central-1";

/// An account other than the emulated one, for an ARN that names the right environment id
/// under the wrong account.
const OTHER_ACCOUNT: &str = "123456789012";

/// The fixed, resource-agnostic text the ARN-addressed surface answers a missing resource
/// with (`crate::scaffolded::TAGGING_RESOURCE_NOT_FOUND_MESSAGE`); the ARN travels in the
/// `resourceArn` member instead. Owned by `tests/all/tagging_not_found.rs`.
const NOT_FOUND_MESSAGE: &str = "Resource cannot be found.";

/// The tag one row writes and removes again, to show the three operations resolved the
/// SAME stored record.
const ROUND_TRIP_KEY: &str = "step";
/// See [`ROUND_TRIP_KEY`].
const ROUND_TRIP_VALUE: &str = "shared";

/// The three ARN-addressed operations, each with the rest of its request body.
fn tagging_operations() -> Vec<(&'static str, Value)> {
    vec![
        ("ListTagsForResource", json!({})),
        (
            "TagResource",
            json!({ "tags": { ROUND_TRIP_KEY: ROUND_TRIP_VALUE } }),
        ),
        ("UntagResource", json!({ "tagKeys": [ROUND_TRIP_KEY] })),
    ]
}

/// One request: the ARN it names, plus the rest of the operation's body.
fn tagging_request(resource_arn: &str, extra: &Value) -> Value {
    let mut request = json!({ "resourceArn": resource_arn });
    if let Some(members) = extra.as_object() {
        for (name, value) in members {
            request[name] = value.clone();
        }
    }
    request
}

/// An environment ARN, as the modelled `Arn` pattern spells it.
fn arn(region: &str, account: &str, environment_id: &str) -> String {
    format!("arn:aws:evs:{region}:{account}:environment/{environment_id}")
}

/// Create an environment at `region`'s endpoint carrying one tag naming its home Region,
/// and return its `(environmentId, environmentArn)`.
async fn create_in_region(router: &Emulator, region: &str, name: &str) -> (String, String) {
    let mut request = router.create_request(Some(name));
    request["tags"] = json!({ "home": region });
    let (status, body) = call_in_region(router, region, "CreateEnvironment", &request).await;
    assert_eq!(
        status, 200,
        "create {name:?} in {region}: expected 200, got {status} {body}"
    );
    let environment = &body["environment"];
    let id = environment["environmentId"]
        .as_str()
        .unwrap_or_else(|| panic!("create {name:?} in {region}: no environmentId in {body}"))
        .to_string();
    let environment_arn = environment["environmentArn"]
        .as_str()
        .unwrap_or_else(|| panic!("create {name:?} in {region}: no environmentArn in {body}"))
        .to_string();
    (id, environment_arn)
}

/// Delete `environment_id` at `region`'s endpoint.
async fn delete_in_region(router: &Emulator, region: &str, environment_id: &str) {
    let (status, body) = call_in_region(
        router,
        region,
        "DeleteEnvironment",
        &json!({ "environmentId": environment_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "delete {environment_id}: expected 200, got {status} {body}"
    );
}

/// Everything the shared resolution step decides about a response, and nothing an
/// individual operation's own output carries: the status, the error code and the members
/// an ARN-addressed refusal does (and does not) report. Two operations that resolve an
/// ARN through one step answer the same view for the same ARN.
fn refusal_view(status: u16, body: &Value) -> Value {
    json!({
        "status": status,
        "__type": error_type(body).rsplit(['#', '/']).next().unwrap_or(""),
        "message": body["message"].clone(),
        "resourceArn": body["resourceArn"].clone(),
        "resourceId": body["resourceId"].clone(),
        "resourceType": body["resourceType"].clone(),
    })
}

/// The tags `ListTagsForResource` reports for `resource_arn` at `region`'s endpoint.
async fn reported_tags(router: &Emulator, case: &str, region: &str, resource_arn: &str) -> Value {
    let (status, body) = call_in_region(
        router,
        region,
        "ListTagsForResource",
        &json!({ "resourceArn": resource_arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListTagsForResource expected 200, got {status} {body}"
    );
    body["tags"].clone()
}

#[tokio::test]
async fn every_arn_addressed_operation_resolves_one_resource_arn_the_same_way() {
    let router = emulator();

    // Several records, so a hit is a hit on the right one and a miss is a miss on the
    // lookup rather than on an empty store: one deployed at this endpoint, one that
    // reaches `DELETED`, and one deployed at ANOTHER endpoint.
    let (live_id, live_arn) = create_in_region(&router, REGION, "step-live").await;
    let (deleted_id, deleted_arn) = create_in_region(&router, REGION, "step-deleted").await;
    let (_foreign_id, foreign_arn) = create_in_region(&router, OTHER_REGION, "step-foreign").await;
    // Settling applies the transition the clock owes EVERY record, so the delete is
    // ordered around it: the record that must reach `DELETED` is deployed, deleted, and
    // settled again.
    settle(&router);
    delete_in_region(&router, REGION, &deleted_id).await;
    settle(&router);
    // And one created only now, which the clock still owes its create transition: a
    // record a request can act on whether or not that transition has come due, so the row
    // it drives asserts nothing about the state it is in.
    let (_new_id, new_arn) = create_in_region(&router, REGION, "step-new").await;

    // Each row: why the ARN does or does not name a resource of the endpoint it is sent
    // to, the endpoint, the ARN, and whether it resolves there.
    let rows: Vec<(&str, &str, String, bool)> = vec![
        (
            "a live environment's ARN at its own endpoint",
            REGION,
            live_arn.clone(),
            true,
        ),
        (
            "the ARN of an environment created straight before the call",
            REGION,
            new_arn.clone(),
            true,
        ),
        (
            "a live environment's ARN at another Region's endpoint",
            OTHER_REGION,
            live_arn.clone(),
            false,
        ),
        (
            "the ARN of an environment of another Region's endpoint",
            REGION,
            foreign_arn.clone(),
            false,
        ),
        (
            "the ARN of an environment that has reached DELETED",
            REGION,
            deleted_arn.clone(),
            false,
        ),
        (
            "an environment id this service never minted",
            REGION,
            arn(REGION, ACCOUNT, "env-0000000000"),
            false,
        ),
        (
            "a live environment's id under another account",
            REGION,
            arn(REGION, OTHER_ACCOUNT, &live_id),
            false,
        ),
        (
            "an id of the shortest form the pattern admits",
            REGION,
            arn(REGION, ACCOUNT, "e"),
            false,
        ),
    ];

    for (why, region, resource_arn, resolves) in &rows {
        let mut views: Vec<(&str, Value)> = Vec::new();
        for (operation, extra) in tagging_operations() {
            let case = format!("{operation} on {why}");
            let (status, body) =
                call_in_region(&router, region, operation, &tagging_request(resource_arn, &extra))
                    .await;
            if *resolves {
                assert_eq!(
                    status, 200,
                    "case {case:?}: an ARN that names a resource of this endpoint is served, \
                     got {status} {body}"
                );
            } else {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} {body}"
                );
            }
            views.push((operation, refusal_view(status, &body)));
        }

        // The three operations answer ONE view for this ARN — the agreement the shared
        // resolution step is there to guarantee.
        let (first_operation, first_view) = &views[0];
        for (operation, view) in &views[1..] {
            assert_eq!(
                view, first_view,
                "case {operation} vs {first_operation} on {why:?}: the ARN-addressed \
                 operations must answer one view, got {view} and {first_view}"
            );
        }

        if *resolves {
            // Resolved to the SAME stored record by all three: `TagResource` wrote the
            // round-trip tag, `ListTagsForResource` reported it (the call above ran
            // first, so it is read back here) and `UntagResource` removed it again,
            // leaving the tag the create gave the record.
            let tags = reported_tags(&router, why, region, resource_arn).await;
            assert_eq!(
                tags,
                json!({ "home": region }),
                "case {why:?}: the write and the removal must land on the record the ARN \
                 names, got {tags}"
            );
            let (status, body) = call_in_region(
                &router,
                region,
                "TagResource",
                &tagging_request(
                    resource_arn,
                    &json!({ "tags": { ROUND_TRIP_KEY: ROUND_TRIP_VALUE } }),
                ),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {why:?}: TagResource expected 200, got {status} {body}"
            );
            let tags = reported_tags(&router, why, region, resource_arn).await;
            assert_eq!(
                tags,
                json!({ "home": region, ROUND_TRIP_KEY: ROUND_TRIP_VALUE }),
                "case {why:?}: the tag written through the ARN must be reported through it, \
                 got {tags}"
            );
            let (status, body) = call_in_region(
                &router,
                region,
                "UntagResource",
                &tagging_request(resource_arn, &json!({ "tagKeys": [ROUND_TRIP_KEY] })),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {why:?}: UntagResource expected 200, got {status} {body}"
            );
        } else {
            // The one refusal body, member for member.
            let (_, view) = &views[0];
            assert_eq!(
                view,
                &json!({
                    "status": 400,
                    "__type": "ResourceNotFoundException",
                    "message": NOT_FOUND_MESSAGE,
                    "resourceArn": resource_arn,
                    "resourceId": Value::Null,
                    "resourceType": Value::Null,
                }),
                "case {why:?}: expected the ARN-addressed not-found refusal, got {view}"
            );
        }
    }

    // Nothing the refusals named was written: every environment still carries exactly the
    // tag its create gave it.
    for (why, resource_arn, region) in [
        ("the deployed environment", &live_arn, REGION),
        ("the newly created environment", &new_arn, REGION),
        ("the foreign environment", &foreign_arn, OTHER_REGION),
    ] {
        let tags = reported_tags(&router, why, region, resource_arn).await;
        assert_eq!(
            tags,
            json!({ "home": region }),
            "case {why:?} after the refusals: a refused ARN-addressed call writes nothing, \
             got {tags}"
        );
    }
}
