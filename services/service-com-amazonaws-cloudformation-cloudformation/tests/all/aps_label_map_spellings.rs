// SPDX-License-Identifier: CC0-1.0

//! A declared collection of caller-chosen key/value pairs reaches the MAP member the owning API
//! takes it as, whichever of the two spellings a template writes it in.
//!
//! The rule under test: **a template property whose API member is a map keyed by the caller's own
//! names is read from either spelling CloudFormation publishes such a property in — the
//! `[{Key, Value}]` LIST or the key-to-value OBJECT — and mapped onto that map, never forwarded
//! as the list it was written as.** It is the rule a resource's `Tags` property has always
//! followed; the two caller-keyed maps of the Amazon Managed Service for Prometheus types follow
//! it too: an anomaly detector's metric `Labels` and the `LabelSet` of a workspace's
//! per-label-set limits.
//!
//! The rows of the detector table differ along what the rule generalises over: which spelling the
//! declaration uses, how many pairs it states, whether a value is written as a number literal
//! rather than as text, whether a key is stated twice, and whether the property is stated at all.
//! Every row is deployed in ONE stack, so the table costs one workspace and one span per
//! dependency level rather than one deployment per row, and every pair is read back through
//! Amazon Managed Service for Prometheus' own wire — a record CloudFormation keeps is not the
//! provisioning.
//!
//! Every wait here polls the condition the harness's own waiter polls; nothing sleeps for a span
//! or asserts how long a step took.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::aps_provisioning::{amp_get, workspace_id_of};
use crate::harness::{call, member, router, settled_stack, stack_event_reasons, REGION};
use crate::stack_lifecycle::output_value;

/// The two types this suite declares.
const WORKSPACE: &str = "AWS::APS::Workspace";
const ANOMALY_DETECTOR: &str = "AWS::APS::AnomalyDetector";

/// The terminal status the deploy must reach.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The query every detector of this suite evaluates: a Random Cut Forest query wrapped by one of
/// the supported PromQL aggregation operators (`RandomCutForestConfiguration$query`).
const QUERY: &str = "max(rate(checkout_latency_seconds_sum[5m]))";

/// One row of the detector table: the logical id and alias the detector is declared under, the
/// `Labels` property as the template writes it, and the label map that service must hold.
struct Row {
    case: &'static str,
    logical: &'static str,
    labels: Option<Value>,
    held: &'static [(&'static str, &'static str)],
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the [{Key, Value}] list form stating one label",
            logical: "DetectorListOne",
            labels: Some(json!([{"Key": "tier", "Value": "checkout"}])),
            held: &[("tier", "checkout")],
        },
        Row {
            case: "the list form stating several labels",
            logical: "DetectorListMany",
            labels: Some(json!([
                {"Key": "tier", "Value": "checkout"},
                {"Key": "shard", "Value": "a"},
            ])),
            held: &[("shard", "a"), ("tier", "checkout")],
        },
        Row {
            case: "the list form stating a value as a number literal",
            logical: "DetectorListNumber",
            // "All property values in a template are strings", and a label value is text on the
            // wire that takes one, so a literal reaches the member as the text it spells.
            labels: Some(json!([{"Key": "shard", "Value": 7}])),
            held: &[("shard", "7")],
        },
        Row {
            case: "a key the list form states twice",
            logical: "DetectorListRepeated",
            // A map cannot hold one key twice, so the later value is the one that stands.
            labels: Some(json!([
                {"Key": "tier", "Value": "one"},
                {"Key": "tier", "Value": "two"},
            ])),
            held: &[("tier", "two")],
        },
        Row {
            case: "the key-to-value object form",
            logical: "DetectorMap",
            labels: Some(json!({"severity": "high"})),
            held: &[("severity", "high")],
        },
        Row {
            case: "a declaration stating no label at all",
            logical: "DetectorNoLabels",
            labels: None,
            held: &[],
        },
    ]
}

