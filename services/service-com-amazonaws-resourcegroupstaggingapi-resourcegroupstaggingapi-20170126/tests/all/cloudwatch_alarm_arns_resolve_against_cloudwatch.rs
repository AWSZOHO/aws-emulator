// SPDX-License-Identifier: CC0-1.0

//! An Amazon CloudWatch ARN named by `TagResources` or `UntagResources` is resolved against
//! AMAZON CLOUDWATCH'S OWN state.
//!
//! THE RULE: this API tags resources that are not its own, so a `FailedResourcesMap` entry
//! carries "any valid error code returned by the Amazon Web Services service that hosts the
//! resource that the ARN key represents" beside "the HTTP status code of the common error"
//! (`smithy_query(query="shape",shape="FailureInfo")`). An ARN of a kind the hosting service
//! tags, naming a resource it holds none of, and a write that would take one resource past
//! the tags that service lets it carry, are therefore entries keyed by THAT ARN alone — with
//! that service's own status and wire code — while every other ARN of the same request is
//! written into its own resource's tag set and the refused resource keeps exactly the tags it
//! had.
//!
//! For Amazon CloudWatch those two refusals are, read from that service's model
//! (`smithy_query(query="shape",shape="ResourceNotFoundException,InvalidParameterValueException")`
//! on `services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/…`):
//! `ResourceNotFoundException` at HTTP 404, and `InvalidParameterValueException`, whose
//! awsQuery wire code is `InvalidParameterValue`, at HTTP 400. Neither carries a message, so
//! neither entry does: `FailureInfo$ErrorMessage` is "the error message that accompanies the
//! failure", and this API invents no sentence the hosting service never wrote.
//!
//! The suite spans the taggable KINDS a `cloudwatch` ARN can name, the tag count a write
//! leaves one alarm with (under the bound, exactly at it, and one past it), and both of this
//! API's batch writes, because the rule is about the ARN rather than about the call.
//!
//! The tagging wire and the `GetResources` readers are the sibling suite's
//! ([`crate::elb_tagged_resource_index`]), reused rather than copied.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::{json, Value};

use service_com_amazonaws_cloudwatch_graniteserviceversion20100801 as owner_cloudwatch;
use service_com_amazonaws_resourcegroupstaggingapi_resourcegroupstaggingapi_20170126::EmulatedService as TaggingService;
use smithy_server_runtime::MultiServiceRouter;

use crate::elb_tagged_resource_index::{
    account, expected, page_arns, page_tags, resources_for, tagging, REGION,
};

/// The SigV4 signing name Amazon CloudWatch is routed on (`aws.auth#sigv4$name`).
const MONITORING: &str = "monitoring";

/// The `X-Amz-Target` prefix of the CloudWatch service shape, as that model names it.
const CLOUDWATCH_TARGET_PREFIX: &str = "GraniteServiceVersion20100801";

/// The metric namespace every alarm below watches; nothing publishes into it, so no
/// evaluation of these alarms changes anything this suite reads.
const NAMESPACE: &str = "Sim2Real/Tagging";

/// The tag each alarm is CREATED with, so a write through this API is shown to merge into the
/// set CloudWatch already held rather than to replace it.
const BASELINE: (&str, &str) = ("sim2real", "alarm-tag-dispatch");

/// The pair every batch below writes.
const WRITTEN: (&str, &str) = ("team", "ledger");

/// How many tags one CloudWatch resource may carry: "You can associate as many as 50 tags
/// with a CloudWatch resource." (`TagResource`), the bound that service's own store states
/// ([`owner_cloudwatch::state::MAX_TAGS_PER_RESOURCE`]), named here rather than restated.
const MAX_TAGS: usize = owner_cloudwatch::state::MAX_TAGS_PER_RESOURCE;

/// A router carrying this API and Amazon CloudWatch over ONE engine — the arrangement
/// `core/router` builds — so the alarms are created and read back through CloudWatch's OWN
/// wire.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The tests exercise handler behaviour, not SigV4: the `Authorization` header below is
    // present because it is what routes a request to a signing name, not to be verified.
    router.set_request_authentication(false);
    router.register_service(TaggingService::new(Arc::clone(&engine)));
    router.register_service(owner_cloudwatch::EmulatedService::new(engine));
    router
}

