// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `ListInferenceRecommendationsJobSteps`: the SUBTASKS of an
//! Inference Recommender job.
//!
//! RULE — "Returns a list of the subtasks for an Inference Recommender job. The supported
//! subtasks are benchmarks, which evaluate the performance of your model on different instance
//! types", so a job this account holds reports one `BENCHMARK` step per endpoint its own run put
//! under test, each carrying the job's name, the status that benchmark is in and the details the
//! benchmark recorded (the metrics its invocations measured, the endpoint and production variant
//! the traffic went to, and the instants the run was between), filtered by `Status` and
//! `StepType` and paginated by `MaxResults`/`NextToken`; a job name this account holds none of is
//! refused with the modelled `ResourceNotFound`.
//!
//! The rows span what the rule generalises over: how many subtasks the job's run performed (one,
//! several, the ceiling on how many tests one job performs and one past it), which filter the
//! request carries, how large a page it asks for, the shape of a job name that names no job, and
//! — in the suite's last test, over the emulator's own Amazon S3 and IAM — whether the endpoint
//! under test was one the CALLER already held or one the job deployed for a test of its own.
//!
//! Every wait is a poll for the CONDITION, never a fixed sleep.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};
use crate::inference_recommendation_endpoint_benchmark::given_served_endpoint;
use crate::managed_job_orchestration::{ended, TERMINAL_RECOMMENDATION_STATUSES};
use crate::training_job_execution::{Emulator as ServingEmulator, BUCKET};

/// A `RoleArn` matching the modelled pattern
/// `^arn:aws[a-z\-]*:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/SageMakerRecommenderRole";

/// The model every job of the first tests benchmarks. Its container declares no model data, so
/// the model it serves is the container IMAGE's own: the tests are planned and their endpoints are
/// put under test, and each benchmark MEASURES nothing — which is exactly the subtask shape the
/// first tests assert over.
const MODEL: &str = "steps-model";

/// How many endpoints one job of this emulator benchmarks, whatever its request asks for
/// (`state::MAX_BENCHMARKED_CONFIGURATIONS`).
const MAX_TESTS: usize = service_com_amazonaws_sagemaker_sagemaker::state::MAX_BENCHMARKED_CONFIGURATIONS;

/// The `RecommendationStepType` member every subtask of a recommendation job carries
/// (`smithy_query(query="shape",shape="RecommendationStepType")`: `BENCHMARK` is its only one).
const BENCHMARK: &str = "BENCHMARK";

/// Register the model every job below names as the model under test.
async fn given_model(emulator: &Emulator) {
    emulator
        .ok(
            "CreateModel",
            &json!({
                "ModelName": MODEL,
                "PrimaryContainer": {
                    "Image": "000000000000.dkr.ecr.us-east-1.amazonaws.com/ranker:1",
                },
                "ExecutionRoleArn": ROLE_ARN,
            }),
        )
        .await;
}

/// Accept a load test of `MODEL` with one endpoint configuration per entry of `instance_types`,
/// and answer the status the job settled in.
async fn given_job(emulator: &Emulator, job: &str, instance_types: &[&str]) -> String {
    let configurations: Vec<Value> = instance_types
        .iter()
        .map(|instance_type| json!({ "InstanceType": instance_type }))
        .collect();
    emulator
        .ok(
            "CreateInferenceRecommendationsJob",
            &json!({
                "JobName": job,
                "JobType": "Advanced",
                "RoleArn": ROLE_ARN,
                "InputConfig": {
                    "ModelName": MODEL,
                    "EndpointConfigurations": configurations,
                },
            }),
        )
        .await;
    // The job's own reader is what settles it, so the status asserted against below is the one
    // a describe reports at the same instant rather than one this suite decided.
    let described = emulator
        .ok(
            "DescribeInferenceRecommendationsJob",
            &json!({ "JobName": job }),
        )
        .await;
    let status = str_field(&described, "Status");
    assert!(
        TERMINAL_RECOMMENDATION_STATUSES.contains(&status.as_str()),
        "job {job:?}: the benchmark reported before the create answered, so the first read \
         reports a settled job, got {described}"
    );
    status
}

/// The `Steps` of `job`, with whatever filters and page size `extra` carries.
async fn steps(emulator: &Emulator, job: &str, extra: &Value) -> (Vec<Value>, Option<String>) {
    let mut body = json!({ "JobName": job });
    for (member, value) in extra.as_object().expect("a JSON object of extra members") {
        body[member] = value.clone();
    }
    let answered = emulator
        .ok("ListInferenceRecommendationsJobSteps", &body)
        .await;
    let listed = answered
        .get("Steps")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("expected a Steps member in {answered}"));
    let next = answered
        .get("NextToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    (listed, next)
}

