// SPDX-License-Identifier: CC0-1.0

//! What `DescribeTrainingJob` reports for a training job a HYPERPARAMETER TUNING JOB
//! launched.
//!
//! The RULE under test, over a TABLE of definitions rather than one recorded call:
//!
//! > A training job a tuning job launches is a training job this service ACCEPTED, so it is
//! > stored and read back exactly like one a caller's own `CreateTrainingJob` stored: the
//! > members the request left unsaid carry the values the model documents for them
//! > (`AlgorithmSpecification$EnableSageMakerMetricsTimeSeries` "the default is false",
//! > `Channel$CompressionType` "the default value is None", `Channel$RecordWrapperType`,
//! > `OutputDataConfig$CompressionType` "defaults to gzip", `OutputDataConfig$KmsKeyId` "if you
//! > don't provide a KMS key ID, SageMaker uses the default KMS key for Amazon S3 for your
//! > role's account", and the three `Enable*` switches), the hyperparameters carry the
//! > objective metric the tuning job injects for its trials, the history reports every
//! > `SecondaryStatus` the job has been in ("a history of all of the secondary statuses that
//! > the training job has transitioned through"), the metrics its run measured are reported as
//! > `FinalMetricDataList`, and the pool holding its cluster is reported as `WarmPoolStatus` —
//! > which such a job HAS whatever its configuration says, because
//! > `HyperParameterTuningResourceConfig` "supports the capabilities of `ResourceConfig` with
//! > the exception of `KeepAlivePeriodInSeconds`. Hyperparameter tuning jobs use warm pools by
//! > default, which reuse clusters between training jobs".
//!
//! ```text
//! smithy_query(query="shape",shape="Channel,OutputDataConfig,WarmPoolStatus,HyperParameterTuningResourceConfig",model_path="services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json")
//! ```
//!
//! The rows differ along what the rule generalises over: whether the definition states the
//! members the service otherwise supplies (nothing stated, every one of them stated), and where
//! the objective the trial is tuned by comes from (the tuning configuration's, the definition's
//! own `TuningObjective`, and a definition that already names the injected hyperparameter
//! itself). One row sends the SAME definition as a caller's own `CreateTrainingJob`, so what is
//! asserted is that both creates store one job.
//!
//! Driven end to end with the emulator's own Amazon S3 and IAM mounted beside SageMaker on ONE
//! shared engine (the harness of `crate::training_job_execution`), so each trial's run really
//! reads the channel objects the suite staged and writes its artifact under the execution role.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::training_job_execution::{
    csv_records, read_and_write, settled_job, str_field, Emulator, BUCKET,
};

/// The image every definition below trains with: the repository AWS publishes its built-in
/// gradient-boosted tree algorithm under, so the trial's run emits that algorithm's own
/// per-channel metric.
const TRAINING_IMAGE: &str = "246618743249.dkr.ecr.us-east-1.amazonaws.com/sagemaker-xgboost:1.7-1";

/// The objective metric the tuning CONFIGURATION states, which every trial it launches is
/// evaluated by unless its own definition states another.
const CONFIGURED_OBJECTIVE: &str = "validation:rmse";

/// The hyperparameter SageMaker injects into a trial's hyperparameters, naming the metric the
/// trial's container has to emit.
const OBJECTIVE_HYPER_PARAMETER: &str =
    service_com_amazonaws_sagemaker_sagemaker::state::TUNING_OBJECTIVE_METRIC_HYPER_PARAMETER;

/// The name automatic model tuning publishes a trial's objective VALUE under, beside the
/// objective's own metric name.
const OBJECTIVE_METRIC: &str = service_com_amazonaws_sagemaker_sagemaker::state::OBJECTIVE_METRIC;

/// The `WarmPoolResourceStatus` members a pool is reported in while its job is using the
/// cluster and once the job's work is over.
const WARM_POOL_IN_USE: &str = service_com_amazonaws_sagemaker_sagemaker::state::WARM_POOL_STATUS_IN_USE;
/// See [`WARM_POOL_IN_USE`].
const WARM_POOL_TERMINATED: &str =
    service_com_amazonaws_sagemaker_sagemaker::state::WARM_POOL_STATUS_TERMINATED;

/// The `TrainingJobStatus` members nothing leaves on its own.
const TERMINAL_STATUSES: [&str; 3] = ["Completed", "Failed", "Stopped"];

/// The channels every definition below declares, and the records each is staged with.
const CHANNELS: [(&str, usize); 2] = [("train", 8), ("validation", 4)];

