// SPDX-License-Identifier: CC0-1.0

//! WHICH metrics a refusal of a performance constraint's `Metric` lists.
//!
//! RULE: the value set a refusal of a value outside `AIRecommendationMetric` lists is the set
//! of metrics THAT constraint could have named, not every member the model declares. The
//! gating is the model's own
//! (`smithy_query(query="doc",shape="AIRecommendationConstraint",member="Metric")`: "You can
//! use the last three [request-latency-ms, requests-per-second, cost-per-million-tokens] where
//! numeric performance targets are enabled, and you must set a `Target` on them", and
//! `…,member="Target"`: "A `Target` on `throughput` or `cost` is rejected there", "Numeric
//! targets can't be combined with `AdapterSource` (LoRA adapters) yet"), so:
//!
//! * a constraint carrying NO `Target` ranks by its metric and admits `ttft-ms`, `throughput`
//!   and `cost`;
//! * a constraint carrying a `Target`, on a job with no `AdapterSource`, is a numeric
//!   performance target and admits `ttft-ms`, `request-latency-ms`, `requests-per-second` and
//!   `cost-per-million-tokens`;
//! * on a job carrying `AdapterSource` no numeric target is supported at all, so a constraint
//!   there admits the ranking metrics whether or not it carries a `Target`.
//!
//! The rows span what the rule generalises over: whether the constraint carries a `Target`,
//! whether the job carries an `AdapterSource`, and WHERE in the constraint list the refused
//! value sits — because the admissible set is a property of that one constraint and of the
//! job, and of nothing else about the request.
//!
//! The source of the catalogue the sets are drawn from:
//! `smithy_query(query="shape",shape="AIRecommendationMetric")` = [ttft-ms, throughput, cost,
//! request-latency-ms, requests-per-second, cost-per-million-tokens].
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router assembles.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, Emulator, ACCOUNT};

/// The value every row sends at the refused `Metric`: text no member of the enum carries.
const REFUSED_METRIC: &str = "invalid-metric";

/// The metrics a constraint that ranks the recommendations admits.
const RANKING_METRICS: [&str; 3] = ["ttft-ms", "throughput", "cost"];

/// The metrics a numeric performance target admits.
const TARGET_METRICS: [&str; 4] = [
    "ttft-ms",
    "request-latency-ms",
    "requests-per-second",
    "cost-per-million-tokens",
];

/// A `RoleArn` matching the member's modelled pattern.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/SageMakerRecommendationRole";

/// One LoRA adapter, as `AIAdapterSource` carries them.
fn adapter_source() -> Value {
    json!({
        "ModelPackageArns": [{
            "AdapterId": "adapter-0",
            "ModelPackageArn": format!(
                "arn:aws:sagemaker:us-east-1:{ACCOUNT}:model-package/adapters/0"
            ),
        }],
    })
}

/// A `CreateAIRecommendationJob` body carrying `constraints`, and an `AdapterSource` when the
/// row asks for one. Every required member is present, so the only thing wrong with the
/// request is the metric one constraint names.
fn create_body(name: &str, constraints: Value, with_adapter_source: bool) -> Value {
    let mut body = json!({
        "AIRecommendationJobName": name,
        "AIWorkloadConfigIdentifier": "rec-metric-set-config",
        "RoleArn": ROLE_ARN,
        "ModelSource": { "S3": { "S3Uri": "s3://bucket/models/llama/" } },
        "OutputConfig": { "S3OutputLocation": "s3://bucket/recommendations/" },
        "PerformanceTarget": { "Constraints": constraints },
    });
    if with_adapter_source {
        body["AdapterSource"] = adapter_source();
    }
    body
}

