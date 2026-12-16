// SPDX-License-Identifier: CC0-1.0

//! The per-ruleset RULE CAP, on every operation that persists a ruleset body:
//! `CreateLicenseAssetRuleset` and `UpdateLicenseAssetRuleset`, driven as awsJson1_1
//! requests (`POST /`, `X-Amz-Target: AWSLicenseManager.<Operation>`) through the same
//! `MultiServiceRouter` the production emulator mounts.
//!
//! The rule under test: the cap on how many rules one license asset ruleset may carry is
//! a documented rule about the RESOURCE, not a bound the model publishes for the rule
//! list, so a body carrying more rules than the cap is refused with the modelled
//! `ValidationException` (HTTP 400) in the service's own fixed sentence — the resource
//! type and the cap, with no member name and no value the request carried — and nothing
//! is stored or changed; a body at or under the cap is accepted and reads its rules back
//! in request order. A value the STORE will not take (a reserved tag key, say) is a
//! different class and stays on `InvalidParameterValueException`, so the two refusals
//! stay distinguishable.
//!
//! Every assertion is about STORED state: what a refusal left behind is read back through
//! `GetLicenseAssetRuleset`, never off the response that refused it.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix: the service shape's name
/// (`smithy_query(query="service_info")` reports `AWSLicenseManager`).
const TARGET_PREFIX: &str = "AWSLicenseManager";

/// The region the harness signs for.
const REGION: &str = "us-east-1";

/// The most rules one ruleset may carry: the documented License Manager cap, which
/// `LicenseAssetRuleList` publishes no `@length` for
/// (`smithy_query(query="shape",shape="LicenseAssetRuleList")`).
const MAX_RULES: usize = 5;

/// How many rules the ruleset an update case starts from carries, so a refused update can
/// be told from an accepted one by what the store still holds.
const STARTING_RULES: usize = 2;

/// How License Manager refuses a ruleset carrying more rules than [`MAX_RULES`]: fixed
/// text naming the resource type and the cap, with no member name, no per-request value
/// and no trailing period.
const TOO_MANY_RULES_MESSAGE: &str = "LicenseAssetRuleset cannot have more than 5 rules";

/// One emulator: a single shared engine behind the router, exactly as `core/router`
/// assembles it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The harness signs nothing, so authentication is off for this router only.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_licensemanager_awslicensemanager::EmulatedService::new(engine),
    );
    router
}

/// Send one awsJson1_1 request and return its status and body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTHARNESS/20260101/{REGION}/license-manager/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=0"
            ),
        )
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{operation}: response body is not JSON ({error}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// The wire error code of a failure body: the last segment of awsJson's `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .map(|wire| wire.split('#').next_back().unwrap_or(wire).to_string())
        .unwrap_or_else(|| format!("<no __type in {body}>"))
}

/// The `Message` of a failure body.
fn error_message(body: &Value) -> String {
    body.get("Message")
        .and_then(Value::as_str)
        .map(ToString::to_string)
        .unwrap_or_else(|| format!("<no Message in {body}>"))
}

/// One instance rule matching `value` on `InstanceType`: the smallest rule body a ruleset
/// can carry.
fn rule(value: &str) -> Value {
    json!({
        "RuleStatement": {
            "InstanceRuleStatement": {
                "MatchingRuleStatement": {
                    "KeyToMatch": "InstanceType",
                    "Constraint": "Equals",
                    "ValueToMatch": [value],
                }
            }
        }
    })
}

/// `count` distinct rules, each matching a different value, so a read-back can be checked
/// for ORDER and not only for length.
fn rules(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| rule(&format!("t3.size-{index}")))
            .collect(),
    )
}

/// `CreateLicenseAssetRuleset` carrying `rule_count` rules under `name`/`token`.
async fn create(
    router: &MultiServiceRouter,
    name: &str,
    token: &str,
    rule_count: usize,
) -> (u16, Value) {
    call(
        router,
        "CreateLicenseAssetRuleset",
        &json!({
            "Name": name,
            "Rules": rules(rule_count),
            "ClientToken": token,
        }),
    )
    .await
}

/// `UpdateLicenseAssetRuleset` replacing the body of `arn` with `rule_count` rules.
async fn update(
    router: &MultiServiceRouter,
    arn: &str,
    name: &str,
    rule_count: usize,
) -> (u16, Value) {
    call(
        router,
        "UpdateLicenseAssetRuleset",
        &json!({
            "LicenseAssetRulesetArn": arn,
            "Name": name,
            "Rules": rules(rule_count),
            "ClientToken": format!("token-update-{rule_count}"),
        }),
    )
    .await
}

/// `GetLicenseAssetRuleset` for `arn`, which must resolve.
async fn stored_ruleset(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let (status, response) = call(
        router,
        "GetLicenseAssetRuleset",
        &json!({"LicenseAssetRulesetArn": arn}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the stored ruleset to read back, got {status} {response}"
    );
    response["LicenseAssetRuleset"].clone()
}

/// Which operation a case drives the ruleset body through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Writer {
    /// `CreateLicenseAssetRuleset`, which mints the ruleset.
    Create,
    /// `UpdateLicenseAssetRuleset`, which replaces the body of a stored one.
    Update,
}

