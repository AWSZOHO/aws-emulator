// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the SCOPE of `UpdateApi`'s quick-create members: which apis
//! they configure something on, which values they apply, and how a value they cannot apply
//! is answered.
//!
//! The rule these cases assert, one level above the recorded calls that filed the issue
//! (`UpdateApi(Target="")`, `UpdateApi(Target=<a host with no scheme>)` and
//! `UpdateApi(Target=<url>)` against a WebSocket api):
//!
//! > `UpdateApi`'s quick-create members patch the resources quick create MINTED — "The
//! > value provided updates the integration URI and integration type" (`UpdateApi$Target`),
//! > "this value replaces the credentials associated with the quick create integration"
//! > (`UpdateApi$CredentialsArn`), "this value replaces the route key of the quick create
//! > route" (`UpdateApi$RouteKey`) — and each is documented "Supported only for HTTP APIs",
//! > so an api of another protocol type holds none of those resources and the members are
//! > IGNORED on it rather than refused: the patch answers with the api's own representation
//! > and configures nothing. On a quick-created HTTP api, a `Target` naming one of the two
//! > backends quick create proxies to moves the managed integration to it; a `Target`
//! > carried EMPTY asks for the removal the service does not serve ("You can update a
//! > quick-created target, but you can't remove it from an API", `UpdateApi$Target`) and is
//! > refused 400 `BadRequestException` with the sentence that states exactly that; and a
//! > `Target` of any OTHER form names no backend to move to, so the patch is accepted and
//! > the managed integration keeps the type and URI it already carries — unlike the create,
//! > which has to BUILD an integration from the value and refuses one it cannot.
//!
//! The rows span what the rule generalises over: the form of the `Target` (both URL
//! schemes, a bare and a qualified Lambda function ARN, a host with no scheme, a scheme
//! naming no host, a scheme no integration speaks, another service's ARN, another Lambda
//! resource's ARN, and the empty string), the direction the integration type moves in, which
//! quick-create members one patch carries, and the api's protocol type.
//!
//! What this suite adds over its neighbours: `quick_create_is_http_only` holds which
//! `CreateApi` requests quick create's members are accepted in, and `api_update` holds that
//! a `Target` naming a proxy moves the managed integration; neither says what `UpdateApi`
//! does with a value it cannot apply, or on an api quick create never runs for.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_apigatewayv2_apigatewayv2::state::{
    HTTP_PROTOCOL_TYPE, WEBSOCKET_PROTOCOL_TYPE,
};

use crate::api_lifecycle::{as_str, call, emulator, error_code};

/// The sentence API Gateway refuses a patch that asks for a quick-created target to be
/// REMOVED with — fixed text, naming what cannot be done rather than what a target must look
/// like.
const TARGET_CANNOT_BE_REMOVED: &str =
    "This API was created via quick create. The target cannot be removed.";

/// The `Target` every quick-created api in this suite is created with: a fully qualified URL,
/// so the api starts with an `HTTP_PROXY` integration whose URI is this.
const CREATED_TARGET: &str = "https://items.example.com/items";

/// What a patch carrying this row's `Target` does to the managed integration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The target names a backend quick create proxies to: the integration moves to it,
    /// with the integration type this form implies.
    Applied(&'static str),
    /// The target names no such backend, so there is nothing to move the integration to:
    /// the patch is accepted and the integration is left exactly as it was.
    Ignored,
    /// The target asks for the stored one to be REMOVED: refused, with nothing written.
    Refused,
}

/// One row: the `Target` a patch carries and what the managed integration does about it.
struct TargetRow {
    case: &'static str,
    target: &'static str,
    outcome: Outcome,
}

