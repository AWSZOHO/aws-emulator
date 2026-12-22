// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the `MetricDefinitions` a HYPERPARAMETER TUNING JOB's training-job
//! definition is reported with.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router uses, reusing the harness
//! `inference_deployment_lifecycle` defines for this target.
//!
//! The RULE under test, over a TABLE of definitions rather than one recorded call:
//!
//! > A tuning job's training definition is reported with the metric definitions IN EFFECT for the
//! > trials it launches — "an array of MetricDefinition objects that specify the metrics that the
//! > algorithm emits" (`HyperParameterAlgorithmSpecification$MetricDefinitions`,
//! > `smithy_query(query="shape",shape="HyperParameterAlgorithmSpecification")`): the definition's
//! > own set when the request states one, and otherwise the set published by the ALGORITHM the
//! > definition's training container runs. AWS publishes one algorithm as two containers — the
//! > algorithm's own image and the framework container SageMaker builds for that same algorithm
//! > (`sagemaker-xgboost` beside `xgboost`) — and both run that algorithm and write the same log
//! > lines, so both are reported with that algorithm's published set; a container running no
//! > algorithm this service carries the published metrics of is reported with no set at all,
//! > because nothing here knows what such a container writes.
//!
//! The rows differ along what the rule generalises over: which of an algorithm's containers the
//! definition trains with, which Region's published registry the path names, which algorithm it
//! names, whose registry the host addresses, and whether the definition states a set of its own.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{str_field, Emulator};

/// A `RoleArn` satisfying the modelled pattern.
const ROLE: &str = "arn:aws:iam::123456789012:role/SageMakerTuningRole";

/// One `MetricDefinition` as a read reports it: the metric's `Name` and the `Regex` that reads
/// it out of the algorithm's logs.
type Definition = (String, String);

