// SPDX-License-Identifier: CC0-1.0

//! One versioned `FrameworkId`, however an assessment came into being.
//!
//! An assessment of this catalog exists for one of two reasons: a caller started it
//! (`StartAssessment`) or applying a succeeded change set produced it. Both report the
//! framework they were performed against as the versioned `frameworkId@version` value
//! `DescribeAssessmentResponse$FrameworkId` states, so the two surfaces must spell the
//! same framework the same way — this suite drives one assessment of each kind, through
//! the router, and pins that the value every surface reports is identical and in the
//! published form.
//!
//! Every assertion goes over HTTP: routing, deserialization, the handler, the persisted
//! state and serialization — the same path a client takes. Nothing seeds the store.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The catalog every operation's `Catalog` member documents as its fixed value.
const CATALOG: &str = "AWSMarketplace";

/// A SigV4 credential scope naming this service's signing name (`aws-marketplace`), which
/// is what routes a request here.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/aws-marketplace/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The frameworks this catalog assesses against, each with the entity type whose delivery
/// options it evaluates.
///
/// Spelled out here rather than imported from the crate, so a framework the service
/// invents fails this test instead of following it. The ids are the ones the model's own
/// union members give (`smithy_query(query="shape",
/// shape="FrameworkSummary,FrameworkFilters")`: `AMISecurityFilters` /
/// `AMISecuritySummary` -> `AMISecurity`, `ContainerSecurityFilters` /
/// `ContainerSecuritySummary` -> `ContainerSecurity`).
const PUBLISHED_FRAMEWORKS: &[(&str, &str)] = &[
    ("AMISecurity", "AmiProduct"),
    ("ContainerSecurity", "ContainerProduct"),
];

/// The framework version an assessment of this catalog reports:
/// `smithy_query(query="doc", shape="DescribeAssessmentResponse", member="FrameworkId")`
/// gives the versioned form and its example — "frameworkId@version (for example,
/// AMISecurity@1.0)".
const EVALUATED_VERSION: &str = "1.0";

/// How long a poll waits for a condition the clock owes before giving up: far longer than
/// any span this service schedules, so a loaded host waits rather than failing.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll sleeps between looks.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The string at `pointer`, or the empty string.
    fn text(&self, pointer: &str) -> String {
        self.body
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The array at `pointer`, or an empty one when the member is absent.
    fn list(&self, pointer: &str) -> Vec<Value> {
        self.body
            .pointer(pointer)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }
}

