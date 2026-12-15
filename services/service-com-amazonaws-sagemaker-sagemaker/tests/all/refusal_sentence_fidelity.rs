// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the SENTENCE a SageMaker read, stop or delete refuses with when
//! the thing it was asked to act on is not there to be acted on.
//!
//! RULE: a refusal's message is the service's own sentence for that condition — its fixed text
//! exactly, with every variable part taken from the request and from the stored resource, and
//! nothing else. Three conditions are tabled here, each over the inputs its rule generalises
//! over:
//!
//! 1. a job configuration schema is addressed by a job CATEGORY and a VERSION within it, so
//!    the refusal of a version the service does not publish names BOTH halves of that
//!    identity: `Schema version <version> not found for job category <category>`;
//! 2. a hyperparameter tuning job the service is already stopping and one that has reached a
//!    terminal status are the same answer — there is no run left to stop — so ONE sentence
//!    covers both and names neither the condition that held nor the job's status:
//!    `You can't stop the <name> tuning job because it is being stopped or is already in a
//!    terminal state.`;
//! 3. a training job may be deleted only from a terminal status, so the refusal states that
//!    rule and then the job the request named, the account it was looked up in and the status
//!    standing in the way: `A training job must be in a terminal state to be deleted. Job with
//!    name <name> and account <account> is in <status> status.`;
//! 4. the presigned-URL mint names a user profile the domain does not hold as
//!    `UserProfile [<arn>] does not exist` and closes that sentence with NO period, where the
//!    profile's own reader closes it with one — AWS words the one fact for the reader it
//!    answers.
//!
//! Why it matters on the wire: SageMaker answers every one of these with the same few error
//! codes, so a client that stops or deletes idempotently, or that probes several categories
//! for a schema version, keys off the MESSAGE — it matches the service's sentence to decide
//! whether the refusal is the benign one it expected. A sentence of the emulator's own wording
//! matches nothing, so such a cleanup loop aborts on a resource that is merely already
//! stopped, and the same text reaches logs and user-facing error panes.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! on the harness the `inference_deployment_lifecycle` suite stands up. Where a row needs a
//! resource in a particular status, that status is SEEDED in the store with the clock's next
//! transition pushed well past the row, so the row weighs the status rather than racing a
//! transition.

use std::time::{Duration, SystemTime};

use serde_json::json;
use service_com_amazonaws_sagemaker_sagemaker::state::{
    self as sm, ComAmazonawsSagemakerSagemakerState,
};

use crate::hyperparameter_tuning_job::valid_body as tuning_body;
use crate::inference_deployment_lifecycle::{error_code, message, Emulator, ACCOUNT};
use crate::studio_user_profiles::{seed_studio_domain, user_profile_arn};
use crate::training_job_admission::{image_specification, training_body};

/// How far past a row the clock's next transition is pushed, so no row races one. Generous
/// rather than tight: the row asserts a refusal, not how fast the host runs.
const HELD_FOR: Duration = Duration::from_secs(3_600);

/// Every value `JobCategory` admits
/// (`smithy_query(query="shape",shape="JobCategory")`), so the rule is asserted for
/// categories beyond the one a recording happened to carry.
const JOB_CATEGORIES: [&str; 7] = [
    "AgentRFT",
    "SyntheticDataGeneration",
    "DataQualityEvaluation",
    "AgentRFTEvaluation",
    "GenAIEvaluation",
    "GapAnalysis",
    "DataTransformation",
];

/// RULE 1: `DescribeJobSchemaVersion` is addressed by a job category AND a schema version, so
/// a version the service does not publish is refused naming both, exactly as the request sent
/// them.
#[tokio::test]
async fn an_unpublished_schema_version_is_refused_naming_the_version_and_the_category() {
    let emulator = Emulator::new();

    // Rows differ along the version's shape within `JobSchemaVersion` (len 5..16, pattern
    // `^\d+\.\d+\.\d+$` — smithy_query query="operation"
    // operation="DescribeJobSchemaVersion"): the shortest form the pattern admits, a version
    // under the published one, one over it, and the longest form inside the length bound.
    let versions = ["0.0.1", "0.9.0", "2.0.0", "987.654.321", "99999.9999.9999"];

    for category in JOB_CATEGORIES {
        for version in versions {
            let (status, refused) = emulator
                .call(
                    "DescribeJobSchemaVersion",
                    &json!({
                        "JobCategory": category,
                        "JobConfigSchemaVersion": version,
                    }),
                )
                .await;
            let case = format!("{category}/{version}");
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, "ResourceNotFound"),
                "case {case}: expected 400 ResourceNotFound, got {status} with {refused}"
            );
            let expected = format!("Schema version {version} not found for job category {category}");
            let reported = message(&refused);
            assert_eq!(
                reported, expected,
                "case {case}: expected {expected:?}, got {reported:?}"
            );
        }

        // The rule is about a version the service does not hold, not about refusing every
        // read: the version it does publish is still answered, for the same category.
        let described = emulator
            .ok(
                "DescribeJobSchemaVersion",
                &json!({ "JobCategory": category }),
            )
            .await;
        assert!(
            described.get("JobConfigSchema").is_some(),
            "case {category}: the published version is still served, got {described}"
        );
    }
}