/// The endpoint one reported subtask ran its benchmark on.
fn step_endpoint(step: &Value) -> String {
    step.pointer("/InferenceBenchmark/EndpointConfiguration/EndpointName")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// THE RULE: a job reports one `BENCHMARK` subtask per endpoint its run put under test, in the
/// order it tested them, each naming the job and carrying that benchmark's own details.
#[tokio::test]
async fn a_job_reports_one_benchmark_subtask_per_endpoint_under_test() {
    // Rows differ along how many tests the job declares: one, several, the emulator's own
    // ceiling on how many endpoints one job benchmarks, and one past it.
    let four = ["ml.m5.large", "ml.c5.xlarge", "ml.g4dn.xlarge", "ml.m5.4xlarge"];
    let five = [
        "ml.m5.large",
        "ml.c5.xlarge",
        "ml.g4dn.xlarge",
        "ml.m5.4xlarge",
        "ml.c6i.2xlarge",
    ];
    let rows: [(&str, &str, &[&str]); 4] = [
        ("one test", "steps-one", &["ml.m5.large"]),
        ("two tests", "steps-two", &["ml.m5.large", "ml.c5.xlarge"]),
        ("the ceiling on tests per job", "steps-ceiling", &four),
        ("one test past the ceiling", "steps-past-ceiling", &five),
    ];

    for (case, job, instance_types) in rows {
        let emulator = Emulator::new();
        given_model(&emulator).await;
        let status = given_job(&emulator, job, instance_types).await;

        let (listed, next) = steps(&emulator, job, &json!({})).await;
        let expected = instance_types.len().min(MAX_TESTS);
        assert_eq!(
            listed.len(),
            expected,
            "case {case:?}: one subtask per endpoint under test, got {listed:?}"
        );
        assert!(
            next.is_none(),
            "case {case:?}: the whole result set fits one page, so no token is handed back, \
             got {next:?}"
        );

        for (test, step) in listed.iter().enumerate() {
            assert_eq!(
                (
                    str_field(step, "StepType"),
                    str_field(step, "JobName"),
                    str_field(step, "Status"),
                ),
                (BENCHMARK.to_string(), job.to_string(), status.clone()),
                "case {case:?}: subtask {test} reports the kind of subtask, the job it belongs \
                 to and the status its benchmark is in, got {step}"
            );
            assert_eq!(
                step_endpoint(step),
                format!("sm-ep-{job}-{:03}", test + 1),
                "case {case:?}: subtask {test} names the endpoint the job deployed for it, \
                 got {step}"
            );
            assert_eq!(
                step.pointer("/InferenceBenchmark/EndpointConfiguration/InstanceType")
                    .and_then(Value::as_str),
                Some(instance_types[test]),
                "case {case:?}: subtask {test} reports the ML compute its test ran on, got {step}"
            );
            assert!(
                step.pointer("/InferenceBenchmark/InvocationStartTime")
                    .is_some(),
                "case {case:?}: subtask {test} reports when its benchmark started, got {step}"
            );
            // This model is the container image's own, so nothing invoked it: the benchmark
            // reports NO metrics rather than numbers no invocation produced.
            assert!(
                step.pointer("/InferenceBenchmark/Metrics").is_none()
                    && step.pointer("/InferenceBenchmark/EndpointMetrics").is_none(),
                "case {case:?}: subtask {test} measured nothing, so it reports no metrics, \
                 got {step}"
            );
        }

        // The two surfaces over one run agree: the job's own reader reports a recommendation
        // for each subtask this listing reports.
        let described = emulator
            .ok(
                "DescribeInferenceRecommendationsJob",
                &json!({ "JobName": job }),
            )
            .await;
        let recommendations = described
            .get("InferenceRecommendations")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or_default();
        assert_eq!(
            recommendations,
            listed.len(),
            "case {case:?}: the job's reader and its subtasks report the same run, got {described}"
        );
    }
}

/// THE RULE's filters and paging: `Status` and `StepType` select the subtasks to return, and
/// `MaxResults`/`NextToken` walk the result set exactly once whatever page size is asked for.
#[tokio::test]
async fn the_subtasks_are_filtered_by_status_and_type_and_walked_by_page() {
    let job = "steps-paged";
    let instance_types = ["ml.m5.large", "ml.c5.xlarge", "ml.g4dn.xlarge"];
    let emulator = Emulator::new();
    given_model(&emulator).await;
    let status = given_job(&emulator, job, &instance_types).await;
    let all: Vec<String> = (1..=instance_types.len())
        .map(|test| format!("sm-ep-{job}-{test:03}"))
        .collect();

    // Rows differ along the filter: none, the status the subtasks are in, each other member of
    // `RecommendationJobStatus` the subtasks are NOT in, and the one `RecommendationStepType`
    // member (smithy_query query=shape shape=RecommendationJobStatus / RecommendationStepType).
    let mut filters: Vec<(String, Value, usize)> = vec![
        ("no filter".to_string(), json!({}), all.len()),
        (
            "the status they are in".to_string(),
            json!({ "Status": status }),
            all.len(),
        ),
        (
            "the one step type".to_string(),
            json!({ "StepType": BENCHMARK }),
            all.len(),
        ),
        (
            "both filters together".to_string(),
            json!({ "Status": status, "StepType": BENCHMARK }),
            all.len(),
        ),
    ];
    for other in [
        "DELETED",
        "DELETING",
        "FAILED",
        "IN_PROGRESS",
        "PENDING",
        "STOPPED",
        "STOPPING",
    ] {
        if other == status {
            continue;
        }
        filters.push((
            format!("a status they are not in: {other}"),
            json!({ "Status": other }),
            0,
        ));
    }

    for (case, filter, expected) in &filters {
        let (listed, next) = steps(&emulator, job, filter).await;
        assert_eq!(
            listed.len(),
            *expected,
            "case {case:?}: the filter selects the subtasks to return, got {listed:?}"
        );
        assert!(
            next.is_none(),
            "case {case:?}: every selected subtask fits one page, got {next:?}"
        );
    }

    // Rows differ along the page size: one subtask at a time, two, exactly the result set, and
    // more than it holds. Each walk visits every subtask once, in the order the run tested them.
    for page_size in [1, 2, 3, 100] {
        let case = format!("pages of {page_size}");
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut request = json!({ "MaxResults": page_size });
            if let Some(resume) = &token {
                request["NextToken"] = json!(resume);
            }
            let (listed, next) = steps(&emulator, job, &request).await;
            assert!(
                !listed.is_empty() && listed.len() <= page_size.min(all.len() as i64) as usize,
                "case {case:?}: a page holds at most what was asked for and never nothing, \
                 got {listed:?}"
            );
            walked.extend(listed.iter().map(step_endpoint));
            match next {
                Some(resume) => token = Some(resume),
                None => break,
            }
            assert!(
                walked.len() <= all.len(),
                "case {case:?}: the walk must terminate, got {walked:?}"
            );
        }
        assert_eq!(
            walked, all,
            "case {case:?}: the walk visits every subtask exactly once, in test order"
        );
    }

    // A token this listing cannot resolve is refused rather than silently restarting the walk.
    let (refused_status, refused) = emulator
        .call(
            "ListInferenceRecommendationsJobSteps",
            &json!({ "JobName": job, "NextToken": "not-a-token" }),
        )
        .await;
    assert_eq!(
        (refused_status, error_code(&refused).as_str()),
        (400, "ValidationException"),
        "an unresolvable token is refused, got {refused_status} with {refused}"
    );
}

