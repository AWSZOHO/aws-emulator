// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the ML instance types a request may name.
//!
//! The RULE, over a TABLE of generations rather than one call: the instance types an
//! operation admits for a member are exactly the enumerated type that member targets, as
//! the service's own Smithy model declares it — this service keeps no catalogue of its own
//! beside the model, so a generation the model declares is launchable and is replayed by
//! the matching read unchanged, and a value the model does not declare is refused HTTP 400
//! `ValidationException` with nothing stored.
//!
//! The rule is a property of the ENUM, so it is asserted through two operations carrying
//! two different ones — `CreateTrainingJob`'s `ResourceConfig$InstanceType`
//! (`TrainingInstanceType`) and `CreateProcessingJob`'s
//! `ProcessingClusterConfig$InstanceType` (`ProcessingInstanceType`) — and every row is
//! checked against the generated constant rendered from that enum
//! (`smithy_query(query="shape",shape="TrainingInstanceType")` /
//! `smithy_query(query="shape",shape="ProcessingInstanceType")`), so the table follows the
//! model rather than a list written out here.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! harness `tests/all/inference_deployment_lifecycle.rs` owns, so what these tests exercise
//! is what a real SDK client gets.

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::ops::types::{
    PROCESSING_INSTANCE_TYPE_VALUES, TRAINING_INSTANCE_TYPE_VALUES,
};

use crate::inference_deployment_lifecycle::{error_code, message, Emulator, ACCOUNT};

/// The region every request below signs for.
const REGION: &str = "us-east-1";

/// The envelope the framework states a constraint failure in, which this service rewords
/// the requirement inside of but never replaces.
const VALIDATION_ENVELOPE: &str = "1 validation error detected:";

/// A `CreateTrainingJob` body naming `name` and running on `instance_type`, with the
/// members the model marks required
/// (`smithy_query(query="operation",operation="CreateTrainingJob")`).
fn training_body(name: &str, instance_type: &str) -> Value {
    json!({
        "TrainingJobName": name,
        "AlgorithmSpecification": {
            "TrainingImage": format!("{ACCOUNT}.dkr.ecr.{REGION}.amazonaws.com/trainer:1"),
            "TrainingInputMode": "File",
        },
        "RoleArn": format!("arn:aws:iam::{ACCOUNT}:role/service-role/SageMakerTrainingRole"),
        "InputDataConfig": [{
            "ChannelName": "train",
            "DataSource": {
                "S3DataSource": { "S3DataType": "S3Prefix", "S3Uri": "s3://demo/train/" },
            },
        }],
        "OutputDataConfig": { "S3OutputPath": "s3://demo/output/" },
        "ResourceConfig": {
            "InstanceType": instance_type,
            "InstanceCount": 1,
            "VolumeSizeInGB": 30,
        },
        "StoppingCondition": { "MaxRuntimeInSeconds": 3600 },
    })
}

/// A `CreateProcessingJob` body naming `name` and running on `instance_type`, with the
/// members the model marks required
/// (`smithy_query(query="operation",operation="CreateProcessingJob")`).
fn processing_body(name: &str, instance_type: &str) -> Value {
    json!({
        "ProcessingJobName": name,
        "RoleArn": format!("arn:aws:iam::{ACCOUNT}:role/service-role/SageMakerProcessingRole"),
        "AppSpecification": {
            "ImageUri": format!("{ACCOUNT}.dkr.ecr.{REGION}.amazonaws.com/proc:1"),
        },
        "ProcessingResources": {
            "ClusterConfig": {
                "InstanceCount": 1,
                "InstanceType": instance_type,
                "VolumeSizeInGB": 30,
            },
        },
    })
}

/// The instance type `DescribeTrainingJob` replays for the stored job `name`.
async fn training_instance_type(emulator: &Emulator, name: &str) -> Option<String> {
    let described = emulator
        .ok("DescribeTrainingJob", &json!({ "TrainingJobName": name }))
        .await;
    described
        .get("ResourceConfig")?
        .get("InstanceType")?
        .as_str()
        .map(str::to_string)
}

/// The instance type `DescribeProcessingJob` replays for the stored job `name`.
async fn processing_instance_type(emulator: &Emulator, name: &str) -> Option<String> {
    let described = emulator
        .ok("DescribeProcessingJob", &json!({ "ProcessingJobName": name }))
        .await;
    described
        .get("ProcessingResources")?
        .get("ClusterConfig")?
        .get("InstanceType")?
        .as_str()
        .map(str::to_string)
}