/// The `Target` forms, each with what `UpdateApi` does with it. The two proxy forms are the
/// ones `UpdateApi$Target` documents ("For HTTP integrations, specify a fully qualified URL.
/// For Lambda integrations, specify a function ARN. The type of the integration will be
/// HTTP_PROXY or AWS_PROXY, respectively"); every other form names neither.
fn target_rows() -> Vec<TargetRow> {
    vec![
        TargetRow {
            case: "a fully qualified https URL",
            target: "https://moved.example.com/items",
            outcome: Outcome::Applied("HTTP_PROXY"),
        },
        TargetRow {
            case: "a plain http URL",
            target: "http://legacy.example.com/items",
            outcome: Outcome::Applied("HTTP_PROXY"),
        },
        TargetRow {
            case: "a Lambda function ARN",
            target: "arn:aws:lambda:eu-west-1:000000000000:function:handler",
            outcome: Outcome::Applied("AWS_PROXY"),
        },
        TargetRow {
            case: "a Lambda function ARN with a version qualifier",
            target: "arn:aws:lambda:eu-west-1:000000000000:function:handler:3",
            outcome: Outcome::Applied("AWS_PROXY"),
        },
        // The recorded case: the same host the api was created with, without the scheme.
        TargetRow {
            case: "the stored target without its URL scheme",
            target: "items.example.com/items",
            outcome: Outcome::Ignored,
        },
        TargetRow {
            case: "a scheme no integration speaks",
            target: "ftp://items.example.com/drop",
            outcome: Outcome::Ignored,
        },
        TargetRow {
            case: "a scheme naming no host",
            target: "https://",
            outcome: Outcome::Ignored,
        },
        TargetRow {
            case: "another service's ARN",
            target: "arn:aws:sqs:eu-west-1:000000000000:orders",
            outcome: Outcome::Ignored,
        },
        TargetRow {
            case: "a Lambda LAYER ARN, which is no function",
            target: "arn:aws:lambda:eu-west-1:000000000000:layer:shared:1",
            outcome: Outcome::Ignored,
        },
        TargetRow {
            case: "a Lambda ARN naming no function at all",
            target: "arn:aws:lambda:eu-west-1:000000000000:function:",
            outcome: Outcome::Ignored,
        },
        TargetRow {
            case: "the empty string, which asks for the target to be removed",
            target: "",
            outcome: Outcome::Refused,
        },
    ]
}

/// Create an api and answer its `ApiId`.
async fn create_api(emulator: &MultiServiceRouter, case: &str, request: Value) -> String {
    let (status, created) = call(emulator, "POST", "/v2/apis", Some(request)).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateApi, got {status} {created}"
    );
    as_str(&created, "apiId")
}

/// Patch one api and answer `(status, body)`.
async fn update_api(
    emulator: &MultiServiceRouter,
    api_id: &str,
    patch: Value,
) -> (u16, Value) {
    call(
        emulator,
        "PATCH",
        &format!("/v2/apis/{api_id}"),
        Some(patch),
    )
    .await
}

/// Everything `GET <uri>` lists, which is what a later reader of the api sees.
async fn items(emulator: &MultiServiceRouter, case: &str, uri: &str) -> Vec<Value> {
    let (status, body) = call(emulator, "GET", uri, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GET {uri}, got {status} {body}"
    );
    body["items"].as_array().cloned().unwrap_or_default()
}

#[tokio::test]
async fn a_quick_create_target_a_patch_cannot_apply_leaves_the_managed_integration_as_it_is() {
    for (index, row) in target_rows().into_iter().enumerate() {
        let case = row.case;
        // One emulator and one api per row, so what the api holds is this row's doing.
        let emulator = emulator();
        let api_id = create_api(
            &emulator,
            case,
            json!({
                "name": format!("quick-patch-{index}"),
                "protocolType": HTTP_PROTOCOL_TYPE,
                "target": CREATED_TARGET
            }),
        )
        .await;
        let integrations = format!("/v2/apis/{api_id}/integrations");
        let before = items(&emulator, case, &integrations).await;
        assert_eq!(
            before.len(),
            1,
            "case {case:?}: quick create mints exactly one integration, got {before:?}"
        );
        assert_eq!(
            as_str(&before[0], "integrationUri"),
            CREATED_TARGET,
            "case {case:?}: the created integration must carry the created Target, got \
             {before:?}"
        );

        let (status, answered) = update_api(&emulator, &api_id, json!({ "target": row.target }))
            .await;
        if row.outcome == Outcome::Refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400 from UpdateApi for {:?}, got {status} {answered}",
                row.target
            );
            assert_eq!(
                error_code(&answered),
                "BadRequestException",
                "case {case:?}: expected BadRequestException, got {answered}"
            );
            assert_eq!(
                as_str(&answered, "message"),
                TARGET_CANNOT_BE_REMOVED,
                "case {case:?}: expected the refusal to state that the target cannot be \
                 removed, got {answered}"
            );
        } else {
            assert_eq!(
                status, 201,
                "case {case:?}: expected UpdateApi to accept {:?}, got {status} {answered}",
                row.target
            );
            assert_eq!(
                as_str(&answered, "apiId"),
                api_id,
                "case {case:?}: the patch must answer for the api it was aimed at, got \
                 {answered}"
            );
        }

        // What a later reader of the api sees: the integration the patch could apply moved,
        // and the one it could not is byte for byte the record it was.
        let after = items(&emulator, case, &integrations).await;
        match row.outcome {
            Outcome::Applied(integration_type) => {
                assert_eq!(
                    after.len(),
                    1,
                    "case {case:?}: the patch must move the managed integration, not mint a \
                     second one, got {after:?}"
                );
                assert_eq!(
                    as_str(&after[0], "integrationUri"),
                    row.target,
                    "case {case:?}: expected the integration to carry the patched Target, \
                     got {after:?}"
                );
                assert_eq!(
                    as_str(&after[0], "integrationType"),
                    integration_type,
                    "case {case:?}: expected the integration type the Target's form implies, \
                     got {after:?}"
                );
            }
            Outcome::Ignored | Outcome::Refused => assert_eq!(
                after, before,
                "case {case:?}: a Target the patch cannot apply must leave the managed \
                 integration as it was; expected {before:?}, got {after:?}"
            ),
        }
    }
}

