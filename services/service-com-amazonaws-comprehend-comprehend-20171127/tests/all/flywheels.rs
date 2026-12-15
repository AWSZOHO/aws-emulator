// SPDX-License-Identifier: CC0-1.0

//! Comprehend's flywheel family: `CreateFlywheel` and `DescribeFlywheel`.
//!
//! RULE: a flywheel is a resource the create mints an ARN for — from the name the
//! request chose and the Region it was signed for — and persists in `CREATING` with
//! the configuration it was called with; `DescribeFlywheel` reports back exactly what
//! was persisted plus the status the clock already owed it (`ACTIVE` once the
//! creating span is over); one name names one flywheel within an account and Region,
//! so a second live creation under it is refused with `ResourceInUseException`; and a
//! create that does not describe exactly one model for the flywheel to train — an
//! existing model version, or the type and task configuration of a new model — is
//! refused with `InvalidRequestException`, while an `ActiveModelArn` naming no model
//! this account holds is refused with `ResourceNotFoundException`. The data lake the
//! flywheel reports is the FOLDER `DataLakeS3Uri` named, as the key prefix a folder in
//! Amazon S3 is.
//!
//! Each suite asserts those rules over a SET of inputs: the creation rows differ
//! along the model the flywheel trains, which optional members are present and
//! whether the model already exists; the refusal rows along which half of the model
//! description is missing, over-specified or unresolvable.

// `std::thread::sleep`, not `tokio::time::sleep`: the workspace's shared `tokio`
// carries no `time` feature, so there is no timer driver. It is safe here only
// because every call below is awaited sequentially on a current-thread runtime with
// nothing in the background.
use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_comprehend_comprehend_20171127::ops::types::FLYWHEEL_STATUS_VALUES;
use service_com_amazonaws_comprehend_comprehend_20171127::state::{
    document_classifier_arn, flywheel_arn, service_state, DocumentClassifier,
};

use crate::comprehend_client::{error_code, error_message, Comprehend, ACCOUNT_ID, REGION};

/// The ONE sentence a `ResourceNotFoundException` of this service carries when the
/// resource asked about was a custom MODEL (`crate::state::MODEL_NOT_FOUND_MESSAGE`).
/// Written out here rather than imported from the service, so the suite pins the
/// sentence instead of whatever the code currently believes.
const MODEL_NOT_FOUND_MESSAGE: &str = "Could not find specified model.";

/// The ONE sentence a `ResourceNotFoundException` carries for a resource in general
/// (`crate::state::RESOURCE_NOT_FOUND_MESSAGE`).
const RESOURCE_NOT_FOUND_MESSAGE: &str = "RESOURCE_NOT_FOUND: Could not find specified resource.";

/// Longest a suite waits for the clock to owe a flywheel its settled status. The
/// `FLYWHEEL_CREATING_SPAN` in `crate::state` is one phase span
/// (`crate::state::LIFECYCLE_PHASE_SPAN`); this leaves ample head-room on a loaded
/// machine.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(30);

/// The HTTP status this frontend serves a modelled CLIENT error with, whichever
/// status the model's own `@httpError` trait states: this emulator's front door
/// answers every modelled client refusal with 400 (`not_found_refusals.rs`).
const CLIENT_ERROR_STATUS: u16 = 400;

/// A fixed instant in the past, on a whole second, a seeded model's creation time is
/// laid out from.
fn base_time() -> SystemTime {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs();
    UNIX_EPOCH + Duration::from_secs(now - 3_600)
}

/// Seed a custom document classifier in `status` and hand back its ARN — a model a
/// flywheel can start from.
///
/// Seeded through `state::service_state`, exactly as a handler reaches the store, so
/// the model a created flywheel resolves is the same record
/// `DescribeDocumentClassifier` would serve. The due instants are pushed an hour out
/// so the clock does not move a non-terminal status while the suite runs.
fn seed_model(comprehend: &Comprehend, name: &str, status: &str) -> String {
    let arn = document_classifier_arn(REGION, name, None);
    let state = service_state(&**comprehend.engine())
        .expect("the shared engine carries this service's store");
    let mut store = state.lock();
    let mut record = DocumentClassifier::submitted(
        0,
        arn.clone(),
        name.to_string(),
        "en".to_string(),
        base_time(),
    );
    record.status = status.to_string();
    record.training_due_at = SystemTime::now() + Duration::from_secs(3_600);
    record.terminal_due_at = record.training_due_at + Duration::from_secs(3_600);
    record.seq = store.mint_document_classifier_seq();
    store.insert_document_classifier(record);
    arn
}