/// What one row's read answered with: the row's case, what it must report, and the set reported.
type Answer = (&'static str, Expected, Option<Vec<Definition>>);

/// The objective metric the tuning configuration below ranks its trials on.
const OBJECTIVE: &str = "validation:rmse";

/// The registry path of a container published in the Amazon ECR registry of `account` in
/// `region`, which is the form `AlgorithmImage` documents
/// (`registry/repository[:tag]`).
fn image_path(account: &str, region: &str, repository: &str, tag: &str) -> String {
    format!("{account}.dkr.ecr.{region}.amazonaws.com/{repository}:{tag}")
}

/// A `CreateHyperParameterTuningJob` body whose single training-job definition trains with
/// `image`, carrying `metric_definitions` when the row states a set of its own.
fn create_body(name: &str, image: &str, metric_definitions: Option<Value>) -> Value {
    let mut specification = json!({
        "TrainingImage": image,
        "TrainingInputMode": "File",
    });
    if let Some(stated) = metric_definitions {
        specification["MetricDefinitions"] = stated;
    }
    json!({
        "HyperParameterTuningJobName": name,
        "HyperParameterTuningJobConfig": {
            "Strategy": "Bayesian",
            "HyperParameterTuningJobObjective": { "Type": "Minimize", "MetricName": OBJECTIVE },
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
        "TrainingJobDefinition": {
            "AlgorithmSpecification": specification,
            "RoleArn": ROLE,
            "InputDataConfig": [{
                "ChannelName": "train",
                "DataSource": {
                    "S3DataSource": {
                        "S3DataType": "S3Prefix",
                        "S3Uri": "s3://tuning-input/train/",
                        "S3DataDistributionType": "FullyReplicated",
                    },
                },
                "ContentType": "text/csv",
            }],
            "OutputDataConfig": { "S3OutputPath": "s3://tuning-output/artifacts/" },
            "ResourceConfig": {
                "InstanceType": "ml.m5.large",
                "InstanceCount": 1,
                "VolumeSizeInGB": 10,
            },
            "StoppingCondition": { "MaxRuntimeInSeconds": 3600 },
            "StaticHyperParameters": { "objective": "reg:squarederror" },
        },
    })
}

/// Create a tuning job named `name` training with `image` and answer the
/// `MetricDefinitions` its definition is reported with — `None` where the read carries none.
async fn reported_metric_definitions(
    emulator: &Emulator,
    case: &str,
    name: &str,
    image: &str,
    stated: Option<Value>,
) -> Option<Vec<Definition>> {
    let created = emulator
        .ok(
            "CreateHyperParameterTuningJob",
            &create_body(name, image, stated),
        )
        .await;
    assert!(
        !str_field(&created, "HyperParameterTuningJobArn").is_empty(),
        "case {case:?}: expected the create to mint an ARN, got {created}"
    );

    let described = emulator
        .ok(
            "DescribeHyperParameterTuningJob",
            &json!({ "HyperParameterTuningJobName": name }),
        )
        .await;
    // The echo of the definition is where the metric set in effect is reported, so the read is
    // also the round trip of what the create stored.
    assert_eq!(
        described
            .pointer("/TrainingJobDefinition/AlgorithmSpecification/TrainingImage")
            .and_then(Value::as_str),
        Some(image),
        "case {case:?}: expected the stored definition's image, got {described}"
    );
    let reported = described.pointer("/TrainingJobDefinition/AlgorithmSpecification/MetricDefinitions")?;
    let entries = reported
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: MetricDefinitions must be a list, got {reported}"));
    Some(
        entries
            .iter()
            .map(|entry| {
                (
                    str_field(entry, "Name"),
                    str_field(entry, "Regex"),
                )
            })
            .collect(),
    )
}

/// What a row's definition must be reported with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The set published by the algorithm whose own image this row's reference resolves to, named
    /// by the row whose image IS that algorithm's own published image.
    PublishedBy(&'static str),
    /// No set at all.
    Nothing,
}

/// RULE: a tuning job's training definition that states no `MetricDefinitions` is reported with
/// the set published by the ALGORITHM its training container runs — the algorithm's own image and
/// the framework container SageMaker builds for that same algorithm alike — and with no set for a
/// container running no algorithm whose published metrics this service carries.
#[tokio::test]
async fn a_definition_is_reported_with_the_metrics_of_the_algorithm_its_container_runs() {
    let emulator = Emulator::new();

    // The rows the module docs describe. The last column is which algorithm's published set the
    // read must report, named by the repository AWS publishes that algorithm under.
    let rows: Vec<(&str, String, Expected)> = vec![
        (
            "the algorithm's own published image",
            image_path("433757028032", "us-west-2", "xgboost", "1"),
            Expected::PublishedBy("xgboost"),
        ),
        (
            "the framework container SageMaker builds for that algorithm",
            image_path("246618743249", "us-west-2", "sagemaker-xgboost", "1.7-1"),
            Expected::PublishedBy("xgboost"),
        ),
        (
            "that framework container published in another Region",
            image_path("683313688378", "us-east-1", "sagemaker-xgboost", "1.7-1"),
            Expected::PublishedBy("xgboost"),
        ),
        (
            "the same algorithm's own image in another Region",
            image_path("811284229777", "us-east-1", "xgboost", "1"),
            Expected::PublishedBy("xgboost"),
        ),
        (
            "another algorithm's own published image",
            image_path("174872318107", "us-west-2", "linear-learner", "1"),
            Expected::PublishedBy("linear-learner"),
        ),
        (
            "a published algorithm whose metrics this service does not carry",
            image_path("174872318107", "us-west-2", "kmeans", "1"),
            Expected::Nothing,
        ),
        (
            "a framework container of no built-in algorithm",
            image_path("683313688378", "us-east-1", "sagemaker-scikit-learn", "1.2-1"),
            Expected::Nothing,
        ),
        (
            "the algorithm's repository in the caller's own registry",
            image_path("000000000000", "us-west-2", "xgboost", "1"),
            Expected::Nothing,
        ),
        (
            "a container of the caller's own",
            image_path("000000000000", "us-east-1", "trainer", "1"),
            Expected::Nothing,
        ),
    ];

    // The set each algorithm publishes, taken from the row whose image is that algorithm's own
    // published image — so no row restates a catalogue the service itself states.
    let mut published: Vec<(&'static str, Vec<Definition>)> = Vec::new();
    let mut reported: Vec<Answer> = Vec::new();
    for (index, (case, image, expected)) in rows.into_iter().enumerate() {
        let name = format!("metric-set-{index}");
        let answer = reported_metric_definitions(&emulator, case, &name, &image, None).await;
        if let (Expected::PublishedBy(algorithm), Some(entries)) = (expected, answer.as_ref()) {
            // The algorithm's own image is the reference for that algorithm's published set.
            if image.contains(&format!("/{algorithm}:")) {
                published.push((algorithm, entries.clone()));
            }
        }
        reported.push((case, expected, answer));
    }

    for (case, expected, answer) in reported {
        match expected {
            Expected::Nothing => assert!(
                answer.is_none(),
                "case {case:?}: a container running no algorithm this service carries the \
                 published metrics of must report no metric definitions, got {answer:?}"
            ),
            Expected::PublishedBy(algorithm) => {
                let entries = answer.unwrap_or_else(|| {
                    panic!("case {case:?}: expected the set {algorithm:?} publishes, got none")
                });
                let reference = published
                    .iter()
                    .find(|(named, _)| *named == algorithm)
                    .map(|(_, entries)| entries.clone())
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected {algorithm:?} to publish a set at all")
                    });
                assert_eq!(
                    entries, reference,
                    "case {case:?}: expected the set {algorithm:?} publishes, entry for entry, \
                     got {entries:?}"
                );
                assert!(
                    !entries.is_empty() && entries.len() <= 40,
                    "case {case:?}: MetricDefinitionList is @length 0..40, got {}",
                    entries.len()
                );
                for (name, regex) in &entries {
                    assert!(
                        !name.is_empty() && !regex.is_empty(),
                        "case {case:?}: every entry names a metric and the expression that reads \
                         it, got {name:?} and {regex:?}"
                    );
                }
            }
        }
    }
}

/// RULE: a definition that states its OWN metric definitions keeps exactly those — the set is the
/// caller's where the request carries one, whichever container the definition trains with.
#[tokio::test]
async fn a_definition_stating_its_own_set_keeps_exactly_that_set() {
    let emulator = Emulator::new();

    // Rows differ along the container the definition trains with: one whose algorithm publishes a
    // set this service carries (so the stated set has something to be preferred over), and one of
    // the caller's own.
    let rows = [
        (
            "the framework container of a published algorithm",
            image_path("246618743249", "us-west-2", "sagemaker-xgboost", "1.7-1"),
        ),
        (
            "a container of the caller's own",
            image_path("000000000000", "us-east-1", "trainer", "1"),
        ),
    ];
    let stated = json!([
        { "Name": "validation:rmse", "Regex": "rmse: ([0-9.]+)" },
        { "Name": "train:loss", "Regex": "loss=([0-9.]+)" },
    ]);
    let expected: Vec<Definition> = vec![
        ("validation:rmse".to_string(), "rmse: ([0-9.]+)".to_string()),
        ("train:loss".to_string(), "loss=([0-9.]+)".to_string()),
    ];

    for (index, (case, image)) in rows.into_iter().enumerate() {
        let name = format!("stated-set-{index}");
        let answer = reported_metric_definitions(
            &emulator,
            case,
            &name,
            &image,
            Some(stated.clone()),
        )
        .await;
        assert_eq!(
            answer,
            Some(expected.clone()),
            "case {case:?}: expected the stated set, entry for entry, got {answer:?}"
        );
    }
}