/// RULE: an instance generation `TrainingInstanceType` declares is launchable compute for
/// a training job, and the configuration the matching read replays names the very type the
/// request carried — over a table spanning the enum's generations and sizes.
#[tokio::test]
async fn a_training_job_runs_on_the_generations_and_sizes_its_enum_declares() {
    // Rows span the enum by GENERATION and by size: the long-standing general-purpose
    // type, the newest compute, general-purpose and memory generations (their flex
    // variants beside them, whose family name carries a hyphen), the newest accelerated
    // ones, and the largest size any of them has. Each is checked against
    // `TRAINING_INSTANCE_TYPE_VALUES` below, so a row the model does not declare fails the
    // case rather than silently testing nothing.
    let rows: [(&str, &str); 10] = [
        ("a long-standing general-purpose type", "ml.m5.large"),
        ("the newest compute generation", "ml.c8i.xlarge"),
        ("its largest size", "ml.c8i.96xlarge"),
        ("the compute generation's flex variant", "ml.c8i-flex.xlarge"),
        ("the newest general-purpose generation", "ml.m8i.large"),
        (
            "the general-purpose generation's flex variant",
            "ml.m8i-flex.xlarge",
        ),
        ("the newest memory generation", "ml.r8i.96xlarge"),
        ("the memory generation's flex variant", "ml.r8i-flex.large"),
        ("the newest accelerated generation", "ml.g7.48xlarge"),
        ("its enhanced sibling", "ml.g7e.2xlarge"),
    ];

    let emulator = Emulator::new();
    for (index, (case, instance_type)) in rows.into_iter().enumerate() {
        assert!(
            TRAINING_INSTANCE_TYPE_VALUES.contains(&instance_type),
            "case {case:?}: the model declares no {instance_type:?} for TrainingInstanceType"
        );

        let name = format!("generation-training-{index}");
        let (status, answer) = emulator
            .call("CreateTrainingJob", &training_body(&name, instance_type))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: {instance_type} is a modelled training instance type, got {status} \
             with {answer}"
        );

        // Read back through the implemented describe, so what is asserted is the STORED
        // configuration rather than anything the create answered.
        let held = training_instance_type(&emulator, &name).await;
        assert_eq!(
            held.as_deref(),
            Some(instance_type),
            "case {case:?}: expected the stored job to run on {instance_type:?}, got {held:?}"
        );
    }
}

/// RULE: the same holds for a processing job's cluster, whose instance type targets a
/// DIFFERENT enum — the admissible set is that member's own enumerated type.
#[tokio::test]
async fn a_processing_job_runs_on_the_generations_its_enum_declares() {
    // Rows span the generations `ProcessingInstanceType` declares beside the long-standing
    // type, including the largest size of the newest compute generation.
    let rows: [(&str, &str); 5] = [
        ("a long-standing general-purpose type", "ml.m5.large"),
        ("the newest compute generation", "ml.c8i.96xlarge"),
        ("its flex variant", "ml.c8i-flex.xlarge"),
        ("the newest accelerated generation", "ml.g7.48xlarge"),
        ("its enhanced sibling", "ml.g7e.2xlarge"),
    ];

    let emulator = Emulator::new();
    for (index, (case, instance_type)) in rows.into_iter().enumerate() {
        assert!(
            PROCESSING_INSTANCE_TYPE_VALUES.contains(&instance_type),
            "case {case:?}: the model declares no {instance_type:?} for ProcessingInstanceType"
        );

        let name = format!("generation-processing-{index}");
        let (status, answer) = emulator
            .call("CreateProcessingJob", &processing_body(&name, instance_type))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: {instance_type} is a modelled processing instance type, got {status} \
             with {answer}"
        );

        let held = processing_instance_type(&emulator, &name).await;
        assert_eq!(
            held.as_deref(),
            Some(instance_type),
            "case {case:?}: expected the stored job's cluster on {instance_type:?}, got {held:?}"
        );
    }
}

/// RULE: a value the member's enumerated type does not declare is refused at the boundary
/// with HTTP 400 `ValidationException` quoting the value the request carried, and stores no
/// job — for both enums alike.
#[tokio::test]
async fn an_instance_type_the_enum_does_not_declare_is_refused_and_stores_nothing() {
    // Rows span the ways a value can sit OUTSIDE the enum: a generation past the newest, a
    // size its family does not have, a flex variant of a family that has none, and a value
    // of the right shape naming nothing at all.
    let rows: [(&str, &str); 4] = [
        ("a generation past the newest", "ml.c9i.xlarge"),
        ("a size the newest family does not have", "ml.c8i.128xlarge"),
        ("a flex variant no family carries", "ml.m5-flex.large"),
        ("a well-formed value naming nothing", "ml.totally.bogus"),
    ];

    let emulator = Emulator::new();
    for (index, (case, instance_type)) in rows.into_iter().enumerate() {
        assert!(
            !TRAINING_INSTANCE_TYPE_VALUES.contains(&instance_type)
                && !PROCESSING_INSTANCE_TYPE_VALUES.contains(&instance_type),
            "case {case:?}: {instance_type:?} is declared after all, so it refuses nothing"
        );

        let training = format!("outside-training-{index}");
        let (status, refused) = emulator
            .call("CreateTrainingJob", &training_body(&training, instance_type))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a training instance type outside the enum is refused, got {status} \
             with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {refused}"
        );
        let stated = message(&refused);
        assert!(
            stated.starts_with(VALIDATION_ENVELOPE) && stated.contains(instance_type),
            "case {case:?}: expected the refusal to quote {instance_type:?} in the validation \
             envelope, got {stated:?}"
        );
        let (status, looked) = emulator
            .call(
                "DescribeTrainingJob",
                &json!({ "TrainingJobName": training }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the refused training job is not stored, got {status} with {looked}"
        );

        let processing = format!("outside-processing-{index}");
        let (status, refused) = emulator
            .call(
                "CreateProcessingJob",
                &processing_body(&processing, instance_type),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a processing instance type outside the enum is refused, got {status} \
             with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {refused}"
        );
        let stated = message(&refused);
        assert!(
            stated.starts_with(VALIDATION_ENVELOPE) && stated.contains(instance_type),
            "case {case:?}: expected the refusal to quote {instance_type:?} in the validation \
             envelope, got {stated:?}"
        );
        let (status, looked) = emulator
            .call(
                "DescribeProcessingJob",
                &json!({ "ProcessingJobName": processing }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the refused processing job is not stored, got {status} with {looked}"
        );
    }
}