/// The IAM role every creation below grants the flywheel, in the form the modelled
/// `IamRoleArn` pattern requires.
const DATA_ACCESS_ROLE_ARN: &str = "arn:aws:iam::123456789012:role/ComprehendFlywheelRole";

/// The `TaskConfig` of a flywheel that trains a document classification model.
fn classification_task_config() -> Value {
    json!({
        "LanguageCode": "en",
        "DocumentClassificationConfig": {
            "Mode": "MULTI_LABEL",
            "Labels": ["billing", "shipping"],
        },
    })
}

/// The `TaskConfig` of a flywheel that trains an entity recognition model.
fn recognition_task_config() -> Value {
    json!({
        "LanguageCode": "de",
        "EntityRecognitionConfig": { "EntityTypes": [{ "Type": "ENGINE" }] },
    })
}

/// The `CreateFlywheel` body for `case`, differing along the model the flywheel
/// trains and which optional members the request sets.
fn creation(case: &str) -> Value {
    match case {
        "an entity recognition model" => json!({
            "FlywheelName": "recognition-flywheel",
            "DataAccessRoleArn": DATA_ACCESS_ROLE_ARN,
            "DataLakeS3Uri": "s3://flywheel-lake/recognition/",
            "ModelType": "ENTITY_RECOGNIZER",
            "TaskConfig": recognition_task_config(),
        }),
        "every optional member set" => json!({
            "FlywheelName": "every-member-flywheel",
            "DataAccessRoleArn": DATA_ACCESS_ROLE_ARN,
            "DataLakeS3Uri": "s3://flywheel-lake.eu/every/member/folder",
            "ModelType": "DOCUMENT_CLASSIFIER",
            "TaskConfig": classification_task_config(),
            "DataSecurityConfig": {
                "ModelKmsKeyId": "arn:aws:kms:eu-west-1:123456789012:key/model",
                "VolumeKmsKeyId": "alias/volume",
                "DataLakeKmsKeyId": "alias/lake",
                "VpcConfig": { "SecurityGroupIds": ["sg-01"], "Subnets": ["subnet-01", "subnet-02"] },
            },
            "ClientRequestToken": "every-member-token",
            "Tags": [{ "Key": "team", "Value": "research" }, { "Key": "cost-centre" }],
        }),
        _ => json!({
            "FlywheelName": "classification-flywheel",
            "DataAccessRoleArn": DATA_ACCESS_ROLE_ARN,
            "DataLakeS3Uri": "s3://flywheel-lake/classification/",
            "ModelType": "DOCUMENT_CLASSIFIER",
            "TaskConfig": classification_task_config(),
        }),
    }
}

/// The cases [`creation`] builds.
const CREATION_CASES: &[&str] = &[
    "a document classification model",
    "an entity recognition model",
    "every optional member set",
];

/// The data lake location a flywheel reports for the S3 location a create named: the
/// FOLDER that location names, as the key prefix a folder in Amazon S3 is, so the
/// separator is there whether or not the request wrote it.
fn expected_data_lake(requested: &str) -> String {
    if requested.ends_with('/') {
        requested.to_string()
    } else {
        format!("{requested}/")
    }
}

/// Create a flywheel and return its ARN.
async fn create(comprehend: &Comprehend, case: &str, body: &Value) -> String {
    let output = comprehend.ok("CreateFlywheel", body).await;
    output["FlywheelArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a FlywheelArn, got {output}"))
        .to_string()
}

/// The properties `DescribeFlywheel` reports for `arn`.
async fn describe(comprehend: &Comprehend, arn: &str) -> Value {
    let output = comprehend
        .ok("DescribeFlywheel", &json!({ "FlywheelArn": arn }))
        .await;
    output["FlywheelProperties"].clone()
}