/// The cap holds on every operation that persists a ruleset body, and a body past it is
/// refused as a validation failure in the service's own sentence, leaving the store as it
/// was.
///
/// The table spans what the rule generalises over: the operation that writes the body, and
/// how many rules it carries — under the published bound, at it, the first count past it,
/// and counts well beyond it.
#[tokio::test]
async fn every_operation_that_writes_a_ruleset_body_holds_it_to_the_rule_cap() {
    let counts: [usize; 6] = [1, 4, MAX_RULES, MAX_RULES + 1, MAX_RULES + 2, 12];

    for writer in [Writer::Create, Writer::Update] {
        for count in counts {
            let case = format!("{writer:?} carrying {count} rule(s)");
            let router = emulator();

            // Every case starts from one stored ruleset, which is the subject an update
            // rewrites and the neighbour a create must leave alone.
            let (status, created) =
                create(&router, "the stored ruleset", "token-start", STARTING_RULES).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the {STARTING_RULES}-rule ruleset this case starts from is \
                 accepted, got {status} {created}"
            );
            let subject = created["LicenseAssetRulesetArn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no ARN in {created}"))
                .to_string();

            let (status, response) = match writer {
                Writer::Create => {
                    create(&router, "a written ruleset", "token-written", count).await
                }
                Writer::Update => update(&router, &subject, "a written ruleset", count).await,
            };

            if count <= MAX_RULES {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected a body at or under the cap of {MAX_RULES} to be \
                     accepted, got {status} {response}"
                );
                let written = response["LicenseAssetRulesetArn"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: no ARN in {response}"))
                    .to_string();
                let read = stored_ruleset(&router, &case, &written).await;
                assert_eq!(
                    read["Rules"],
                    rules(count),
                    "case {case:?}: expected the rules the request carried, in request order, got \
                     {read}"
                );
                continue;
            }

            assert_eq!(
                status, 400,
                "case {case:?}: expected a body past the cap of {MAX_RULES} to be refused, got \
                 {status} {response}"
            );
            assert_eq!(
                error_code(&response),
                "ValidationException",
                "case {case:?}: expected the modelled ValidationException, got {response}"
            );
            assert_eq!(
                error_message(&response),
                TOO_MANY_RULES_MESSAGE,
                "case {case:?}: expected the rule-cap sentence, got {response}"
            );

            // The refusal changed nothing: the ruleset the case started from still holds
            // the body it was created with, whichever operation was refused.
            let read = stored_ruleset(&router, &case, &subject).await;
            assert_eq!(
                read["Rules"],
                rules(STARTING_RULES),
                "case {case:?}: expected the refusal to have left the stored body alone, got {read}"
            );
            assert_eq!(
                read["Name"].as_str(),
                Some("the stored ruleset"),
                "case {case:?}: expected the refusal to have left the stored name alone, got {read}"
            );
        }
    }
}

/// A refused create leaves no ruleset and no idempotency token behind: the same
/// `ClientToken` still mints a ruleset once the body fits the cap.
#[tokio::test]
async fn a_create_refused_by_the_cap_frees_its_client_token() {
    let case = "a token first used by a refused create";
    let router = emulator();
    let token = "token-refused-then-accepted";

    let (status, response) = create(&router, "too many rules", token, MAX_RULES + 1).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the oversized create to be refused, got {status} {response}"
    );

    let (status, response) = create(&router, "within the cap", token, MAX_RULES).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the same token to mint a ruleset for a body that fits, got \
         {status} {response}"
    );
    let arn = response["LicenseAssetRulesetArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no ARN in {response}"))
        .to_string();
    let read = stored_ruleset(&router, case, &arn).await;
    assert_eq!(
        read["Rules"],
        rules(MAX_RULES),
        "case {case:?}: expected the accepted request's own rules, got {read}"
    );
    assert_eq!(
        read["Name"].as_str(),
        Some("within the cap"),
        "case {case:?}: expected the accepted request's own name, got {read}"
    );
}

/// A body the STORE will not take is a different refusal class: a reserved tag key keeps
/// answering `InvalidParameterValueException`, so the rule cap is the only refusal of this
/// path that states a validation failure.
#[tokio::test]
async fn a_rejected_value_in_the_same_body_stays_a_parameter_refusal() {
    let case = "a reserved tag key beside an acceptable rule list";
    let router = emulator();
    let (status, response) = call(
        &router,
        "CreateLicenseAssetRuleset",
        &json!({
            "Name": "tagged-ruleset",
            "Rules": rules(1),
            "Tags": [{"Key": "aws:reserved", "Value": "no"}],
            "ClientToken": "token-tagged",
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the create to be refused, got {status} {response}"
    );
    assert_eq!(
        error_code(&response),
        "InvalidParameterValueException",
        "case {case:?}: expected the modelled InvalidParameterValueException, got {response}"
    );
    assert_ne!(
        error_message(&response),
        TOO_MANY_RULES_MESSAGE,
        "case {case:?}: expected a refusal about the tag, not the rule cap, got {response}"
    );
}