/// One row of the table: a definition, where its objective comes from, and what the trial it
/// launches must read back as.
struct Row {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    /// The members merged into the training job definition the tuning job launches from.
    definition: Value,
    /// The objective member of the definition itself, when the row states one.
    tuning_objective: Option<Value>,
    /// What `HyperParameters` must carry under the injected objective hyperparameter.
    objective_metric: &'static str,
    /// The metric LABEL the trial's algorithm emits for each channel, which every metric it
    /// reports beside `ObjectiveMetric` is named `<channel>:<label>` with.
    emitted_label: &'static str,
    /// What each channel's `CompressionType` and `RecordWrapperType` must be.
    channel: (&'static str, &'static str),
    /// What `OutputDataConfig`'s `CompressionType` and `KmsKeyId` must be.
    output: (&'static str, &'static str),
    /// What the three `Enable*` switches must be.
    switches: bool,
    /// Whether the same definition is also sent as a caller's own `CreateTrainingJob`, so the
    /// two creates are asserted to store one job.
    own_create_too: bool,
}

/// The rows the rule is asserted over (the module docs state what they span).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a definition stating nothing the service supplies for itself",
            definition: json!({}),
            tuning_objective: None,
            objective_metric: CONFIGURED_OBJECTIVE,
            emitted_label: "rmse",
            // "The default value is None" (`Channel$CompressionType`), the `RecordWrapper`
            // member of the same name, "defaults to gzip"
            // (`OutputDataConfig$CompressionType`) and the empty key id SageMaker's own
            // default Amazon S3 key is reported as.
            channel: ("None", "None"),
            output: ("GZIP", ""),
            switches: false,
            own_create_too: true,
        },
        Row {
            case: "a definition stating every one of them",
            definition: json!({
                "EnableNetworkIsolation": true,
                "EnableInterContainerTrafficEncryption": true,
                "EnableManagedSpotTraining": true,
            }),
            tuning_objective: None,
            objective_metric: CONFIGURED_OBJECTIVE,
            emitted_label: "rmse",
            channel: ("Gzip", "RecordIO"),
            // The output states its own compression; the key stays the default Amazon S3 one,
            // because a key id names a KMS key the run's upload is really sealed under.
            output: ("NONE", ""),
            switches: true,
            own_create_too: false,
        },
        Row {
            case: "a definition tuned by an objective of its own",
            definition: json!({}),
            tuning_objective: Some(json!({ "Type": "Maximize", "MetricName": "train:mae" })),
            objective_metric: "train:mae",
            // The metric each channel's measurement is named with is the one the ALGORITHM
            // emits, which the learning task its hyperparameters declare decides — whichever
            // metric the objective ranks the trial on.
            emitted_label: "rmse",
            channel: ("None", "None"),
            output: ("GZIP", ""),
            switches: false,
            own_create_too: false,
        },
        Row {
            case: "a definition that already names the injected hyperparameter",
            definition: json!({
                "StaticHyperParameters": {
                    "objective": "reg:squarederror",
                    OBJECTIVE_HYPER_PARAMETER: "validation:mae",
                },
            }),
            tuning_objective: None,
            objective_metric: "validation:mae",
            emitted_label: "rmse",
            channel: ("None", "None"),
            output: ("GZIP", ""),
            switches: false,
            own_create_too: false,
        },
        Row {
            case: "a definition whose hyperparameters name the metric its container emits",
            definition: json!({
                // "eval_metric [default according to objective]" (the gradient-boosted tree
                // algorithm's own hyperparameters): a job that names the evaluation metric
                // outright is evaluated by that one.
                "StaticHyperParameters": {
                    "objective": "binary:logistic",
                    "eval_metric": "auc",
                },
            }),
            tuning_objective: Some(json!({ "Type": "Maximize", "MetricName": "validation:auc" })),
            objective_metric: "validation:auc",
            emitted_label: "auc",
            channel: ("None", "None"),
            output: ("GZIP", ""),
            switches: false,
            own_create_too: false,
        },
    ]
}

/// The S3 URI of the object a channel's records are staged in.
fn channel_uri(case_key: &str, channel: &str) -> String {
    format!("s3://{BUCKET}/{case_key}/{channel}.csv")
}

/// The metric name the algorithm emits for each channel of [`CHANNELS`]: `<channel>:<label>`,
/// which is the form a built-in algorithm names a per-channel metric with.
fn channel_metrics(label: &str) -> BTreeSet<String> {
    CHANNELS
        .iter()
        .map(|(channel, _)| format!("{channel}:{label}"))
        .collect()
}