/// One row: the constraints the request carries, the 1-based position of the refused one and
/// the metrics the refusal has to list.
struct Row {
    case: &'static str,
    constraints: Value,
    with_adapter_source: bool,
    /// The position the clause names, as the validating walk numbers a list's elements.
    position: usize,
    admissible: &'static [&'static str],
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one constraint that ranks, carrying no Target",
            constraints: json!([{ "Metric": REFUSED_METRIC }]),
            with_adapter_source: false,
            position: 1,
            admissible: &RANKING_METRICS,
        },
        Row {
            case: "a ranking constraint after one the enum admits",
            constraints: json!([{ "Metric": "ttft-ms" }, { "Metric": REFUSED_METRIC }]),
            with_adapter_source: false,
            position: 2,
            admissible: &RANKING_METRICS,
        },
        Row {
            case: "a constraint carrying a numeric Target",
            constraints: json!([{ "Metric": REFUSED_METRIC, "Stat": "p50", "Target": 300.0 }]),
            with_adapter_source: false,
            position: 1,
            admissible: &TARGET_METRICS,
        },
        Row {
            case: "a constraint carrying a Target, after one that ranks",
            constraints: json!([
                { "Metric": "ttft-ms" },
                { "Metric": REFUSED_METRIC, "Stat": "p90", "Target": 250.0 },
            ]),
            with_adapter_source: false,
            position: 2,
            admissible: &TARGET_METRICS,
        },
        Row {
            case: "a constraint carrying a Target on a job with LoRA adapters",
            constraints: json!([{ "Metric": REFUSED_METRIC, "Stat": "p50", "Target": 300.0 }]),
            with_adapter_source: true,
            position: 1,
            admissible: &RANKING_METRICS,
        },
        Row {
            case: "a constraint that ranks on a job with LoRA adapters",
            constraints: json!([{ "Metric": REFUSED_METRIC }]),
            with_adapter_source: true,
            position: 1,
            admissible: &RANKING_METRICS,
        },
    ]
}

/// The opening of the requirement half of the clause, as the framework words that class.
const VALUE_SET_OPENING: &str = "Member must satisfy enum value set: [";

/// The metrics `stated` lists, in the order it listed them.
fn listed_metrics(case: &str, stated: &str) -> Vec<String> {
    let (_, tail) = stated
        .split_once(VALUE_SET_OPENING)
        .unwrap_or_else(|| panic!("case {case:?}: expected a listed value set, got {stated:?}"));
    tail.trim_end_matches(']')
        .split(", ")
        .map(str::to_owned)
        .collect()
}

#[tokio::test]
async fn a_refused_metric_lists_the_metrics_its_constraint_could_have_named() {
    let emulator = Emulator::new();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let body = create_body(
            &format!("metric-set-{index}"),
            row.constraints,
            row.with_adapter_source,
        );
        let (status, answered) = emulator.call("CreateAIRecommendationJob", &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {answered}"
        );

        let stated = message(&answered);
        let position = row.position;
        let opening = format!(
            "1 validation error detected: Value '{REFUSED_METRIC}' at \
             'performanceTarget.constraints.{position}.member.metric' failed to satisfy \
             constraint: {VALUE_SET_OPENING}"
        );
        assert!(
            stated.starts_with(&opening),
            "case {case:?}: expected the clause to open {opening:?}, got {stated:?}"
        );

        let mut listed = listed_metrics(case, &stated);
        let mut expected: Vec<String> = row.admissible.iter().map(|m| (*m).to_owned()).collect();
        listed.sort();
        expected.sort();
        assert_eq!(
            listed, expected,
            "case {case:?}: expected the refusal to list {expected:?}, got {listed:?} in \
             {stated:?}"
        );
    }
}

/// RULE, stated as the WORDING the recorded refusal of a ranking constraint carries: the whole
/// sentence, the three metrics such a constraint admits included, in the order this service
/// lists an enum's values.
#[tokio::test]
async fn a_ranking_constraint_states_the_recorded_sentence() {
    let emulator = Emulator::new();

    let body = create_body(
        "metric-set-wording",
        json!([{ "Metric": "ttft-ms" }, { "Metric": REFUSED_METRIC }]),
        false,
    );
    let (status, answered) = emulator.call("CreateAIRecommendationJob", &body).await;
    assert_eq!(
        status, 400,
        "expected HTTP 400 for a metric outside the enum, got {status}: {answered}"
    );
    assert_eq!(
        message(&answered),
        "1 validation error detected: Value 'invalid-metric' at \
         'performanceTarget.constraints.2.member.metric' failed to satisfy constraint: \
         Member must satisfy enum value set: [ttft-ms, throughput, cost]",
        "expected the sentence a ranking constraint's refusal carries, got {answered}"
    );
}