/// One Amazon CloudWatch operation, over the `awsJson1_0` wire that model publishes.
async fn cw(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{MONITORING}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header(
            "x-amz-target",
            format!("{CLOUDWATCH_TARGET_PREFIX}.{operation}"),
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{MONITORING}/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "CloudWatch {operation} answered a body that is not JSON ({error}): {}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, parsed)
}

/// One Amazon CloudWatch operation that must answer 200.
async fn cw_ok(router: &MultiServiceRouter, operation: &str, body: Value) -> Value {
    let (status, parsed) = cw(router, operation, body).await;
    assert_eq!(
        status, 200,
        "CloudWatch {operation} must answer 200, got {status} with {parsed}"
    );
    parsed
}

/// A tag list as CloudWatch's own `Tag` records cross the wire.
fn cw_tag_list(tags: &[(String, String)]) -> Value {
    Value::Array(
        tags.iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect(),
    )
}

/// Create a no-action metric alarm carrying `tags`, and answer the ARN CloudWatch reports for
/// it.
///
/// The ARN is READ BACK from that service's own `DescribeAlarms` rather than built here, so
/// the value this API is asked to tag is the one a client holds.
async fn alarm(router: &MultiServiceRouter, name: &str, tags: &[(String, String)]) -> String {
    cw_ok(
        router,
        "PutMetricAlarm",
        json!({
            "AlarmName": name,
            "Namespace": NAMESPACE,
            "MetricName": "Depth",
            "Statistic": "Average",
            "Period": 60,
            "EvaluationPeriods": 1,
            "Threshold": 1.0,
            "ComparisonOperator": "GreaterThanThreshold",
            "TreatMissingData": "missing",
            "ActionsEnabled": false,
            "Tags": cw_tag_list(tags),
        }),
    )
    .await;
    let described = cw_ok(
        router,
        "DescribeAlarms",
        json!({ "AlarmNames": [name], "AlarmTypes": ["MetricAlarm"] }),
    )
    .await;
    described["MetricAlarms"]
        .as_array()
        .and_then(|alarms| alarms.first())
        .and_then(|found| found["AlarmArn"].as_str())
        .unwrap_or_else(|| panic!("DescribeAlarms reported no alarm for {name}: {described}"))
        .to_string()
}

/// The alarm names CloudWatch itself reports for `name`, which is empty for a name no alarm
/// was ever created under.
async fn described_alarms(router: &MultiServiceRouter, name: &str) -> Vec<String> {
    let described = cw_ok(router, "DescribeAlarms", json!({ "AlarmNames": [name] })).await;
    let mut found: Vec<String> = Vec::new();
    for member in ["MetricAlarms", "CompositeAlarms", "LogAlarms"] {
        for reported in described[member].as_array().unwrap_or(&Vec::new()) {
            if let Some(reported) = reported["AlarmName"].as_str() {
                found.push(reported.to_string());
            }
        }
    }
    found
}

/// The tag map CloudWatch's OWN `ListTagsForResource` reports for one ARN.
async fn cw_tags(router: &MultiServiceRouter, arn: &str) -> BTreeMap<String, String> {
    let listed = cw_ok(router, "ListTagsForResource", json!({ "ResourceARN": arn })).await;
    listed["Tags"]
        .as_array()
        .unwrap_or_else(|| panic!("a ListTagsForResource body with no Tags: {listed}"))
        .iter()
        .map(|tag| {
            (
                tag["Key"].as_str().expect("Tag.Key").to_string(),
                tag["Value"].as_str().expect("Tag.Value").to_string(),
            )
        })
        .collect()
}

/// The `FailedResourcesMap` of a batch answer, as `ARN -> (StatusCode, ErrorCode,
/// ErrorMessage)` — the message as the MEMBER, so an absent one is told apart from an empty
/// sentence.
fn failures(body: &Value) -> BTreeMap<String, (i64, Option<String>, Option<String>)> {
    body["FailedResourcesMap"]
        .as_object()
        .unwrap_or_else(|| panic!("a batch body with no FailedResourcesMap: {body}"))
        .iter()
        .map(|(arn, failure)| {
            (
                arn.clone(),
                (
                    failure["StatusCode"].as_i64().unwrap_or_default(),
                    failure
                        .get("ErrorCode")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    failure
                        .get("ErrorMessage")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                ),
            )
        })
        .collect()
}

/// One batch write of this API that must answer HTTP 200, and the body it answered.
async fn batch(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    arns: &[String],
    pair: (&str, &str),
) -> Value {
    let request = if operation == "TagResources" {
        json!({ "ResourceARNList": arns, "Tags": { pair.0: pair.1 } })
    } else {
        json!({ "ResourceARNList": arns, "TagKeys": [pair.0] })
    };
    let (status, body) = tagging(router, operation, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a per-resource failure is still HTTP 200 from {operation}, got {status} \
         with body {body}"
    );
    body
}

/// What a per-resource failure of this owner must carry: its own HTTP status, its own wire
/// code, and no message at all.
const NOT_FOUND: (i64, &str) = (404, "ResourceNotFoundException");

/// The other refusal, for a write that would pass the tag ceiling.
const BAD_VALUE: (i64, &str) = (400, "InvalidParameterValue");

/// Assert that `body` names exactly `refused`, each entry carrying `fields` and no
/// `ErrorMessage` member.
fn only_refused(case: &str, body: &Value, refused: &[(&str, (i64, &str))]) {
    let got = failures(body);
    let named: BTreeSet<&str> = got.keys().map(String::as_str).collect();
    let want: BTreeSet<&str> = refused.iter().map(|(arn, _)| *arn).collect();
    assert_eq!(
        named, want,
        "case {case:?}: expected exactly {want:?} in FailedResourcesMap, got {named:?}"
    );
    for (arn, (status_code, error_code)) in refused {
        let entry = got
            .get(*arn)
            .unwrap_or_else(|| panic!("case {case:?}: no FailedResourcesMap entry for {arn}"));
        assert_eq!(
            (entry.0, entry.1.as_deref()),
            (*status_code, Some(*error_code)),
            "case {case:?}: expected ({status_code}, {error_code:?}) for {arn}, got {entry:?}"
        );
        assert!(
            entry.2.is_none(),
            "case {case:?}: the hosting service words this refusal with no message, so the \
             entry for {arn} must carry none, got {entry:?}"
        );
    }
}

/// One ARN of a kind Amazon CloudWatch tags, naming a resource it holds none of.
///
/// The kinds, and the resource-part form each is addressed by, are that service's own: "The
/// ARN format of an alarm is arn:aws:cloudwatch:Region:account-id:alarm:alarm-name The ARN
/// format of a Contributor Insights rule is
/// arn:aws:cloudwatch:Region:account-id:insight-rule/insight-rule-name The ARN format of a
/// dashboard is arn:aws:cloudwatch::account-id:dashboard/dashboard-name The ARN format of a
/// metric stream is arn:aws:cloudwatch:Region:account-id:metric-stream/metric-stream-name"
/// (`smithy_query(query="doc",shape="TagResourceInput",member="ResourceARN")` on the
/// CloudWatch model) — so the rows span the kinds rather than only the alarm the report was
/// filed about, and a dashboard's ARN carries no Region at all.
fn absent_arns() -> Vec<(&'static str, String)> {
    let account = account();
    vec![
        (
            "an alarm that was never created",
            format!("arn:aws:cloudwatch:{REGION}:{account}:alarm:ghost-alarm"),
        ),
        (
            "an alarm name carrying upper case and a separator",
            format!("arn:aws:cloudwatch:{REGION}:{account}:alarm:Ghost_Alarm/Two"),
        ),
        (
            "a dashboard that was never created",
            format!("arn:aws:cloudwatch::{account}:dashboard/ghost-dashboard"),
        ),
        (
            "a metric stream that was never created",
            format!("arn:aws:cloudwatch:{REGION}:{account}:metric-stream/ghost-stream"),
        ),
        (
            "a Contributor Insights rule that was never created",
            format!("arn:aws:cloudwatch:{REGION}:{account}:insight-rule/ghost-rule"),
        ),
    ]
}

/// RULE: an ARN of a kind Amazon CloudWatch tags that names a resource it holds none of is
/// that ARN's OWN `FailedResourcesMap` entry — HTTP 404 with the code
/// `ResourceNotFoundException` and no message — while the live ARNs of the same batch are
/// tagged, and nothing comes into being under the absent name.
#[tokio::test]
async fn an_arn_cloudwatch_holds_no_resource_for_fails_for_that_arn_alone() {
    let router = emulator();
    let live = alarm(
        &router,
        "dispatch-live",
        &[(BASELINE.0.to_string(), BASELINE.1.to_string())],
    )
    .await;
    let rows = absent_arns();

    let mut arns: Vec<String> = vec![live.clone()];
    arns.extend(rows.iter().map(|(_, arn)| arn.clone()));
    let case = "every absent kind beside a live alarm";
    let body = batch(&router, case, "TagResources", &arns, WRITTEN).await;

    let refused: Vec<(&str, (i64, &str))> = rows
        .iter()
        .map(|(_, arn)| (arn.as_str(), NOT_FOUND))
        .collect();
    only_refused(case, &body, &refused);

    // The live alarm of that same batch was tagged, in CloudWatch's own tag set, merged into
    // the tag its create recorded.
    let held = cw_tags(&router, &live).await;
    assert_eq!(
        held,
        expected(&[BASELINE, WRITTEN]),
        "case {case:?}: expected CloudWatch to hold the create-time tag and the written one for \
         {live}, got {held:?}"
    );

    // A per-resource failure brings nothing into being: no alarm under the absent name, no
    // tag set for the absent ARN, and no row of this API's own projection.
    for (row, arn) in &rows {
        let page = resources_for(&router, arn).await;
        let reported = page_arns(&page);
        assert!(
            reported.is_empty(),
            "case {row:?}: expected GetResources to report nothing for {arn}, got {reported:?}"
        );
        let (status, answered) =
            cw(&router, "ListTagsForResource", json!({ "ResourceARN": arn })).await;
        assert_eq!(
            status, NOT_FOUND.0 as u16,
            "case {row:?}: CloudWatch itself must refuse {arn} with {}, got {status} with \
             {answered}",
            NOT_FOUND.0
        );
    }
    let named = described_alarms(&router, "ghost-alarm").await;
    assert!(
        named.is_empty(),
        "case {case:?}: expected DescribeAlarms to report no alarm under the absent name, got \
         {named:?}"
    );
}

/// RULE: the entry is composed per RESOURCE, so `UntagResources` answers an unresolvable ARN
/// with the same refusal `TagResources` does, and removes the named key from the live
/// resource's own tag set in the same call.
#[tokio::test]
async fn an_untag_batch_reports_the_same_per_resource_refusal() {
    let router = emulator();
    let live = alarm(
        &router,
        "dispatch-untag",
        &[
            (BASELINE.0.to_string(), BASELINE.1.to_string()),
            (WRITTEN.0.to_string(), WRITTEN.1.to_string()),
        ],
    )
    .await;
    let ghost = format!("arn:aws:cloudwatch:{REGION}:{}:alarm:ghost-untag", account());

    let case = "an untag batch naming an absent alarm";
    let body = batch(
        &router,
        case,
        "UntagResources",
        &[live.clone(), ghost.clone()],
        WRITTEN,
    )
    .await;
    only_refused(case, &body, &[(ghost.as_str(), NOT_FOUND)]);

    let held = cw_tags(&router, &live).await;
    assert_eq!(
        held,
        expected(&[BASELINE]),
        "case {case:?}: expected the named key to be removed from CloudWatch's own set for \
         {live}, got {held:?}"
    );
}

/// The tag set an alarm is created with when it must hold `count` tags: one marker plus as
/// many filler slots as the count needs.
fn filled(count: usize) -> Vec<(String, String)> {
    let mut tags = vec![(BASELINE.0.to_string(), BASELINE.1.to_string())];
    for slot in 1..count {
        tags.push((format!("slot-{slot:02}"), format!("v{slot:02}")));
    }
    tags
}

/// RULE: a write is refused for the one resource it would take past the tags that resource
/// may carry, and for no other — the resultant tag set is computed per ARN, so overwriting a
/// key a full resource already holds raises its count by nothing and is accepted, while a NEW
/// key on a full resource is refused with the hosting service's own parameter-value fault and
/// leaves that resource's stored tags exactly as they were.
#[tokio::test]
async fn the_tag_ceiling_refuses_only_the_resource_the_write_would_fill() {
    let router = emulator();
    // The bound itself, one short of it, and one past it: an alarm already AT the ceiling, one
    // with a free slot, and one with room to spare.
    let full = alarm(&router, "ceiling-full", &filled(MAX_TAGS)).await;
    let nearly = alarm(&router, "ceiling-nearly", &filled(MAX_TAGS - 1)).await;
    let roomy = alarm(&router, "ceiling-roomy", &filled(1)).await;
    for (case, arn, want) in [
        ("an alarm at the ceiling", &full, MAX_TAGS),
        ("an alarm one tag short of it", &nearly, MAX_TAGS - 1),
        ("an alarm with room to spare", &roomy, 1),
    ] {
        let held = cw_tags(&router, arn).await;
        assert_eq!(
            held.len(),
            want,
            "setup {case:?}: expected CloudWatch to hold {want} tags for {arn}, got {}",
            held.len()
        );
    }

    // One batch over all three: only the full alarm would pass the ceiling, so only it is
    // refused — the alarm that reaches exactly the bound is written.
    let case = "a new key across three alarms";
    let overflow = ("overflow", "yes");
    let arns = vec![full.clone(), nearly.clone(), roomy.clone()];
    let body = batch(&router, case, "TagResources", &arns, overflow).await;
    only_refused(case, &body, &[(full.as_str(), BAD_VALUE)]);

    let held = cw_tags(&router, &full).await;
    assert_eq!(
        held.len(),
        MAX_TAGS,
        "case {case:?}: a refused resource keeps exactly the tags it had, got {} for {full}",
        held.len()
    );
    assert!(
        !held.contains_key(overflow.0),
        "case {case:?}: the refused key must never appear on {full}, got {held:?}"
    );
    for (row, arn, want) in [
        ("the alarm that reaches the bound exactly", &nearly, MAX_TAGS),
        ("the alarm with room to spare", &roomy, 2),
    ] {
        let held = cw_tags(&router, arn).await;
        assert_eq!(
            held.get(overflow.0).map(String::as_str),
            Some(overflow.1),
            "case {case:?} / {row}: expected {arn} to hold the written pair, got {held:?}"
        );
        assert_eq!(
            held.len(),
            want,
            "case {case:?} / {row}: expected {want} tags on {arn}, got {}",
            held.len()
        );
    }

    // REPLACING the value of a key the full alarm already holds raises its count by nothing,
    // so the same alarm is written rather than refused.
    let case = "a key the full alarm already holds";
    let body = batch(
        &router,
        case,
        "TagResources",
        std::slice::from_ref(&full),
        (BASELINE.0, "replaced"),
    )
    .await;
    only_refused(case, &body, &[]);
    let held = cw_tags(&router, &full).await;
    assert_eq!(
        held.get(BASELINE.0).map(String::as_str),
        Some("replaced"),
        "case {case:?}: expected the overwritten value on {full}, got {held:?}"
    );
    assert_eq!(
        held.len(),
        MAX_TAGS,
        "case {case:?}: an overwrite adds no tag, got {} on {full}",
        held.len()
    );
}

/// RULE: there is ONE tag set per resource — the hosting service's own — so a tag this API
/// writes onto an alarm is the tag CloudWatch's `ListTagsForResource` reports, the tag an
/// alarm was CREATED with is what `GetResources` discovers, and a key removed here is gone
/// from both.
#[tokio::test]
async fn an_alarms_tags_are_one_set_whichever_api_reads_them() {
    let router = emulator();
    let arn = alarm(
        &router,
        "one-tag-set",
        &[(BASELINE.0.to_string(), BASELINE.1.to_string())],
    )
    .await;

    // The create's own tag is already discoverable through this API: the projection is that
    // service's records rather than a second copy.
    let page = resources_for(&router, &arn).await;
    assert_eq!(
        page_tags(&page, &arn),
        expected(&[BASELINE]),
        "case the create-time tag: expected GetResources to report it for {arn}, got {page}"
    );

    let case = "a write through this API";
    let body = batch(
        &router,
        case,
        "TagResources",
        std::slice::from_ref(&arn),
        WRITTEN,
    )
    .await;
    only_refused(case, &body, &[]);
    let held = cw_tags(&router, &arn).await;
    assert_eq!(
        held,
        expected(&[BASELINE, WRITTEN]),
        "case {case:?}: expected CloudWatch's own reader to report the written pair for {arn}, \
         got {held:?}"
    );
    let page = resources_for(&router, &arn).await;
    assert_eq!(
        page_tags(&page, &arn),
        expected(&[BASELINE, WRITTEN]),
        "case {case:?}: expected GetResources to report the same set for {arn}, got {page}"
    );

    let case = "a removal through this API";
    let body = batch(
        &router,
        case,
        "UntagResources",
        std::slice::from_ref(&arn),
        WRITTEN,
    )
    .await;
    only_refused(case, &body, &[]);
    let held = cw_tags(&router, &arn).await;
    assert_eq!(
        held,
        expected(&[BASELINE]),
        "case {case:?}: expected the key to be gone from CloudWatch's own set for {arn}, got \
         {held:?}"
    );
}