/// The `InputDataConfig` every definition declares: one channel per entry of [`CHANNELS`],
/// carrying the row's own compression and wrapper members where the row states them.
fn input_data_config(case_key: &str, row: &Row) -> Value {
    let channels: Vec<Value> = CHANNELS
        .iter()
        .map(|(name, _)| {
            let mut channel = json!({
                "ChannelName": name,
                "DataSource": {
                    "S3DataSource": {
                        "S3DataType": "S3Prefix",
                        "S3Uri": channel_uri(case_key, name),
                    },
                },
                "ContentType": "text/csv",
            });
            // A row stating the members the service would otherwise supply sends them; the
            // default rows leave them unsaid, which is the half of the rule about defaults.
            if row.switches {
                channel["CompressionType"] = json!(row.channel.0);
                channel["RecordWrapperType"] = json!(row.channel.1);
            }
            channel
        })
        .collect();
    json!(channels)
}

/// The `OutputDataConfig` a row's definition declares.
fn output_data_config(case_key: &str, row: &Row) -> Value {
    let mut output = json!({ "S3OutputPath": format!("s3://{BUCKET}/{case_key}/output/") });
    if row.switches {
        output["CompressionType"] = json!(row.output.0);
    }
    output
}

/// The `CreateHyperParameterTuningJob` body one row sends: a search over one integer range
/// that launches a single trial from the row's own definition.
fn tuning_body(name: &str, role: &str, row: &Row) -> Value {
    let mut definition = json!({
        "AlgorithmSpecification": {
            "TrainingImage": TRAINING_IMAGE,
            "TrainingInputMode": "File",
        },
        "RoleArn": role,
        "InputDataConfig": input_data_config(name, row),
        "OutputDataConfig": output_data_config(name, row),
        "ResourceConfig": {
            "InstanceType": "ml.m5.large",
            "InstanceCount": 1,
            "VolumeSizeInGB": 10,
        },
        "StoppingCondition": { "MaxRuntimeInSeconds": 3600 },
        "StaticHyperParameters": { "objective": "reg:squarederror" },
    });
    for (member, value) in row.definition.as_object().expect("a JSON object") {
        definition[member.as_str()] = value.clone();
    }
    if let Some(objective) = row.tuning_objective.as_ref() {
        definition["TuningObjective"] = objective.clone();
    }
    json!({
        "HyperParameterTuningJobName": name,
        "HyperParameterTuningJobConfig": {
            "Strategy": "Bayesian",
            "HyperParameterTuningJobObjective": {
                "Type": "Minimize",
                "MetricName": CONFIGURED_OBJECTIVE,
            },
            "ResourceLimits": { "MaxNumberOfTrainingJobs": 1, "MaxParallelTrainingJobs": 1 },
            "ParameterRanges": {
                "IntegerParameterRanges": [{
                    "Name": "max_depth",
                    "MinValue": "3",
                    "MaxValue": "10",
                }],
            },
            "TrainingJobEarlyStoppingType": "Off",
        },
        "TrainingJobDefinition": definition,
    })
}

/// The `CreateTrainingJob` body carrying the SAME definition as `row`, under `name`: the
/// members a training job's own create takes are the definition's own, member for member.
fn own_create_body(name: &str, case_key: &str, role: &str, row: &Row) -> Value {
    json!({
        "TrainingJobName": name,
        "AlgorithmSpecification": {
            "TrainingImage": TRAINING_IMAGE,
            "TrainingInputMode": "File",
        },
        "RoleArn": role,
        "InputDataConfig": input_data_config(case_key, row),
        "OutputDataConfig": output_data_config(case_key, row),
        "ResourceConfig": {
            "InstanceType": "ml.m5.large",
            "InstanceCount": 1,
            "VolumeSizeInGB": 10,
        },
        "StoppingCondition": { "MaxRuntimeInSeconds": 3600 },
        "HyperParameters": { "objective": "reg:squarederror" },
    })
}

/// The one trial the tuning job `name` launched, read through the listing a client reads it
/// through.
async fn launched_trial(emulator: &Emulator, name: &str, case: &str) -> String {
    let listed = emulator
        .sagemaker_ok(
            "ListTrainingJobsForHyperParameterTuningJob",
            &json!({ "HyperParameterTuningJobName": name }),
        )
        .await;
    let summaries = listed
        .get("TrainingJobSummaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected TrainingJobSummaries, got {listed}"));
    assert_eq!(
        summaries.len(),
        1,
        "case {case:?}: expected the search to have launched one trial, got {listed}"
    );
    str_field(&summaries[0], "TrainingJobName")
}

