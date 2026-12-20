// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST, from a COLD START: the whole sequence a client that profiles a
//! dataset drives — create the bucket, stage the object, create the IAM role the job runs
//! as, create the dataset, create the profile job, start it, then poll how that run ended —
//! is served end to end, and `DescribeJobRun` reports the state the run's own work settled,
//! where the profile document was written, and serves that document at the key it names.
//!
//! A started run is IN FLIGHT for a span, so the run's end is waited for by polling for the
//! CONDITION (`crate::databrew_harness::poll_until_terminal`): nothing here waits for a
//! fixed time or asserts on the clock.
//!
//! What this suite adds over `crate::job_run_state_on_first_read` is the ROLE: the job is
//! created with a role this emulator's own IAM holds, trusting the DataBrew service
//! principal, so the create is served the first time it is made rather than refused as an
//! untrusted role — a client that has to retry a propagation refusal has spent its polling
//! budget before it can ask after its run at all.
//!
//! A `StopJobRun` of that finished run changes nothing and still answers the id it
//! addressed, so a client that stops a run it believed was in flight gets a no-op rather
//! than a moved completion.
//!
//! Driven over the emulator's own Amazon S3 and IAM mounted beside this service on one
//! engine — what `core/router` assembles.

use serde_json::{json, Value};

use crate::databrew_harness::{poll_until_terminal, Emulator};

/// The bucket the dataset is staged in and the profile is written to.
const BUCKET: &str = "brew-cold-start";

/// The trust policy a DataBrew data access role carries: the service principal DataBrew
/// assumes a job's role as.
fn databrew_trust() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": "databrew.amazonaws.com"},
            "Action": "sts:AssumeRole",
        }],
    })
}

#[tokio::test]
async fn a_cold_start_profile_run_is_answered_at_the_first_ask() {
    let emulator = Emulator::with_object_store_and_iam();
    emulator.given_bucket(BUCKET).await;
    emulator
        .given_object(
            BUCKET,
            "incoming/inventory.csv",
            "sku,qty,colour\na,1,red\nb,,blue\nc,3,\nd,4,green\n",
        )
        .await;
    let role_arn = emulator
        .given_role("brew-cold-start-role", &databrew_trust())
        .await;

    let dataset = emulator
        .call(
            "POST",
            "/datasets",
            Some(json!({
                "Name": "cold-ds",
                "Format": "CSV",
                "FormatOptions": {"Csv": {"Delimiter": ",", "HeaderRow": true}},
                "Input": {"S3InputDefinition": {"Bucket": BUCKET, "Key": "incoming/inventory.csv"}},
            })),
        )
        .await;
    assert_eq!(
        dataset.status, 200,
        "case \"the dataset\": expected 200, got {} {:?}",
        dataset.status, dataset.body
    );

    // The create is served the FIRST time, with the role this account's IAM holds: a role
    // DataBrew is trusted to assume is not an untrusted one.
    let created = emulator
        .call(
            "POST",
            "/profileJobs",
            Some(json!({
                "Name": "cold-job",
                "DatasetName": "cold-ds",
                "RoleArn": role_arn,
                "LogSubscription": "DISABLE",
                "OutputLocation": {"Bucket": BUCKET, "Key": "profiles/"},
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case \"the profile job\": expected 200 for a role DataBrew may assume, got {} {:?}",
        created.status, created.body
    );

    let started = emulator
        .call("POST", "/jobs/cold-job/startJobRun", None)
        .await;
    assert_eq!(
        started.status, 200,
        "case \"the start\": expected 200, got {} {:?}",
        started.status, started.body
    );
    let run_id = started.text("RunId");

    // The run is asked after until it has ended, and what it came to is the state its own
    // work settled.
    let run_uri = format!("/jobs/cold-job/jobRun/{run_id}");
    let asked = poll_until_terminal(&emulator, &run_uri).await;
    assert_eq!(
        asked.text("State"),
        "SUCCEEDED",
        "case \"one ask after the start\": expected the state the run's work settled, got {:?}",
        asked.body
    );
    assert_eq!(
        asked.text("RunId"),
        run_id,
        "case \"one ask after the start\": the read must report the started run, got {:?}",
        asked.body
    );
    assert_eq!(
        asked.text("JobName"),
        "cold-job",
        "case \"one ask after the start\": the run names its job, got {:?}",
        asked.body
    );
    assert_eq!(
        asked.text("DatasetName"),
        "cold-ds",
        "case \"one ask after the start\": the run names its dataset, got {:?}",
        asked.body
    );
    assert!(
        !asked.is_absent("CompletedOn"),
        "case \"one ask after the start\": a finished run reports when it completed, got {:?}",
        asked.body
    );
    let written_key = asked.member("Outputs")[0]["Location"]["Key"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        written_key.starts_with("profiles/") && written_key.ends_with(".json"),
        "case \"one ask after the start\": expected a .json key under \"profiles/\", got {:?}",
        asked.member("Outputs")
    );
    let document = emulator
        .object_text(BUCKET, &written_key)
        .await
        .unwrap_or_else(|| panic!("case \"the profile document\": nothing at {written_key:?}"));
    let profile: Value = serde_json::from_str(&document)
        .unwrap_or_else(|_| panic!("case \"the profile document\": not JSON, got {document}"));
    assert_eq!(
        profile["sampleSize"],
        json!(4),
        "case \"the profile document\": expected the dataset's four rows, got {profile}"
    );

    // The stop of a run that has already finished changes nothing and answers the id it
    // addressed.
    let stopped = emulator
        .call(
            "POST",
            &format!("/jobs/cold-job/jobRun/{run_id}/stopJobRun"),
            None,
        )
        .await;
    assert_eq!(
        stopped.text("RunId"),
        run_id,
        "case \"stopping a finished run\": the stop answers the id it addressed, got {:?}",
        stopped.body
    );
    let after = emulator.call("GET", &run_uri, None).await;
    for member in ["State", "CompletedOn", "ExecutionTime"] {
        assert_eq!(
            after.body[member], asked.body[member],
            "case \"stopping a finished run\": {member} must be left as the run's work left \
             it, got {:?}",
            after.body[member]
        );
    }
}