/// A string member of a reported properties block.
fn member_str(properties: &Value, member: &str) -> Option<String> {
    properties
        .get(member)
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Poll `DescribeFlywheel` until the flywheel leaves `CREATING`, returning the
/// properties it then reports.
async fn settled(comprehend: &Comprehend, case: &str, arn: &str) -> Value {
    let deadline = SystemTime::now() + SETTLE_TIMEOUT;
    loop {
        let properties = describe(comprehend, arn).await;
        let status = member_str(&properties, "Status").unwrap_or_default();
        if status != "CREATING" {
            return properties;
        }
        assert!(
            SystemTime::now() < deadline,
            "case {case:?}: the flywheel never left CREATING within {SETTLE_TIMEOUT:?}: \
             {properties}"
        );
        sleep(Duration::from_millis(40));
    }
}

#[tokio::test]
async fn a_created_flywheel_is_persisted_and_described_from_the_store() {
    let comprehend = Comprehend::new();

    for case in CREATION_CASES {
        let body = creation(case);
        let name = body["FlywheelName"].as_str().expect("the case names one");
        let arn = create(&comprehend, case, &body).await;

        assert_eq!(
            arn,
            format!("arn:aws:comprehend:{REGION}:{ACCOUNT_ID}:flywheel/{name}"),
            "case {case:?}: expected the ARN to carry the Region and the chosen name"
        );
        assert_eq!(
            arn,
            flywheel_arn(REGION, name),
            "case {case:?}: expected the ARN the service's own renderer states"
        );

        let properties = describe(&comprehend, &arn).await;
        assert_eq!(
            member_str(&properties, "FlywheelArn").as_deref(),
            Some(arn.as_str()),
            "case {case:?}: expected the flywheel's own ARN, got {properties}"
        );
        assert_eq!(
            member_str(&properties, "Status").as_deref(),
            Some("CREATING"),
            "case {case:?}: expected a freshly created flywheel to be CREATING, got \
             {properties}"
        );
        assert_eq!(
            member_str(&properties, "DataAccessRoleArn").as_deref(),
            Some(DATA_ACCESS_ROLE_ARN),
            "case {case:?}: expected the role the creation granted, got {properties}"
        );
        assert_eq!(
            member_str(&properties, "DataLakeS3Uri"),
            body["DataLakeS3Uri"].as_str().map(expected_data_lake),
            "case {case:?}: expected the data lake folder the creation named, got \
             {properties}"
        );
        assert_eq!(
            member_str(&properties, "ModelType"),
            body["ModelType"].as_str().map(str::to_string),
            "case {case:?}: expected the model type the creation asked for, got \
             {properties}"
        );
        assert_eq!(
            properties["TaskConfig"], body["TaskConfig"],
            "case {case:?}: expected the task configuration the creation carried, got \
             {properties}"
        );
        assert_eq!(
            properties["DataSecurityConfig"],
            body.get("DataSecurityConfig")
                .cloned()
                .unwrap_or(Value::Null),
            "case {case:?}: expected the data security configuration the creation \
             carried, got {properties}"
        );
        assert!(
            properties["ActiveModelArn"].is_null(),
            "case {case:?}: a flywheel created for a NEW model has no active model \
             version yet, got {properties}"
        );
        assert!(
            properties["LatestFlywheelIteration"].is_null(),
            "case {case:?}: a flywheel that has run no iteration reports none, got \
             {properties}"
        );
        for member in ["CreationTime", "LastModifiedTime"] {
            assert!(
                properties[member].is_number(),
                "case {case:?}: expected {member} to be reported, got {properties}"
            );
        }
        assert!(
            FLYWHEEL_STATUS_VALUES
                .contains(&member_str(&properties, "Status").unwrap_or_default().as_str()),
            "case {case:?}: expected a modelled FlywheelStatus, got {properties}"
        );
    }
}

/// The create answers, and the read reports, the active model version a flywheel that
/// starts from an existing model was pointed at — and the flywheel's model type is
/// that model's own, so the request sets none.
#[tokio::test]
async fn a_flywheel_can_start_from_a_model_this_account_holds() {
    let comprehend = Comprehend::new();
    let case = "a flywheel over an existing classifier";
    let model_arn = seed_model(&comprehend, "reviews-classifier", "TRAINED");

    let output = comprehend
        .ok(
            "CreateFlywheel",
            &json!({
                "FlywheelName": "existing-model-flywheel",
                "DataAccessRoleArn": DATA_ACCESS_ROLE_ARN,
                "DataLakeS3Uri": "s3://flywheel-lake/existing/",
                "ActiveModelArn": model_arn,
            }),
        )
        .await;
    assert_eq!(
        output["ActiveModelArn"].as_str(),
        Some(model_arn.as_str()),
        "case {case:?}: expected the create to answer the active model version, got \
         {output}"
    );

    let arn = output["FlywheelArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a FlywheelArn, got {output}"));
    let properties = describe(&comprehend, arn).await;
    assert_eq!(
        member_str(&properties, "ActiveModelArn").as_deref(),
        Some(model_arn.as_str()),
        "case {case:?}: expected the persisted active model version, got {properties}"
    );
    assert_eq!(
        member_str(&properties, "ModelType").as_deref(),
        Some("DOCUMENT_CLASSIFIER"),
        "case {case:?}: expected the model type the active model's own ARN states, got \
         {properties}"
    );
    assert!(
        properties["TaskConfig"].is_null(),
        "case {case:?}: a flywheel that starts from an existing model carries no task \
         configuration of its own, got {properties}"
    );
}