/// A string member of a nested object, as the response carries it.
fn pointer_str(body: &Value, path: &str) -> Option<String> {
    body.pointer(path)
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Assert the members the SERVICE supplies on an accepted training job, whichever create
/// accepted it.
fn assert_service_supplied_members(described: &Value, row: &Row, case: &str, created_by: &str) {
    assert_eq!(
        described
            .pointer("/AlgorithmSpecification/EnableSageMakerMetricsTimeSeries")
            .and_then(Value::as_bool),
        Some(false),
        "case {case:?} ({created_by}): expected EnableSageMakerMetricsTimeSeries false, got \
         {described}"
    );
    for member in [
        "EnableNetworkIsolation",
        "EnableInterContainerTrafficEncryption",
        "EnableManagedSpotTraining",
    ] {
        assert_eq!(
            described.get(member).and_then(Value::as_bool),
            Some(row.switches),
            "case {case:?} ({created_by}): expected {member} {}, got {described}",
            row.switches
        );
    }
    let channels = described
        .get("InputDataConfig")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?} ({created_by}): expected InputDataConfig, got {described}"));
    assert_eq!(
        channels.len(),
        CHANNELS.len(),
        "case {case:?} ({created_by}): expected {} channels, got {described}",
        CHANNELS.len()
    );
    for (index, channel) in channels.iter().enumerate() {
        for (member, expected) in [
            ("CompressionType", row.channel.0),
            ("RecordWrapperType", row.channel.1),
        ] {
            assert_eq!(
                channel.get(member).and_then(Value::as_str),
                Some(expected),
                "case {case:?} ({created_by}): expected InputDataConfig[{index}].{member} \
                 {expected:?}, got {channel}"
            );
        }
    }
    for (member, expected) in [
        ("CompressionType", row.output.0),
        ("KmsKeyId", row.output.1),
    ] {
        assert_eq!(
            pointer_str(described, &format!("/OutputDataConfig/{member}")).as_deref(),
            Some(expected),
            "case {case:?} ({created_by}): expected OutputDataConfig.{member} {expected:?}, got \
             {described}"
        );
    }
}

/// The `SecondaryStatus` each entry of the reported history names, in the order it reported
/// them, with the `StatusMessage` beside it.
fn history(described: &Value, case: &str) -> Vec<(String, String)> {
    described
        .get("SecondaryStatusTransitions")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected SecondaryStatusTransitions, got {described}")
        })
        .iter()
        .map(|entry| {
            (
                str_field(entry, "Status"),
                str_field(entry, "StatusMessage"),
            )
        })
        .collect()
}

