// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of the Security Hub plan a V2 subscription holds:
//! `EnableSecurityHubV2` → `DescribeSecurityHubV2` → `UpdateSecurityHubV2`.
//!
//! RULE under test: the plan a hub V2 subscription holds is the plan the last ACCEPTED
//! plan-setting call named — `EnableSecurityHubV2` when it created the subscription (the
//! Essentials plan when that call named none) and `UpdateSecurityHubV2` thereafter — and
//! `DescribeSecurityHubV2` reports that stored plan and nothing else. Enabling an account
//! that is already subscribed on another plan is refused with the modelled
//! `ConflictException`, updating one that is not subscribed at all with the modelled
//! `ResourceNotFoundException`, and moving onto the standard plan turns off the opt-in
//! features only the Essentials plan carries.
//!
//! Every case drives the real restJson1 wire path through `MultiServiceRouter` — the JSON
//! bodies, the HTTP methods the model binds to `/hubv2` and the per-Region SigV4 credential
//! scope — so a route, a status code or a serialized member that is wrong on the wire fails
//! here.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The sentence this service words for the absent subscription, read from the crate rather
// than restated, so the case that asserts it cannot drift from it.
use service_com_amazonaws_securityhub_securityhubapiservice::state::HUB_V2_NOT_FOUND_MESSAGE;

/// The Region the test signs for; the handler reads it out of the SigV4 credential scope,
/// exactly as a signed SDK request carries it.
const REGION: &str = "us-east-1";

/// The account every emulated caller presents.
const ACCOUNT_ID: &str = "000000000000";

/// Every plan the model publishes: the values of the `SecurityHubPlan` enum
/// (`smithy_query(query="shape", shape="SecurityHubPlan")` reports exactly
/// `["SECURITYHUB", "SECURITYHUB_ESSENTIALS"]`).
const PLAN_STANDARD: &str = "SECURITYHUB";
const PLAN_ESSENTIALS: &str = "SECURITYHUB_ESSENTIALS";
const PLANS: &[&str] = &[PLAN_STANDARD, PLAN_ESSENTIALS];

/// Every opt-in feature the model publishes: the values of the `FeatureName` enum
/// (`smithy_query(query="shape", shape="FeatureName")` reports exactly
/// `["NETWORK_SCANNING"]`). The `SecurityHubPlan` documentation names that set as the
/// capabilities the Essentials plan carries and the standard plan does not.
const FEATURE_NAMES: &[&str] = &["NETWORK_SCANNING"];

/// The two `FeatureStatus` values (`smithy_query(query="shape", shape="FeatureStatus")`).
const STATUS_ENABLED: &str = "ENABLED";
const STATUS_DISABLED: &str = "DISABLED";

/// One emulator with the Security Hub service mounted, driven over HTTP.
struct Harness {
    router: MultiServiceRouter,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_securityhub_securityhubapiservice::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// Dispatch one request and return `(status, parsed body)`. An empty body parses as
    /// `Value::Null`, which is what an operation with no output members returns.
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let serialized = body.map(|b| serde_json::to_vec(&b).expect("serializable request body"));
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261109/{REGION}/securityhub/aws4_request, \
                     SignedHeaders=host, Signature=0000"
                ),
            )
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(serialized.unwrap_or_default()))
            .expect("valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.into_body();
        let parsed = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    async fn enable_v2(&self, body: Value) -> (u16, Value) {
        self.call("POST", "/hubv2", Some(body)).await
    }

    async fn describe_v2(&self) -> (u16, Value) {
        self.call("GET", "/hubv2", None).await
    }

    async fn update_v2(&self, body: Value) -> (u16, Value) {
        self.call("PATCH", "/hubv2", Some(body)).await
    }

    async fn enable_feature(&self, feature: &str) -> (u16, Value) {
        self.call("POST", &format!("/hubv2/feature/{feature}"), None)
            .await
    }
}

/// The ARN the V2 resource of this Region answers to.
fn expected_hub_v2_arn() -> String {
    format!("arn:aws:securityhub:{REGION}:{ACCOUNT_ID}:hubv2/default")
}