/// One detector declaration: the workspace by `Fn::GetAtt Arn`, the alias, the interval, the
/// Random Cut Forest configuration with both near-expected thresholds, the missing-data action
/// and the tags — with this row's `Labels` spelling.
fn detector(row: &Row) -> Value {
    let mut properties = json!({
        "Workspace": {"Fn::GetAtt": ["Workspace", "Arn"]},
        "Alias": row.logical,
        "EvaluationIntervalInSeconds": 300,
        "Configuration": {
            "RandomCutForest": {
                "Query": QUERY,
                "ShingleSize": 12,
                "SampleSize": 512,
                "IgnoreNearExpectedFromAbove": {"Amount": 2.5},
                "IgnoreNearExpectedFromBelow": {"Ratio": 0.25},
            }
        },
        "MissingDataAction": {"Skip": true},
        "Tags": [{"Key": "suite", "Value": row.logical}],
    });
    if let Some(labels) = &row.labels {
        properties
            .as_object_mut()
            .expect("a property document")
            .insert("Labels".to_string(), labels.clone());
    }
    json!({"Type": ANOMALY_DETECTOR, "Properties": properties})
}

/// The template: one workspace — whose own per-label-set limits state a `LabelSet` in each
/// spelling — and one detector per row of the table, each publishing its identity as an output.
fn template() -> String {
    let mut resources = json!({
        "Workspace": {
            "Type": WORKSPACE,
            "Properties": {
                "Alias": "metrics-labels",
                "WorkspaceConfiguration": {
                    "LimitsPerLabelSet": [
                        {
                            "LabelSet": [{"Key": "team", "Value": "checkout"}],
                            "Limits": {"MaxSeries": 100000},
                        },
                        {
                            "LabelSet": {"env": "prod"},
                            "Limits": {"MaxSeries": 50000},
                        },
                    ]
                },
            }
        }
    });
    let mut outputs = json!({
        "WorkspaceArn": {"Value": {"Fn::GetAtt": ["Workspace", "Arn"]}},
    });
    {
        let resources = resources.as_object_mut().expect("a resource document");
        let outputs = outputs.as_object_mut().expect("an output document");
        for row in rows() {
            resources.insert(row.logical.to_string(), detector(&row));
            outputs.insert(
                row.logical.to_string(),
                json!({"Value": {"Ref": row.logical}}),
            );
        }
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": resources,
        "Outputs": outputs,
    })
    .to_string()
}

/// The labels one detector holds, beside the whole record, read back through that service's own
/// `DescribeAnomalyDetector`.
async fn held_labels(
    router: &MultiServiceRouter,
    case: &str,
    workspace_id: &str,
    detector_arn: &str,
) -> (BTreeMap<String, String>, Value) {
    let detector_id = detector_arn
        .rsplit_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: {detector_arn:?} is no detector ARN"))
        .1;
    let (status, reported) = amp_get(
        router,
        &format!("/workspaces/{workspace_id}/anomalydetectors/{detector_id}"),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the detector {detector_id:?} to resolve, got {status} with \
         {reported}"
    );
    let detector = reported
        .get("anomalyDetector")
        .unwrap_or_else(|| panic!("case {case:?}: no anomalyDetector in {reported}"))
        .clone();
    let labels = detector
        .get("labels")
        .and_then(Value::as_object)
        .map(reported_pairs)
        .unwrap_or_default();
    (labels, detector)
}