/// RULE: a trial a tuning job launched is stored and read back like a job a caller's own
/// create stored — the documented defaults, the injected objective hyperparameter, the history
/// of every secondary status it was in, the metrics its run measured and the warm pool holding
/// its cluster.
#[tokio::test]
async fn a_tuning_launched_training_job_reads_back_like_one_a_caller_created() {
    let emulator = Emulator::new();
    emulator.given_bucket(BUCKET).await;
    let role = emulator
        .given_role("sagemaker-trial-role", Some(&read_and_write()))
        .await;

    let rows = rows();
    // Every trial is launched first and polled afterwards: the stages of a job's work are owed
    // by the clock, so the rows' trials are revealed over the same window rather than one after
    // another.
    let mut launched: Vec<(usize, String, Option<String>)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let name = format!("trial-read-back-{index}");
        for (channel, records) in CHANNELS {
            emulator
                .given_object(
                    BUCKET,
                    &format!("{name}/{channel}.csv"),
                    &csv_records(records, 2),
                )
                .await;
        }
        emulator
            .sagemaker_ok("CreateHyperParameterTuningJob", &tuning_body(&name, &role, row))
            .await;
        let trial = launched_trial(&emulator, &name, row.case).await;

        // The pool holding the trial's cluster while the trial is still using it: a job whose
        // work the clock has not finished revealing reports the cluster IN USE.
        let read = emulator
            .sagemaker_ok("DescribeTrainingJob", &json!({ "TrainingJobName": trial }))
            .await;
        if !TERMINAL_STATUSES.contains(&str_field(&read, "TrainingJobStatus").as_str()) {
            assert_eq!(
                pointer_str(&read, "/WarmPoolStatus/Status").as_deref(),
                Some(WARM_POOL_IN_USE),
                "case {:?}: a trial still running is using its cluster, got {read}",
                row.case
            );
        }

        let own = row.own_create_too.then(|| {
            let own_name = format!("own-create-{index}");
            (own_name, name.clone())
        });
        let own_name = match own {
            Some((own_name, case_key)) => {
                emulator
                    .sagemaker_ok(
                        "CreateTrainingJob",
                        &own_create_body(&own_name, &case_key, &role, row),
                    )
                    .await;
                Some(own_name)
            }
            None => None,
        };
        launched.push((index, trial, own_name));
    }

    for (index, trial, own_name) in launched {
        let row = &rows[index];
        let case = row.case;
        let described = settled_job(&emulator, &trial).await;

        assert_eq!(
            str_field(&described, "TrainingJobStatus"),
            "Completed",
            "case {case:?}: the trial's run read its channels and wrote its artifact, got \
             {described}"
        );
        assert_service_supplied_members(&described, row, case, "the tuning job's trial");

        // The objective hyperparameter the tuning job injects for its trials, which is the
        // metric the trial's container has to emit.
        assert_eq!(
            pointer_str(&described, &format!("/HyperParameters/{OBJECTIVE_HYPER_PARAMETER}"))
                .as_deref(),
            Some(row.objective_metric),
            "case {case:?}: expected HyperParameters.{OBJECTIVE_HYPER_PARAMETER} to be {:?}, got \
             {described}",
            row.objective_metric
        );

        // "A history of all of the secondary statuses that the training job has transitioned
        // through": the stages a run that brings its data down, fits a model and uploads the
        // artifact goes through, each with the sentence the service words that status with.
        let reported = history(&described, case);
        let expected: Vec<(&str, &str)> = vec![
            ("Starting", "Preparing the instances for training"),
            ("Downloading", "Downloading the training image"),
            (
                "Training",
                "Training image download completed. Training in progress.",
            ),
            ("Uploading", "Uploading generated training model"),
            ("Completed", "Training job completed"),
        ];
        assert_eq!(
            reported
                .iter()
                .map(|(status, message)| (status.as_str(), message.as_str()))
                .collect::<Vec<_>>(),
            expected,
            "case {case:?}: expected the history of the stages the trial went through, got \
             {described}"
        );

        // "A collection of MetricData objects that specify the names, values, and dates and
        // times that the training algorithm emitted": the metric its algorithm emits over every
        // channel it read, and the value the search ranked the trial by — the measurement over
        // the channel the objective names — under the name automatic model tuning publishes a
        // trial's objective value as.
        let metrics: BTreeSet<String> = described
            .get("FinalMetricDataList")
            .and_then(Value::as_array)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected FinalMetricDataList, got {described}")
            })
            .iter()
            .map(|metric| str_field(metric, "MetricName"))
            .collect();
        let mut expected_metrics = channel_metrics(row.emitted_label);
        expected_metrics.insert(OBJECTIVE_METRIC.to_string());
        assert_eq!(
            metrics, expected_metrics,
            "case {case:?}: expected the objective value beside the metric the algorithm emits \
             per channel, got {described}"
        );

        // The pool the trial's cluster was held in, once the work it was retained for is over:
        // a tuning job's trials carry no `KeepAlivePeriodInSeconds` of their own, so nothing
        // keeps the cluster past the trial and the pool is no longer available.
        assert_eq!(
            pointer_str(&described, "/WarmPoolStatus/Status").as_deref(),
            Some(WARM_POOL_TERMINATED),
            "case {case:?}: expected the trial's warm pool to be released once its work was \
             over, got {described}"
        );

        // The same definition sent as a caller's OWN create stores the same job: the members
        // the service supplies are the service's, not the create's.
        if let Some(own_name) = own_name {
            let own = settled_job(&emulator, &own_name).await;
            assert_service_supplied_members(&own, row, case, "the caller's own create");
            assert_eq!(
                history(&own, case),
                reported,
                "case {case:?}: expected the same history of stages from a job the caller \
                 created, got {own}"
            );
            // A job NOBODY tunes emits the metric its algorithm measures per channel, under
            // that channel's own name: there is no objective naming one metric for it.
            let own_metrics: BTreeSet<String> = own
                .get("FinalMetricDataList")
                .and_then(Value::as_array)
                .unwrap_or_else(|| panic!("case {case:?}: expected FinalMetricDataList, got {own}"))
                .iter()
                .map(|metric| str_field(metric, "MetricName"))
                .collect();
            assert_eq!(
                own_metrics,
                channel_metrics(row.emitted_label),
                "case {case:?}: expected the algorithm's own metric per channel for a job \
                 nobody tunes, got {own}"
            );
            // A job no tuning job launched and whose own request keeps no cluster alive has no
            // warm pool at all.
            assert!(
                own.get("WarmPoolStatus").is_none(),
                "case {case:?}: a job that asked for no cluster to be kept alive has no warm \
                 pool, got {own}"
            );
        }
    }
}