/// RULE 2: a stop that finds no run left to stop — because one stop is already in flight or
/// because the job has reached a terminal status — is refused with the ONE sentence that
/// covers both, naming the job and nothing else.
#[tokio::test]
async fn a_tuning_job_with_no_run_left_to_stop_is_refused_with_one_sentence() {
    let emulator = Emulator::new();

    // Rows differ along the status the stop arrives at — the transient one a stop in flight
    // leaves and each terminal status a tuning job can hold
    // (`crate::state::HyperParameterTuningJob::is_terminal`) — along the shape of the
    // job's name (`HyperParameterTuningJobName` is len 1..32, pattern
    // `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,31}$` — smithy_query query="operation"
    // operation="StopHyperParameterTuningJob"), and along the SPELLING the stop addresses
    // that name with: the name "is not case sensitive", so a stop spelling it differently
    // addresses the same job and the sentence names what THAT request carried.
    let longest = format!("t{}", "a".repeat(31));
    let rows: Vec<(&str, String, String)> = vec![
        (
            sm::TUNING_STATUS_STOPPING,
            "being-stopped".to_string(),
            "being-stopped".to_string(),
        ),
        (sm::TUNING_STATUS_STOPPED, "t".to_string(), "T".to_string()),
        (sm::TUNING_STATUS_FAILED, longest.clone(), longest),
        (
            sm::STATUS_COMPLETED,
            "Mixed-Case-9".to_string(),
            "mIXED-case-9".to_string(),
        ),
    ];

    for (status_held, name, addressed) in rows {
        emulator
            .ok("CreateHyperParameterTuningJob", &tuning_body(&name))
            .await;
        {
            let state = emulator
                .engine
                .state::<ComAmazonawsSagemakerSagemakerState>();
            let mut guard = state.lock();
            let job = guard
                .tuning_jobs
                .get_mut(&sm::entity_key(&name))
                .expect("the created tuning job is in the store");
            job.status = status_held.to_string();
            // Whatever the clock would owe this status next is pushed well past this row.
            job.settles_at = SystemTime::now() + HELD_FOR;
        }

        let (status, refused) = emulator
            .call(
                "StopHyperParameterTuningJob",
                &json!({ "HyperParameterTuningJobName": &addressed }),
            )
            .await;
        let case = format!("{status_held}/{name} addressed as {addressed}");
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case}: expected 400 ValidationException, got {status} with {refused}"
        );
        let expected = format!(
            "You can't stop the {addressed} tuning job because it is being stopped or is \
             already in a terminal state."
        );
        let reported = message(&refused);
        assert_eq!(
            reported, expected,
            "case {case}: expected {expected:?}, got {reported:?}"
        );
        // The one sentence names neither which condition held nor the status the job is in.
        assert!(
            !reported.contains(status_held),
            "case {case}: the sentence names no status, got {reported:?}"
        );

        // The refused stop changed nothing: the job is still in the status it was in.
        let described = emulator
            .ok(
                "DescribeHyperParameterTuningJob",
                &json!({ "HyperParameterTuningJobName": &name }),
            )
            .await;
        assert_eq!(
            described["HyperParameterTuningJobStatus"].as_str(),
            Some(status_held),
            "case {case}: a refused stop moves nothing, got {described}"
        );
    }
}