/// One map that service reports as the ordered pairs a case compares.
fn reported_pairs(reported: &serde_json::Map<String, Value>) -> BTreeMap<String, String> {
    reported
        .iter()
        .map(|(key, value)| {
            (
                key.clone(),
                value.as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_declared_label_map_reaches_the_member_in_either_spelling() {
    let router = router();
    let stack = "aps-detector-label-spellings";
    let (status, body) = call(
        &router,
        "CreateStack",
        &[
            member("StackName", stack),
            member("TemplateBody", &template()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from CreateStack, got {status} with body {body}"
    );

    let body = settled_stack("the label spellings", &router, REGION, stack).await;
    let reasons = stack_event_reasons(&router, REGION, stack).await;
    assert!(
        body.contains(CREATE_COMPLETE),
        "case \"every label spelling\": expected the create to complete, got {body} with \
         {reasons:?}"
    );
    let workspace_arn = output_value(&body, "WorkspaceArn")
        .unwrap_or_else(|| panic!("no WorkspaceArn output in {body}"));
    let workspace_id = workspace_id_of(&workspace_arn);

    for row in rows() {
        let case = row.case;
        let published = output_value(&body, row.logical)
            .unwrap_or_else(|| panic!("case {case:?}: no {} output in {body}", row.logical));
        let (labels, detector) = held_labels(&router, case, &workspace_id, &published).await;
        let expected: BTreeMap<String, String> = row
            .held
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        assert_eq!(
            labels, expected,
            "case {case:?}: expected the declared labels to be the ones the detector carries, \
             got {detector}"
        );

        // The rest of the declaration reaches the members the owning model types them as, so the
        // detector the stack reports created really evaluates the query it declared.
        let forest = detector
            .get("configuration")
            .and_then(|configuration| configuration.get("randomCutForest"))
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            forest.get("query").and_then(Value::as_str),
            Some(QUERY),
            "case {case:?}: expected the declared query to be the one the detector evaluates, \
             got {detector}"
        );
        assert_eq!(
            (
                forest.get("shingleSize").and_then(Value::as_i64),
                forest.get("sampleSize").and_then(Value::as_i64),
            ),
            (Some(12), Some(512)),
            "case {case:?}: expected the declared window sizes, got {detector}"
        );
        assert_eq!(
            (
                forest
                    .get("ignoreNearExpectedFromAbove")
                    .and_then(|above| above.get("amount"))
                    .and_then(Value::as_f64),
                forest
                    .get("ignoreNearExpectedFromBelow")
                    .and_then(|below| below.get("ratio"))
                    .and_then(Value::as_f64),
            ),
            (Some(2.5), Some(0.25)),
            "case {case:?}: expected both declared near-expected thresholds, got {detector}"
        );
        assert_eq!(
            detector
                .get("missingDataAction")
                .and_then(|action| action.get("skip"))
                .and_then(Value::as_bool),
            Some(true),
            "case {case:?}: expected the declared missing-data action, got {detector}"
        );
        assert_eq!(
            detector
                .get("evaluationIntervalInSeconds")
                .and_then(Value::as_i64),
            Some(300),
            "case {case:?}: expected the declared interval, got {detector}"
        );
    }

    // The same rule over the OTHER caller-keyed map of this family: the label set each
    // per-label-set limit of the workspace is enforced on, declared in both spellings.
    let (status, reported) =
        amp_get(&router, &format!("/workspaces/{workspace_id}/configuration")).await;
    assert_eq!(
        status, 200,
        "case \"a workspace's per-label-set limits\": expected the configuration to resolve, got \
         {status} with {reported}"
    );
    let held: Vec<(BTreeMap<String, String>, i64)> = reported
        .get("workspaceConfiguration")
        .and_then(|configuration| configuration.get("limitsPerLabelSet"))
        .and_then(Value::as_array)
        .map(|limits| {
            limits
                .iter()
                .map(|limit| {
                    let label_set = limit
                        .get("labelSet")
                        .and_then(Value::as_object)
                        .map(reported_pairs)
                        .unwrap_or_default();
                    let max_series = limit
                        .get("limits")
                        .and_then(|limits| limits.get("maxSeries"))
                        .and_then(Value::as_i64)
                        .unwrap_or_default();
                    (label_set, max_series)
                })
                .collect()
        })
        .unwrap_or_default();
    let expected: Vec<(BTreeMap<String, String>, i64)> = vec![
        (
            [("team".to_string(), "checkout".to_string())]
                .into_iter()
                .collect(),
            100_000,
        ),
        (
            [("env".to_string(), "prod".to_string())]
                .into_iter()
                .collect(),
            50_000,
        ),
    ];
    assert_eq!(
        held, expected,
        "case \"a workspace's per-label-set limits\": expected both declared label sets to be \
         enforced, got {reported}"
    );
}