/// The clock owes a created flywheel `ACTIVE`, and a read reports the status it
/// already had rather than advancing it.
#[tokio::test]
async fn a_created_flywheel_settles_into_active() {
    let comprehend = Comprehend::new();

    for case in CREATION_CASES {
        let body = creation(case);
        let arn = create(&comprehend, case, &body).await;

        let properties = settled(&comprehend, case, &arn).await;
        assert_eq!(
            member_str(&properties, "Status").as_deref(),
            Some("ACTIVE"),
            "case {case:?}: expected the flywheel to settle into ACTIVE, got {properties}"
        );
        assert!(
            properties["LastModifiedTime"].as_f64() >= properties["CreationTime"].as_f64(),
            "case {case:?}: expected the transition's instant to be reported as the last \
             modification, got {properties}"
        );

        // A read does not move the resource on: the same read answers the same status.
        let again = describe(&comprehend, &arn).await;
        assert_eq!(
            again, properties,
            "case {case:?}: expected a repeated read to report exactly what the first \
             one did"
        );
    }
}

#[tokio::test]
async fn creating_a_flywheel_under_a_live_name_is_refused() {
    let comprehend = Comprehend::new();

    for case in CREATION_CASES {
        let body = creation(case);
        let arn = create(&comprehend, case, &body).await;

        // The same name again, with a different data lake and a token of its own, so
        // the name is what the second create collides on and a create that was wrongly
        // accepted would be visible in what the read reports.
        let mut again = body.clone();
        again["DataLakeS3Uri"] = json!("s3://flywheel-lake/second-attempt/");
        again["ClientRequestToken"] = json!("second-attempt-token");
        let (status, refusal) = comprehend.call("CreateFlywheel", &again).await;

        assert_eq!(
            (status, error_code(&refusal).as_str()),
            (400, "ResourceInUseException"),
            "case {case:?}: expected the name to be refused as already in use, got \
             {refusal}"
        );
        assert_eq!(
            error_message(&refusal),
            format!(
                "FLYWHEEL_IN_USE_MESSAGE: Flywheel names must be unique within an AWS \
                 account and region. A flywheel with this name already exists ({arn})."
            ),
            "case {case:?}: expected the uniqueness sentence naming the flywheel that \
             holds the name"
        );

        let properties = describe(&comprehend, &arn).await;
        assert_eq!(
            member_str(&properties, "DataLakeS3Uri"),
            body["DataLakeS3Uri"].as_str().map(expected_data_lake),
            "case {case:?}: expected the refused create to have changed nothing, got \
             {properties}"
        );
    }
}