async fn call(router: &MultiServiceRouter, uri: &str, body: Value) -> Answer {
    let request = ::http::Request::builder()
        .method("POST")
        .uri(uri)
        .header("host", "catalog.marketplace.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_EU_WEST_1)
        .header("content-type", "application/json")
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "POST {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// The details of a change that submits one delivery option of a product of
/// `entity_type`, carrying everything that framework's controls read.
fn submitted_version(entity_type: &str) -> Value {
    let option = match entity_type {
        "ContainerProduct" => json!({
            "Details": {
                "EcrDeliveryOptionDetails": {
                    "ContainerImages": [
                        "123456789012.dkr.ecr.eu-west-1.amazonaws.com/product@sha256:0123456789abcdef"
                    ],
                    "UsageInstructions": "helm install product ./chart",
                }
            }
        }),
        _ => json!({
            "Details": {
                "AmiDeliveryOptionDetails": {
                    "AmiSource": {
                        "AmiId": "ami-0abcdef1234567890",
                        "AccessRoleArn": "arn:aws:iam::123456789012:role/MarketplaceScan",
                        "UserName": "ec2-user",
                    },
                    "SecurityGroups": [{
                        "IpProtocol": "tcp",
                        "IpRanges": ["10.0.0.0/16"],
                        "FromPort": 22,
                        "ToPort": 22,
                    }],
                    "UsageInstructions": "Connect over SSH and run /opt/product/start.",
                }
            }
        }),
    };
    json!({
        "Version": {"VersionTitle": "1.0", "ReleaseNotes": "first release"},
        "DeliveryOptions": [option],
    })
}

/// A change set that creates one product of `entity_type` by submitting a delivery
/// option, waited for until it has succeeded: its id and the id of the entity it created.
///
/// Applying it is the second way an assessment comes into being — the change set's own
/// evaluation of the option it submitted.
async fn applied_change_set(router: &MultiServiceRouter, entity_type: &str) -> (String, String) {
    let started = call(
        router,
        "/StartChangeSet",
        json!({
            "Catalog": CATALOG,
            "ChangeSet": [{
                "ChangeType": "AddDeliveryOptions",
                "Entity": {"Type": format!("{entity_type}@1.0")},
                "DetailsDocument": submitted_version(entity_type),
            }],
        }),
    )
    .await;
    assert_eq!(
        started.status, 200,
        "case {entity_type:?}: the fixture's change set must be accepted, got {} with {:?}",
        started.status, started.body
    );
    let change_set_id = started.text("/ChangeSetId");

    // The change set is asynchronous, so the fixture waits for the CONDITION it needs —
    // the change set having succeeded, which is what makes its entity exist and its
    // assessment recorded.
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let listed = call(
            router,
            "/ListChangeSets",
            json!({"Catalog": CATALOG, "MaxResults": 20}),
        )
        .await;
        let summary = listed
            .list("/ChangeSetSummaryList")
            .into_iter()
            .find(|item| item["ChangeSetId"].as_str() == Some(change_set_id.as_str()))
            .unwrap_or_else(|| {
                panic!(
                    "case {entity_type:?}: the fixture's change set {change_set_id} must be \
                     listed, got {:?}",
                    listed.body
                )
            });
        let status = summary["Status"].as_str().unwrap_or_default().to_string();
        if status == "SUCCEEDED" {
            let entity_id = summary["EntityIdList"]
                .as_array()
                .and_then(|ids| ids.first())
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            assert!(
                !entity_id.is_empty(),
                "case {entity_type:?}: the succeeded change set must name the entity it \
                 created, got {summary:?}"
            );
            return (change_set_id, entity_id);
        }
        assert!(
            status != "FAILED" && Instant::now() < deadline,
            "case {entity_type:?}: the fixture's change set must succeed, got {status:?} \
             with {summary:?}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// The `FrameworkId` the summary of the assessment `assessment_id` reports, selected out
/// of the assessments `filter` names.
async fn summary_framework_id(
    router: &MultiServiceRouter,
    filter: Value,
    assessment_id: &str,
) -> String {
    let listed = call(
        router,
        "/ListAssessments",
        json!({"Catalog": CATALOG, "MaxResults": 100, "AssessmentTargetFilter": filter}),
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "listing the assessments of {filter:?} must answer 200, got {} with {:?}",
        listed.status, listed.body
    );
    let summary = listed
        .list("/AssessmentSummaryList")
        .into_iter()
        .find(|summary| summary["AssessmentId"].as_str() == Some(assessment_id))
        .unwrap_or_else(|| {
            panic!(
                "the assessment {assessment_id} must be listed under {filter:?}, got {:?}",
                listed.body
            )
        });
    summary["FrameworkId"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The `FrameworkId` `DescribeAssessment` reports for `assessment_id`.
async fn described_framework_id(router: &MultiServiceRouter, assessment_id: &str) -> String {
    let described = call(
        router,
        "/DescribeAssessment",
        json!({"Catalog": CATALOG, "AssessmentIdentifier": assessment_id}),
    )
    .await;
    assert_eq!(
        described.status, 200,
        "describing the assessment {assessment_id} must answer 200, got {} with {:?}",
        described.status, described.body
    );
    described.text("/FrameworkId")
}

/// Every assessment of one framework reports one versioned `FrameworkId`, whether a
/// caller started it or applying a change set produced it, and whether it is read through
/// `DescribeAssessment` or a `ListAssessments` summary.
///
/// The rows differ along which published framework — and so which product type, which
/// controls and which framework summary member — is assessed.
#[tokio::test]
async fn every_assessment_of_a_framework_reports_one_versioned_framework_id() {
    let router = emulator();

    for (framework, entity_type) in PUBLISHED_FRAMEWORKS {
        let case = format!("{framework} over a {entity_type}");
        let expected = format!("{framework}@{EVALUATED_VERSION}");

        // The assessment applying a change set produced.
        let (change_set_id, entity_id) = applied_change_set(&router, entity_type).await;
        let produced = call(
            &router,
            "/ListAssessments",
            json!({
                "Catalog": CATALOG,
                "MaxResults": 100,
                "AssessmentTargetFilter": {"ChangeSetId": change_set_id.clone()},
            }),
        )
        .await;
        let produced_summaries = produced.list("/AssessmentSummaryList");
        assert_eq!(
            produced_summaries.len(),
            1,
            "case {case:?}: one submitted delivery option is one assessment, got {:?}",
            produced.body
        );
        let produced_id = produced_summaries[0]["AssessmentId"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        // The assessment a caller started, of the very same entity.
        let started = call(
            &router,
            "/StartAssessment",
            json!({
                "Catalog": CATALOG,
                "EntityId": entity_id.clone(),
                "FrameworkId": framework,
            }),
        )
        .await;
        assert_eq!(
            started.status, 200,
            "case {case:?}: a start against the framework this catalog evaluates must be \
             served, got {} with {:?}",
            started.status, started.body
        );
        let started_id = started.text("/AssessmentId");
        assert_ne!(
            started_id, produced_id,
            "case {case:?}: the started assessment must be its own record, not the one \
             the change set produced"
        );

        // Every surface of both assessments reports the one published form.
        let reported: Vec<(String, String)> = vec![
            (
                "DescribeAssessment of the change set's assessment".to_string(),
                described_framework_id(&router, &produced_id).await,
            ),
            (
                "ListAssessments summary of the change set's assessment".to_string(),
                summary_framework_id(
                    &router,
                    json!({"ChangeSetId": change_set_id}),
                    &produced_id,
                )
                .await,
            ),
            (
                "DescribeAssessment of the started assessment".to_string(),
                described_framework_id(&router, &started_id).await,
            ),
            (
                "ListAssessments summary of the started assessment".to_string(),
                summary_framework_id(&router, json!({"EntityId": entity_id}), &started_id).await,
            ),
        ];
        for (surface, actual) in &reported {
            assert_eq!(
                *actual, expected,
                "case {case:?}: {surface} must report the published frameworkId@version \
                 form, expected {expected:?}, got {actual:?}"
            );
            // The value reads back into the framework it names: one separator, the
            // framework before it, a version run after it.
            assert_eq!(
                actual.split_once('@'),
                Some((*framework, EVALUATED_VERSION)),
                "case {case:?}: {surface} must report the framework at its version, got \
                 {actual:?}"
            );
        }
    }
}