/// THE OTHER HALF of the rule: a job name this account holds none of is refused with the
/// modelled `ResourceNotFound`, worded the way a reader of a recommendation job's own records
/// words an absent one — qualified by the account it looked in.
#[tokio::test]
async fn an_unknown_job_is_refused_with_the_modelled_resource_not_found() {
    let emulator = Emulator::new();
    given_model(&emulator).await;
    given_job(&emulator, "steps-held", &["ml.m5.large"]).await;

    // Rows differ along the shape of the name that names no job (`RecommendationJobName` is
    // len 1..64, `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,63}$` — smithy_query
    // operation=ListInferenceRecommendationsJobSteps), the held job asked about in another case
    // included: the name is matched as a whole.
    let longest = format!("j{}", "a".repeat(63));
    let names = [
        "j".to_string(),
        "absent-job".to_string(),
        "Steps-Held".to_string(),
        "steps-held9".to_string(),
        longest,
    ];
    for name in &names {
        let (status, refused) = emulator
            .call(
                "ListInferenceRecommendationsJobSteps",
                &json!({ "JobName": name }),
            )
            .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ResourceNotFound"),
            "case {name}: expected the modelled refusal, got {status} with {refused}"
        );
        assert_eq!(
            message(&refused),
            format!("Inference recommendations job {name} for {ACCOUNT} not found."),
            "case {name}: the refusal names the job the request asked about and the account it \
             was looked for in, got {refused:?}"
        );
    }

    // The job that IS held still reports its subtask, so the refusals above are about the name.
    let (listed, _) = steps(&emulator, "steps-held", &json!({})).await;
    assert_eq!(
        listed.len(),
        1,
        "the held job must still report its subtask, got {listed:?}"
    );
}