/// The data lake is the FOLDER `DataLakeS3Uri` names ("the flywheel creates the data
/// lake at this location"), so what a flywheel reports is that folder's own prefix,
/// under which everything the data lake holds lives — whether or not the request
/// wrote the separator, and however deep the folder is.
#[tokio::test]
async fn the_data_lake_location_is_reported_as_a_folder_prefix() {
    let comprehend = Comprehend::new();

    // (case, the DataLakeS3Uri the create names) — differing along how the requested
    // location is written: the shortest form the modelled `FlywheelS3Uri` pattern
    // admits (a bucket alone), a single folder with and without the separator, and a
    // nested one.
    let cases: &[(&str, &str)] = &[
        ("a bucket with no folder", "s3://flywheel-lake"),
        ("a bucket with a trailing separator", "s3://flywheel-lake/"),
        ("a folder without a separator", "s3://flywheel-lake/first"),
        ("a folder with a separator", "s3://flywheel-lake/second/"),
        ("a nested folder", "s3://flywheel-lake/a/b/c"),
    ];

    for (index, (case, requested)) in cases.iter().enumerate() {
        let name = format!("lake-form-{index}");
        let arn = create(
            &comprehend,
            case,
            &json!({
                "FlywheelName": name,
                "DataAccessRoleArn": DATA_ACCESS_ROLE_ARN,
                "DataLakeS3Uri": requested,
                "ModelType": "DOCUMENT_CLASSIFIER",
                "TaskConfig": classification_task_config(),
            }),
        )
        .await;

        let reported = member_str(&describe(&comprehend, &arn).await, "DataLakeS3Uri")
            .unwrap_or_else(|| panic!("case {case:?}: expected a DataLakeS3Uri to be reported"));
        assert_eq!(
            reported,
            expected_data_lake(requested),
            "case {case:?}: expected the folder {requested:?} names, got {reported:?}"
        );
        assert!(
            reported.ends_with('/'),
            "case {case:?}: expected a folder prefix, got {reported:?}"
        );
        assert!(
            reported.starts_with(requested.trim_end_matches('/')),
            "case {case:?}: expected the location the request named, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_create_that_does_not_describe_one_model_is_refused() {
    let comprehend = Comprehend::new();
    let model_arn = seed_model(&comprehend, "reviews-classifier", "TRAINED");

    // (case, body, expected HTTP status, expected error code, the message the rule
    // requires)
    let cases: Vec<(&str, Value, u16, &str, String)> = vec![
        (
            "neither an active model nor a model description",
            json!({
                "FlywheelName": "no-model-flywheel",
                "DataAccessRoleArn": DATA_ACCESS_ROLE_ARN,
                "DataLakeS3Uri": "s3://flywheel-lake/none/",
            }),
            400,
            "InvalidRequestException",
            "Invalid request: ModelType is required when you are creating a flywheel for \
             a new model"
                .to_string(),
        ),
        (
            "a model type with no task configuration",
            json!({
                "FlywheelName": "no-task-config-flywheel",
                "DataAccessRoleArn": DATA_ACCESS_ROLE_ARN,
                "DataLakeS3Uri": "s3://flywheel-lake/no-task/",
                "ModelType": "DOCUMENT_CLASSIFIER",
            }),
            400,
            "InvalidRequestException",
            "Invalid request: TaskConfig is required when you are creating a flywheel for \
             a new model"
                .to_string(),
        ),
        (
            "a task configuration with no model type",
            json!({
                "FlywheelName": "no-model-type-flywheel",
                "DataAccessRoleArn": DATA_ACCESS_ROLE_ARN,
                "DataLakeS3Uri": "s3://flywheel-lake/no-type/",
                "TaskConfig": classification_task_config(),
            }),
            400,
            "InvalidRequestException",
            "Invalid request: ModelType is required when you are creating a flywheel for \
             a new model"
                .to_string(),
        ),
        (
            "an active model and a model type",
            json!({
                "FlywheelName": "over-specified-flywheel",
                "DataAccessRoleArn": DATA_ACCESS_ROLE_ARN,
                "DataLakeS3Uri": "s3://flywheel-lake/over/",
                "ActiveModelArn": &model_arn,
                "ModelType": "DOCUMENT_CLASSIFIER",
            }),
            400,
            "InvalidRequestException",
            "Invalid request: do not set TaskConfig or ModelType when you specify an \
             ActiveModelArn"
                .to_string(),
        ),
        (
            "an active model and a task configuration",
            json!({
                "FlywheelName": "over-specified-task-flywheel",
                "DataAccessRoleArn": DATA_ACCESS_ROLE_ARN,
                "DataLakeS3Uri": "s3://flywheel-lake/over-task/",
                "ActiveModelArn": &model_arn,
                "TaskConfig": classification_task_config(),
            }),
            400,
            "InvalidRequestException",
            "Invalid request: do not set TaskConfig or ModelType when you specify an \
             ActiveModelArn"
                .to_string(),
        ),
        (
            "a classification model described as a recognition task",
            json!({
                "FlywheelName": "mismatched-classifier-flywheel",
                "DataAccessRoleArn": DATA_ACCESS_ROLE_ARN,
                "DataLakeS3Uri": "s3://flywheel-lake/mismatch-classifier/",
                "ModelType": "DOCUMENT_CLASSIFIER",
                "TaskConfig": recognition_task_config(),
            }),
            400,
            "InvalidRequestException",
            "Invalid request: TaskConfig.DocumentClassificationConfig is required when \
             ModelType is DOCUMENT_CLASSIFIER"
                .to_string(),
        ),
        (
            "a recognition model described as a classification task",
            json!({
                "FlywheelName": "mismatched-recognizer-flywheel",
                "DataAccessRoleArn": DATA_ACCESS_ROLE_ARN,
                "DataLakeS3Uri": "s3://flywheel-lake/mismatch-recognizer/",
                "ModelType": "ENTITY_RECOGNIZER",
                "TaskConfig": classification_task_config(),
            }),
            400,
            "InvalidRequestException",
            "Invalid request: TaskConfig.EntityRecognitionConfig is required when \
             ModelType is ENTITY_RECOGNIZER"
                .to_string(),
        ),
        (
            "an active model nobody created",
            json!({
                "FlywheelName": "unknown-model-flywheel",
                "DataAccessRoleArn": DATA_ACCESS_ROLE_ARN,
                "DataLakeS3Uri": "s3://flywheel-lake/unknown/",
                "ActiveModelArn": format!(
                    "arn:aws:comprehend:{REGION}:{ACCOUNT_ID}:document-classifier/nobody-created-this"
                ),
            }),
            CLIENT_ERROR_STATUS,
            "ResourceNotFoundException",
            MODEL_NOT_FOUND_MESSAGE.to_string(),
        ),
        (
            "an active model of a kind this account holds none of",
            json!({
                "FlywheelName": "recognizer-model-flywheel",
                "DataAccessRoleArn": DATA_ACCESS_ROLE_ARN,
                "DataLakeS3Uri": "s3://flywheel-lake/recognizer-model/",
                "ActiveModelArn": format!(
                    "arn:aws:comprehend:{REGION}:{ACCOUNT_ID}:entity-recognizer/never-created"
                ),
            }),
            CLIENT_ERROR_STATUS,
            "ResourceNotFoundException",
            MODEL_NOT_FOUND_MESSAGE.to_string(),
        ),
    ];

    for (case, body, expected_status, expected_code, expected_message) in cases {
        let (status, refusal) = comprehend.call("CreateFlywheel", &body).await;
        assert_eq!(
            (status, error_code(&refusal).as_str()),
            (expected_status, expected_code),
            "case {case:?}: expected {expected_status} {expected_code}, got {status} \
             {refusal}"
        );
        assert_eq!(
            error_message(&refusal),
            expected_message,
            "case {case:?}: expected the refusal the rule states"
        );

        // Nothing is persisted by a refused create: the name it asked for still names
        // no flywheel.
        let name = body["FlywheelName"].as_str().expect("the case names one");
        let (describe_status, describe_body) = comprehend
            .call(
                "DescribeFlywheel",
                &json!({ "FlywheelArn": flywheel_arn(REGION, name) }),
            )
            .await;
        assert_eq!(
            (describe_status, error_code(&describe_body).as_str()),
            (CLIENT_ERROR_STATUS, "ResourceNotFoundException"),
            "case {case:?}: expected the refused creation to have persisted nothing, got \
             {describe_body}"
        );
    }
}

#[tokio::test]
async fn a_repeated_client_request_token_resolves_to_the_flywheel_it_created() {
    let comprehend = Comprehend::new();
    let case = "retries under one token";
    let body = json!({
        "FlywheelName": "contended-flywheel",
        "DataAccessRoleArn": DATA_ACCESS_ROLE_ARN,
        "DataLakeS3Uri": "s3://flywheel-lake/contended/",
        "ModelType": "DOCUMENT_CLASSIFIER",
        "TaskConfig": classification_task_config(),
        "ClientRequestToken": "one-token",
    });

    let first = create(&comprehend, case, &body).await;
    let again = create(&comprehend, case, &body).await;
    assert_eq!(
        again, first,
        "case {case:?}: expected the retry to resolve to the flywheel the first call \
         created"
    );

    // The same name WITHOUT that token collides with the live flywheel instead.
    let mut untokened = body.clone();
    untokened["ClientRequestToken"] = json!("another-token");
    let (status, refusal) = comprehend.call("CreateFlywheel", &untokened).await;
    assert_eq!(
        (status, error_code(&refusal).as_str()),
        (400, "ResourceInUseException"),
        "case {case:?}: expected a second token under the same name to collide, got \
         {refusal}"
    );
}

#[tokio::test]
async fn describing_a_flywheel_this_region_does_not_hold_is_refused() {
    let comprehend = Comprehend::new();
    let created = create(
        &comprehend,
        "a created flywheel",
        &creation("a document classification model"),
    )
    .await;

    // (case, the ARN asked about, expected HTTP status, expected error code, expected
    // message)
    let cases: Vec<(&str, String, u16, &str, &str)> = vec![
        (
            "a name nobody created",
            flywheel_arn(REGION, "nobody-created-this"),
            CLIENT_ERROR_STATUS,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND_MESSAGE,
        ),
        (
            "the created flywheel in another Region",
            format!("arn:aws:comprehend:us-east-2:{ACCOUNT_ID}:flywheel/classification-flywheel"),
            400,
            "InvalidRequestException",
            "Invalid resource ARN: The ARN in your request contains an invalid region. The \
             region is either formatted incorrectly or it doesn't match the region in which \
             you're using Amazon Comprehend. Correct the region, and try again.",
        ),
        (
            "an ARN carrying no Region at all",
            format!("arn:aws:comprehend::{ACCOUNT_ID}:flywheel/classification-flywheel"),
            400,
            "InvalidRequestException",
            "Invalid resource ARN: The ARN in your request contains an invalid region. The \
             region is either formatted incorrectly or it doesn't match the region in which \
             you're using Amazon Comprehend. Correct the region, and try again.",
        ),
    ];

    for (case, arn, expected_status, expected_code, expected_message) in cases {
        let (status, refusal) = comprehend
            .call("DescribeFlywheel", &json!({ "FlywheelArn": arn }))
            .await;
        assert_eq!(
            (status, error_code(&refusal).as_str()),
            (expected_status, expected_code),
            "case {case:?}: expected {expected_status} {expected_code}, got {status} \
             {refusal}"
        );
        assert_eq!(
            error_message(&refusal),
            expected_message,
            "case {case:?}: expected the refusal the rule states"
        );
    }

    // The flywheel this Region does hold is still reported.
    let properties = describe(&comprehend, &created).await;
    assert_eq!(
        member_str(&properties, "FlywheelArn").as_deref(),
        Some(created.as_str()),
        "case \"the created flywheel\": expected it to still be reported, got {properties}"
    );
}

/// The `Tags` a creation carried are the tag set the tagging operations see, because
/// a resource's tags live ON its record.
#[tokio::test]
async fn the_tags_a_creation_carried_are_the_flywheels_tags() {
    let comprehend = Comprehend::new();
    let case = "every optional member set";
    let arn = create(&comprehend, case, &creation(case)).await;

    let listed = comprehend
        .ok("ListTagsForResource", &json!({ "ResourceArn": &arn }))
        .await;
    assert_eq!(
        listed["ResourceArn"].as_str(),
        Some(arn.as_str()),
        "case {case:?}: expected the ARN asked about to be echoed, got {listed}"
    );
    assert_eq!(
        listed["Tags"],
        json!([{ "Key": "cost-centre" }, { "Key": "team", "Value": "research" }]),
        "case {case:?}: expected the tags the creation carried, got {listed}"
    );
}