/// RULE 3: a training job is deletable only from a terminal status, so a delete that arrives
/// while the job is still running or still stopping states that rule, the job the request
/// named, the account it was looked up in and the status standing in the way — and leaves the
/// job where it was.
#[tokio::test]
async fn deleting_a_non_terminal_training_job_states_the_rule_the_name_the_account_and_status() {
    let emulator = Emulator::new();

    // Rows differ along the non-terminal status the delete arrives at — the two
    // `TrainingJobStatus` members a job here can be in before it ends — and along the shape
    // of the job's name (`TrainingJobName` is len 1..63, pattern
    // `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$` — smithy_query query="operation"
    // operation="DeleteTrainingJob"), both published bounds included.
    let longest = format!("t{}", "a".repeat(62));
    let rows: Vec<(&str, String)> = vec![
        (sm::TRAINING_STATUS_IN_PROGRESS, "t".to_string()),
        (
            sm::TRAINING_STATUS_IN_PROGRESS,
            "nightly-training-job".to_string(),
        ),
        (sm::TRAINING_STATUS_STOPPING, longest),
        (sm::TRAINING_STATUS_STOPPING, "Mixed-Case-9".to_string()),
    ];

    for (status_held, name) in rows {
        emulator
            .ok(
                "CreateTrainingJob",
                &training_body(&name, image_specification(), "s3://demo/output/"),
            )
            .await;
        {
            let state = emulator
                .engine
                .state::<ComAmazonawsSagemakerSagemakerState>();
            let mut guard = state.lock();
            let job = guard
                .training_jobs
                .get_mut(&name)
                .expect("the created training job is in the store");
            job.status = status_held.to_string();
            // Whatever the clock would owe this status next is pushed well past this row.
            job.ends_at = SystemTime::now() + HELD_FOR;
        }

        let (status, refused) = emulator
            .call("DeleteTrainingJob", &json!({ "TrainingJobName": &name }))
            .await;
        let case = format!("{status_held}/{name}");
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ResourceInUse"),
            "case {case}: expected 400 ResourceInUse, got {status} with {refused}"
        );
        let expected = format!(
            "A training job must be in a terminal state to be deleted. Job with name {name} \
             and account {ACCOUNT} is in {status_held} status."
        );
        let reported = message(&refused);
        assert_eq!(
            reported, expected,
            "case {case}: expected {expected:?}, got {reported:?}"
        );

        // The refused delete released nothing: the job is still there, in the status the row
        // put it in.
        let described = emulator
            .ok("DescribeTrainingJob", &json!({ "TrainingJobName": &name }))
            .await;
        assert_eq!(
            described["TrainingJobStatus"].as_str(),
            Some(status_held),
            "case {case}: a refused delete moves nothing, got {described}"
        );
    }
}

/// RULE 4: the presigned-URL mint and the profile's own reader state the same absent profile
/// by the same subject — the ARN the requested `(DomainId, UserProfileName)` pair resolves to,
/// in square brackets — and the mint closes that sentence with NO period where the reader
/// closes it with one.
#[tokio::test]
async fn the_presigned_url_mint_states_an_absent_profile_without_a_closing_period() {
    const REGION: &str = "us-east-1";
    let emulator = Emulator::new();

    // Rows differ along the `DomainId` the pair names and along the shape of the
    // `UserProfileName` (len 0..63, pattern `^[a-zA-Z0-9](-*[a-zA-Z0-9])*$` — smithy_query
    // query="operation" operation="CreatePresignedDomainUrl"): the shortest name, a
    // hyphenated one, a mixed-case one and the 63-character bound.
    let longest = format!("u{}", "s".repeat(62));
    let rows: Vec<(&str, String)> = vec![
        ("d-sentence0001", "u".to_string()),
        ("d-sentence0001", "absent-analyst".to_string()),
        ("d-sentence0002", "Absent-Analyst-9".to_string()),
        ("d-sentence0002", longest),
    ];
    for domain_id in ["d-sentence0001", "d-sentence0002"] {
        seed_studio_domain(&emulator, REGION, domain_id);
    }

    for (domain_id, name) in rows {
        let body = json!({ "DomainId": domain_id, "UserProfileName": &name });
        let subject = format!("UserProfile [{}] does not exist", user_profile_arn(REGION, domain_id, &name));
        let case = format!("{domain_id}/{name}");

        // The mint: the subject and no closing period.
        let (status, refused) = emulator.call("CreatePresignedDomainUrl", &body).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ResourceNotFound"),
            "case {case}: expected 400 ResourceNotFound, got {status} with {refused}"
        );
        let reported = message(&refused);
        assert_eq!(
            reported, subject,
            "case {case}: expected {subject:?}, got {reported:?}"
        );
        assert!(
            !reported.ends_with('.'),
            "case {case}: the mint's sentence carries no closing period, got {reported:?}"
        );

        // The profile's own reader: the same subject, closed with a period.
        let (status, refused) = emulator.call("DescribeUserProfile", &body).await;
        let expected = format!("{subject}.");
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ResourceNotFound"),
            "case {case}: expected 400 ResourceNotFound, got {status} with {refused}"
        );
        let reported = message(&refused);
        assert_eq!(
            reported, expected,
            "case {case}: expected {expected:?}, got {reported:?}"
        );
    }
}