/// THE RULE for what a benchmark MEASURED: a subtask reports the metrics its own invocations
/// took, and reports them as the endpoint's own `EndpointMetrics` exactly where the endpoint
/// under test was one the CALLER already held.
///
/// Driven over the emulator's own Amazon S3 and IAM mounted beside SageMaker on ONE shared
/// engine, on the training-run suite's harness, so the model under test is really trained,
/// deployed and invoked.
#[tokio::test]
async fn a_measured_benchmark_reports_the_endpoint_metrics_of_an_endpoint_the_caller_held() {
    let case = "a benchmark that measured something";
    let endpoint = "steps-served";
    let emulator = ServingEmulator::new();
    emulator.given_bucket(BUCKET).await;
    let role_arn = given_served_endpoint(&emulator, endpoint, case).await;

    // Rows: the endpoint under test is one the caller already holds, and one the job deploys
    // for a test of its own over the same model.
    let rows: [(&str, &str, Value, bool); 2] = [
        (
            "an endpoint the caller holds",
            "steps-existing",
            json!({ "Endpoints": [{ "EndpointName": endpoint }] }),
            true,
        ),
        (
            "an endpoint the job deploys for its own test",
            "steps-deployed",
            json!({
                "ModelName": endpoint,
                "EndpointConfigurations": [{ "InstanceType": "ml.c5.xlarge" }],
            }),
            false,
        ),
    ];

    for (row, job, input_config, caller_held) in rows {
        emulator
            .sagemaker_ok(
                "CreateInferenceRecommendationsJob",
                &json!({
                    "JobName": job,
                    "JobType": "Default",
                    "RoleArn": role_arn,
                    "InputConfig": input_config,
                }),
            )
            .await;
        let described = ended(
            &emulator,
            "DescribeInferenceRecommendationsJob",
            &json!({ "JobName": job }),
            "Status",
            &TERMINAL_RECOMMENDATION_STATUSES,
            row,
        )
        .await;
        assert_eq!(
            str_field(&described, "Status"),
            "COMPLETED",
            "case {row:?}: the benchmark invoked the model under test, so the job completes, \
             got {described}"
        );

        let answered = emulator
            .sagemaker_ok(
                "ListInferenceRecommendationsJobSteps",
                &json!({ "JobName": job }),
            )
            .await;
        let listed = answered
            .get("Steps")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            listed.len(),
            1,
            "case {row:?}: one subtask per endpoint under test, got {answered}"
        );
        let step = &listed[0];

        // The metrics the subtask reports are the ones the job's own reader reports for the
        // same run: one measurement, two surfaces.
        let measured = described
            .pointer("/InferenceRecommendations/0/Metrics")
            .cloned()
            .unwrap_or_default();
        for metric in ["MaxInvocations", "ModelLatency"] {
            let reported = step
                .pointer(&format!("/InferenceBenchmark/Metrics/{metric}"))
                .and_then(Value::as_i64);
            assert_eq!(
                reported,
                measured.get(metric).and_then(Value::as_i64),
                "case {row:?}: {metric} is what the invocations measured, got {step} against \
                 {described}"
            );
            assert!(
                reported.unwrap_or_default() >= 1,
                "case {row:?}: {metric} is a measurement of invocations that were served, \
                 got {step}"
            );
        }

        // And the endpoint metrics are reported exactly where the endpoint under test was the
        // caller's own, which is the same endpoint the job's reader reports a performance for.
        let endpoint_metrics = step.pointer("/InferenceBenchmark/EndpointMetrics");
        if caller_held {
            assert_eq!(
                endpoint_metrics,
                described.pointer("/EndpointPerformances/0/Metrics"),
                "case {row:?}: the endpoint the caller held reports its own measurement, \
                 got {step} against {described}"
            );
            assert_eq!(
                step_endpoint(step),
                endpoint,
                "case {row:?}: the subtask names the endpoint under test, got {step}"
            );
        } else {
            assert!(
                endpoint_metrics.is_none(),
                "case {row:?}: no endpoint of the caller's was under test, so none is \
                 reported, got {step}"
            );
            assert!(
                step_endpoint(step).starts_with("sm-ep-"),
                "case {row:?}: the subtask names the endpoint the job deployed for its test, \
                 got {step}"
            );
        }
    }
}