/// The error code an error body carries, in the envelope this service renders.
fn error_code(body: &Value) -> String {
    body["Code"]
        .as_str()
        .or_else(|| body["Type"].as_str())
        .or_else(|| body["__type"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// The error message an error body carries.
fn error_message(body: &Value) -> String {
    body["Message"]
        .as_str()
        .or_else(|| body["message"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// The status `DescribeSecurityHubV2` reports for one opt-in feature.
fn feature_status(body: &Value, feature: &str) -> String {
    body["Features"][feature]["FeatureStatus"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// One row of the enable table: the case name, the request body, and the plan the created
/// subscription must hold.
type EnableCase = (&'static str, Value, &'static str);

/// RULE: `EnableSecurityHubV2` creates the subscription on the plan the request named, and
/// on the Essentials plan when it named none ("If you omit this parameter, the default is
/// `SECURITYHUB_ESSENTIALS`"); `DescribeSecurityHubV2` reports that stored plan, the same
/// on every call.
///
/// The rows differ along what the rule generalises over: whether the request states a plan
/// at all, which of the published plans it states, and whether it states tags beside it.
#[tokio::test]
async fn enable_stores_the_plan_the_request_named() {
    let mut cases: Vec<EnableCase> = vec![
        ("no plan", json!({}), PLAN_ESSENTIALS),
        (
            "no plan, with tags",
            json!({ "Tags": { "team": "security" } }),
            PLAN_ESSENTIALS,
        ),
    ];
    // Every published plan is driven, so the rule is asserted over the model's own value
    // set rather than over one entry of it.
    for plan in PLANS {
        cases.push((plan, json!({ "SecurityHubPlan": plan }), plan));
    }

    for (case, body, expected) in cases {
        let harness = Harness::new();
        let (status, created) = harness.enable_v2(body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: EnableSecurityHubV2 expected 200, got {status} with {created}"
        );
        assert_eq!(
            created["HubV2Arn"].as_str(),
            Some(expected_hub_v2_arn().as_str()),
            "case {case:?}: the enable must answer the hub V2 ARN, got {created}"
        );

        let (status, first) = harness.describe_v2().await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeSecurityHubV2 expected 200, got {status} with {first}"
        );
        assert_eq!(
            first["SecurityHubPlan"].as_str(),
            Some(expected),
            "case {case:?}: the read must report the stored plan, got {first}"
        );

        // A read reports the same resource every time: the plan is stored, not minted per
        // call.
        let (_, second) = harness.describe_v2().await;
        assert_eq!(
            second, first,
            "case {case:?}: two reads of one subscription must agree, got {second} then {first}"
        );
    }
}

/// RULE: `UpdateSecurityHubV2` moves the subscription onto the plan the request names and
/// answers the subscription's ARN; the read then reports that plan. The call is idempotent,
/// so naming the plan the account already uses changes nothing at all.
///
/// The rows are every ordered pair of published plans — the plan the subscription is
/// created on crossed with the plan it is moved to — so both a real change and the
/// idempotent no-op of each plan are covered.
#[tokio::test]
async fn update_moves_the_subscription_onto_the_named_plan() {
    for created_on in PLANS {
        for moved_to in PLANS {
            let case = format!("{created_on} -> {moved_to}");
            let harness = Harness::new();
            let (status, created) = harness
                .enable_v2(json!({ "SecurityHubPlan": created_on }))
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: EnableSecurityHubV2 expected 200, got {status} with {created}"
            );
            let (_, before) = harness.describe_v2().await;

            let (status, updated) = harness
                .update_v2(json!({ "SecurityHubPlan": moved_to }))
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: UpdateSecurityHubV2 expected 200, got {status} with {updated}"
            );
            assert_eq!(
                updated["HubV2Arn"].as_str(),
                Some(expected_hub_v2_arn().as_str()),
                "case {case:?}: the update must answer the hub V2 ARN, got {updated}"
            );

            let (status, after) = harness.describe_v2().await;
            assert_eq!(
                status, 200,
                "case {case:?}: DescribeSecurityHubV2 expected 200, got {status} with {after}"
            );
            assert_eq!(
                after["SecurityHubPlan"].as_str(),
                Some(*moved_to),
                "case {case:?}: the read must report the plan the update named, got {after}"
            );
            // The subscription's own identity never moves with its plan.
            assert_eq!(
                after["SubscribedAt"], before["SubscribedAt"],
                "case {case:?}: SubscribedAt must not move, got {after} after {before}"
            );
            if created_on == moved_to {
                assert_eq!(
                    after, before,
                    "case {case:?}: naming the plan the account already uses must change \
                     nothing, got {after} after {before}"
                );
            }
        }
    }
}

/// RULE: a plan is a property of the subscription, so `EnableSecurityHubV2` on an account
/// already subscribed on ANOTHER plan is refused with HTTP 409 `ConflictException` and
/// changes nothing, while the same call naming the plan already held is the no-op repeated
/// enable.
///
/// The rows are every ordered pair of published plans, so each plan is covered both as the
/// one held and as the one asked for.
#[tokio::test]
async fn enable_refuses_a_second_plan_for_an_enabled_account() {
    for held in PLANS {
        for asked in PLANS {
            let case = format!("holding {held}, asking {asked}");
            let harness = Harness::new();
            let (status, _) = harness.enable_v2(json!({ "SecurityHubPlan": held })).await;
            assert_eq!(status, 200, "case {case:?}: the first enable must succeed");
            let (_, before) = harness.describe_v2().await;

            let (status, body) = harness.enable_v2(json!({ "SecurityHubPlan": asked })).await;
            if held == asked {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a repeated enable on the plan already held expected 200, \
                     got {status} with {body}"
                );
            } else {
                assert_eq!(
                    status, 409,
                    "case {case:?}: expected 409 for a plan the account is not enabled with, \
                     got {status} with {body}"
                );
                assert_eq!(
                    error_code(&body),
                    "ConflictException",
                    "case {case:?}: expected the modelled conflict shape, got {body}"
                );
                let message = error_message(&body);
                assert!(
                    message.contains(held) && message.contains(ACCOUNT_ID),
                    "case {case:?}: the sentence must name the account and the plan it holds, \
                     got {message:?}"
                );
                assert!(
                    message.contains("UpdateSecurityHubV2"),
                    "case {case:?}: the sentence must point at the operation that changes the \
                     plan, got {message:?}"
                );
            }

            // Refused or no-op, the stored subscription is untouched either way.
            let (_, after) = harness.describe_v2().await;
            assert_eq!(
                after, before,
                "case {case:?}: neither answer may change the subscription, got {after} after \
                 {before}"
            );
        }
    }
}

/// RULE: "To change the plan, you must first enable Security Hub by calling
/// `EnableSecurityHubV2`" — an account/Region with no subscription has no plan to change,
/// which is the modelled `ResourceNotFoundException` (404) this service words for that
/// resource.
///
/// The rows are every published plan, so the refusal does not depend on which plan was
/// asked for.
#[tokio::test]
async fn update_needs_a_subscription() {
    for plan in PLANS {
        let harness = Harness::new();
        let (status, body) = harness.update_v2(json!({ "SecurityHubPlan": plan })).await;
        assert_eq!(
            status, 404,
            "case {plan:?}: expected 404 with no subscription, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {plan:?}: expected the modelled not-found shape, got {body}"
        );
        assert_eq!(
            error_message(&body),
            HUB_V2_NOT_FOUND_MESSAGE,
            "case {plan:?}: the sentence must be the one this service words for the absent \
             subscription, got {body}"
        );
    }
}

/// RULE: the opt-in capabilities `FeatureName` publishes are the Essentials plan's, so
/// moving onto the standard plan turns every one of them off, and moving back onto the
/// Essentials plan does not turn any of them back on — the status is the last opt-in call's,
/// not something the plan restores.
///
/// Every feature the model publishes is driven through the whole sequence, so the rule is
/// asserted over the feature catalog rather than over one entry of it.
#[tokio::test]
async fn moving_to_the_standard_plan_disables_the_essentials_features() {
    for feature in FEATURE_NAMES {
        let harness = Harness::new();
        let (status, _) = harness
            .enable_v2(json!({ "SecurityHubPlan": PLAN_ESSENTIALS }))
            .await;
        assert_eq!(status, 200, "case {feature:?}: the enable must succeed");

        let (status, body) = harness.enable_feature(feature).await;
        assert_eq!(
            status, 200,
            "case {feature:?}: EnableSecurityHubFeatureV2 expected 200, got {status} with {body}"
        );
        let (_, enabled) = harness.describe_v2().await;
        assert_eq!(
            feature_status(&enabled, feature),
            STATUS_ENABLED,
            "case {feature:?}: the feature must read back ENABLED, got {enabled}"
        );

        let (status, body) = harness
            .update_v2(json!({ "SecurityHubPlan": PLAN_STANDARD }))
            .await;
        assert_eq!(
            status, 200,
            "case {feature:?}: UpdateSecurityHubV2 expected 200, got {status} with {body}"
        );
        let (_, standard) = harness.describe_v2().await;
        assert_eq!(
            standard["SecurityHubPlan"].as_str(),
            Some(PLAN_STANDARD),
            "case {feature:?}: the read must report the standard plan, got {standard}"
        );
        assert_eq!(
            feature_status(&standard, feature),
            STATUS_DISABLED,
            "case {feature:?}: the standard plan carries no opt-in capability, so the feature \
             must read back DISABLED, got {standard}"
        );

        let (status, body) = harness
            .update_v2(json!({ "SecurityHubPlan": PLAN_ESSENTIALS }))
            .await;
        assert_eq!(
            status, 200,
            "case {feature:?}: moving back expected 200, got {status} with {body}"
        );
        let (_, back) = harness.describe_v2().await;
        assert_eq!(
            feature_status(&back, feature),
            STATUS_DISABLED,
            "case {feature:?}: a plan change turns a feature off, it does not turn one back \
             on, got {back}"
        );
    }
}

/// RULE: `FeatureDetail$UpdatedAt` is modelled `@timestampFormat("date-time")`
/// (`smithy_query(query="shape", shape="FeatureDetail")`), so the subscription read carries
/// it as an RFC 3339 string and never as a bare epoch number.
///
/// Pinned here beside the plan because `DescribeSecurityHubV2` is the one operation that
/// reports the shape; the rows differ along the status the feature is in when it is read,
/// which is what moves the instant the member reports.
#[tokio::test]
async fn the_feature_detail_timestamp_travels_as_an_rfc_3339_string() {
    let harness = Harness::new();
    let (status, _) = harness
        .enable_v2(json!({ "SecurityHubPlan": PLAN_ESSENTIALS }))
        .await;
    assert_eq!(status, 200, "the enable must succeed");

    for case in ["as created", "after an opt-in"] {
        if case == "after an opt-in" {
            for feature in FEATURE_NAMES {
                let (status, body) = harness.enable_feature(feature).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: EnableSecurityHubFeatureV2 expected 200, got {status} with \
                     {body}"
                );
            }
        }
        let (_, described) = harness.describe_v2().await;
        for feature in FEATURE_NAMES {
            let reported = described["Features"][feature]["UpdatedAt"].clone();
            assert!(
                !reported.is_number(),
                "case {case:?} {feature}: UpdatedAt is modelled @timestampFormat(\"date-time\"), \
                 so it must be an RFC 3339 string and never an epoch number, got {reported:?}"
            );
            let text = reported.as_str().unwrap_or_else(|| {
                panic!("case {case:?} {feature}: UpdatedAt must be a JSON string, got {reported:?}")
            });
            let parsed = aws_smithy_types::DateTime::from_str(
                text,
                aws_smithy_types::date_time::Format::DateTime,
            )
            .unwrap_or_else(|error| {
                panic!(
                    "case {case:?} {feature}: UpdatedAt must be a readable RFC 3339 instant, got \
                     {text:?}: {error}"
                )
            });
            assert!(
                parsed.secs() > 0,
                "case {case:?} {feature}: UpdatedAt must name an instant after the epoch, got \
                 {text:?}"
            );
        }
    }
}