/// One patch of quick create's members, for an api of a protocol quick create never ran for.
struct IgnoredRow {
    case: &'static str,
    patch: Value,
}

/// The patches: each quick-create member on its own, and all three at once — a template that
/// re-applies one property set across both protocols.
fn ignored_rows() -> Vec<IgnoredRow> {
    vec![
        IgnoredRow {
            case: "a Target",
            patch: json!({ "target": "https://beta.example.com/beta" }),
        },
        IgnoredRow {
            case: "a Lambda function ARN Target",
            patch: json!({
                "target": "arn:aws:lambda:eu-west-1:000000000000:function:handler"
            }),
        },
        IgnoredRow {
            case: "a CredentialsArn",
            patch: json!({ "credentialsArn": "arn:aws:iam::000000000000:role/apigw" }),
        },
        IgnoredRow {
            case: "a RouteKey",
            patch: json!({ "routeKey": "GET /items" }),
        },
        IgnoredRow {
            case: "an empty Target, which removes nothing there is",
            patch: json!({ "target": "" }),
        },
        IgnoredRow {
            case: "every quick-create member at once",
            patch: json!({
                "target": "https://beta.example.com/beta",
                "credentialsArn": "arn:aws:iam::000000000000:role/apigw",
                "routeKey": "GET /items"
            }),
        },
    ]
}

#[tokio::test]
async fn a_quick_create_member_configures_nothing_on_an_api_of_another_protocol() {
    for (index, row) in ignored_rows().into_iter().enumerate() {
        let case = row.case;
        // One emulator and one api per row, so the integrations and routes counted below
        // are this row's doing.
        let emulator = emulator();
        let name = format!("socket-patch-{index}");
        let selection_expression = "$request.body.op";
        let api_id = create_api(
            &emulator,
            case,
            json!({
                "name": name,
                "protocolType": WEBSOCKET_PROTOCOL_TYPE,
                "routeSelectionExpression": selection_expression
            }),
        )
        .await;
        let (status, before) = call(&emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetApi, got {status} {before}"
        );

        let (status, answered) = update_api(&emulator, &api_id, row.patch.clone()).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected UpdateApi to accept {}, got {status} {answered}",
            row.patch
        );
        // The patch answers with the api's OWN representation: its id, its protocol and the
        // members no quick-create member touches.
        for (member, expected) in [
            ("apiId", api_id.clone()),
            ("protocolType", WEBSOCKET_PROTOCOL_TYPE.to_string()),
            ("name", name.clone()),
            ("routeSelectionExpression", selection_expression.to_string()),
        ] {
            assert_eq!(
                as_str(&answered, member),
                expected,
                "case {case:?}: expected the patch to report {member} as {expected:?}, got \
                 {answered}"
            );
        }

        // And it configured NOTHING: the api holds no integration and no route, and reads
        // back exactly as it was.
        for collection in ["integrations", "routes"] {
            let held = items(
                &emulator,
                case,
                &format!("/v2/apis/{api_id}/{collection}"),
            )
            .await;
            assert!(
                held.is_empty(),
                "case {case:?}: expected the api to hold no {collection}, got {held:?}"
            );
        }
        let (status, after) = call(&emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetApi, got {status} {after}"
        );
        assert_eq!(
            after, before,
            "case {case:?}: a quick-create member must leave the api as it was; expected \
             {before}, got {after}"
        );
    }
}
