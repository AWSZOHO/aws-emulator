// SPDX-License-Identifier: CC0-1.0

//! The ANSWER `CreateJob` serves: the HTTP status it is served with, and the members it
//! names the created job by.
//!
//! The rule under test: this API answers a create that minted a resource with HTTP 200 —
//! the status the recorded service answers and every other create of this model declares
//! (`smithy_query(query="operation",operation="CreateFarm,CreateQueue,CreateFleet")`
//! reports `code: 200`; `CreateJob`'s own `@http` binding declares 201, which the recorded
//! wire does not serve) — and it names the resource it created by its Amazon Resource Name
//! beside its id. That ARN carries this namespace's vendor field, the Region the request
//! was signed for, the account this emulator presents, and the `<type>/<id>` pairs that
//! nest the resource under its parents, exactly as the model's paths nest it.
//!
//! The rows of the table below differ along what that rule generalises over: the language
//! the template is written in, a request carrying no template at all, the parameters and
//! the description it carries, the bounds of `priority`, the run status the job is asked to
//! start in, a worker ceiling, a job copied from a source job rather than from a template,
//! tags stored with the job, and a retry of the same `clientToken`. None of them is what
//! decides the status or the ARN, which is the point: the answer is the operation's, not
//! one request's.
//!
//! The Region is a row dimension of its own ([`the_answered_arn_names_the_region_the_request_was_signed_for`]):
//! it is read off the request rather than fixed, so a create signed for another Region is
//! answered with an ARN in that Region.
//!
//! Every assertion is driven through a request on the harness the other suites use, so
//! routing, deserialization, constraint validation, the handler and serialization all run,
//! exactly as the router does in production.

use bytes::Bytes;
use serde_json::{json, Value};

use crate::farm_queue_job::{id_of, string_at, Emulator, DEFAULT_ACCESS_KEY_ID};
use crate::resource_tags::list_tags;

/// The Region [`Emulator::call`] signs every request for, and therefore the Region the ARNs
/// it is answered with name.
const REGION: &str = "us-east-1";

/// A second Region, to show the reported ARN follows the request rather than a constant.
const OTHER_REGION: &str = "us-west-2";

/// The `arnNamespace` this service publishes (`smithy_query(query="service_info")` reports
/// `awsService.arnNamespace: deadline`), which is the vendor field of its own ARNs.
const ARN_NAMESPACE: &str = "deadline";

/// A minimal OpenJD-shaped job template written in JSON, carrying `name` at the top level.
fn json_template(name: &str) -> String {
    json!({
        "specificationVersion": "jobtemplate-2023-09",
        "name": name,
        "steps": [],
    })
    .to_string()
}

/// The same template written in YAML.
fn yaml_template(name: &str) -> String {
    format!("specificationVersion: jobtemplate-2023-09\nname: {name}\nsteps: []\n")
}

/// The ARN a job of this farm's queue is named by, spelled out here rather than built
/// through the service's own construction: the fixed `arn:aws:deadline:` prefix and the
/// `farm/`, `queue/` and `job/` segment names, with the Region, the account this emulator
/// presents and the three ids filled in.
fn expected_job_arn(region: &str, farm_id: &str, queue_id: &str, job_id: &str) -> String {
    format!(
        "arn:aws:{ARN_NAMESPACE}:{region}:{}:farm/{farm_id}/queue/{queue_id}/job/{job_id}",
        engine::emulator_account_id()
    )
}

/// `CreateJob`'s path (`smithy_query(query="operation",operation="CreateJob")`:
/// `/2023-10-12/farms/{farmId}/queues/{queueId}/jobs`).
fn jobs_path(farm_id: &str, queue_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs")
}

/// `GetJob`'s path, which is the create's path plus the id it answered.
fn job_path(farm_id: &str, queue_id: &str, job_id: &str) -> String {
    format!("{}/{job_id}", jobs_path(farm_id, queue_id))
}

/// One `CreateJob` request signed for `region`.
///
/// [`Emulator::call`] signs every request for [`REGION`]; the Region of a reported ARN is
/// the one the request's SigV4 credential scope names, so the one suite that varies it
/// builds the request here and sends it through the same router.
async fn create_job_signed_for(
    emulator: &Emulator,
    region: &str,
    farm_id: &str,
    queue_id: &str,
    body: Value,
) -> (u16, Value) {
    let path = jobs_path(farm_id, queue_id);
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://deadline.{region}.amazonaws.com{path}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential={DEFAULT_ACCESS_KEY_ID}/20231012/{region}/deadline/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        )
        .header("host", format!("deadline.{region}.amazonaws.com"))
        .header("content-type", "application/json")
        .body(Bytes::from(
            serde_json::to_vec(&body).expect("serializable body"),
        ))
        .expect("valid request");
    emulator.send(request).await
}

/// The status, the id and the ARN one accepted create is answered with, with the whole rule
/// asserted on them: the status, the ARN's form, the job the id reads back as, and that the
/// ARN addresses that very job in this service's own tag plane.
async fn assert_the_answer(
    emulator: &Emulator,
    case: &str,
    region: &str,
    farm_id: &str,
    queue_id: &str,
    status: u16,
    answer: &Value,
) -> String {
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateJob to answer 200, got {status} with {answer}"
    );
    let job_id = id_of(answer, "jobId");
    let expected = expected_job_arn(region, farm_id, queue_id, &job_id);
    let reported = string_at(answer, "arn");
    assert_eq!(
        reported, expected,
        "case {case:?}: expected the created job's ARN {expected}, got {reported:?}"
    );

    let (read_status, read) = emulator.get(&job_path(farm_id, queue_id, &job_id)).await;
    assert_eq!(
        read_status, 200,
        "case {case:?}: expected GetJob to read the created job back, got {read_status} \
         with {read}"
    );
    assert_eq!(
        id_of(&read, "jobId"),
        job_id,
        "case {case:?}: expected GetJob to report the id the create answered, got {read}"
    );

    let (tag_status, tags) = list_tags(emulator, &reported).await;
    assert_eq!(
        tag_status, 200,
        "case {case:?}: expected the answered ARN {reported} to address the created job, \
         got {tag_status} with {tags}"
    );
    job_id
}

/// Every accepted `CreateJob` is served as 200 and names the created job by its ARN,
/// whatever the request carries.
#[tokio::test]
async fn every_accepted_create_job_answers_200_and_the_job_s_arn() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("answers").await;
    let queue_id = emulator.queue(&farm_id, "answers").await;
    // The job the copy row inherits its template from, created through the operation under
    // test, so a request that carries no template of its own still has work to copy.
    let source_job_id = emulator.job(&farm_id, &queue_id, "the-source", 50).await;

    let cases: Vec<(&str, Value)> = vec![
        (
            "a JSON template",
            json!({
                "priority": 50,
                "template": json_template("from-json"),
                "templateType": "JSON",
            }),
        ),
        (
            "a YAML template",
            json!({
                "priority": 50,
                "template": yaml_template("from-yaml"),
                "templateType": "YAML",
            }),
        ),
        (
            "no template at all, named by nameOverride",
            json!({"priority": 50, "nameOverride": "named-by-the-request"}),
        ),
        (
            "parameters and a description override",
            json!({
                "priority": 7,
                "template": json_template("with-parameters"),
                "templateType": "JSON",
                "parameters": {"Quality": {"string": "high"}},
                "descriptionOverride": "the row that carries parameters",
            }),
        ),
        (
            "the lowest priority, suspended on arrival",
            json!({
                "priority": 0,
                "template": json_template("suspended"),
                "templateType": "JSON",
                "targetTaskRunStatus": "SUSPENDED",
            }),
        ),
        (
            "the highest priority, with no worker ceiling",
            json!({
                "priority": 100,
                "template": json_template("unbounded"),
                "templateType": "JSON",
                "maxWorkerCount": -1,
            }),
        ),
        (
            "copied from a source job rather than a template",
            json!({"priority": 50, "sourceJobId": source_job_id}),
        ),
        (
            "tags stored with the job",
            json!({
                "priority": 50,
                "template": json_template("tagged"),
                "templateType": "JSON",
                "tags": {"team": "render"},
            }),
        ),
    ];

    let mut answered = Vec::new();
    for (case, body) in cases {
        let (status, answer) = emulator.post(&jobs_path(&farm_id, &queue_id), body).await;
        let job_id =
            assert_the_answer(&emulator, case, REGION, &farm_id, &queue_id, status, &answer).await;
        answered.push((case, job_id));
    }

    // Each row created a job of its own, so no row's answer is another's.
    for (index, (case, job_id)) in answered.iter().enumerate() {
        for (other_case, other_id) in &answered[index + 1..] {
            assert_ne!(
                job_id, other_id,
                "cases {case:?} and {other_case:?}: expected two creates to mint two jobs, \
                 both answered {job_id}"
            );
        }
    }
}

/// The tags a create stored are readable through the ARN that create answered: the ARN this
/// service REPORTS is the one its own tag plane resolves, not a second spelling of it.
#[tokio::test]
async fn the_answered_arn_addresses_the_job_the_create_stored() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("addressing").await;
    let queue_id = emulator.queue(&farm_id, "addressing").await;

    let (status, answer) = emulator
        .post(
            &jobs_path(&farm_id, &queue_id),
            json!({
                "priority": 50,
                "template": json_template("addressed"),
                "templateType": "JSON",
                "tags": {"team": "render", "shot": "0042"},
            }),
        )
        .await;
    let case = "a create carrying tags";
    assert_the_answer(&emulator, case, REGION, &farm_id, &queue_id, status, &answer).await;

    let arn = string_at(&answer, "arn");
    let (tag_status, tags) = list_tags(&emulator, &arn).await;
    assert_eq!(
        tag_status, 200,
        "case {case:?}: expected ListTagsForResource to answer 200, got {tag_status} with \
         {tags}"
    );
    assert_eq!(
        tags.get("tags"),
        Some(&json!({"team": "render", "shot": "0042"})),
        "case {case:?}: expected the tags the create stored under the ARN it answered, got \
         {tags}"
    );
}

/// A retry of the same `clientToken` answers the FIRST create's job — the same id and so
/// the same ARN — and is served with the same status.
#[tokio::test]
async fn a_retried_create_answers_the_first_job_s_id_and_arn() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("retries").await;
    let queue_id = emulator.queue(&farm_id, "retries").await;
    let path = jobs_path(&farm_id, &queue_id);
    let body = json!({
        "priority": 50,
        "template": json_template("retried"),
        "templateType": "JSON",
    });

    let (first_status, first) = emulator
        .call("POST", &path, Some(body.clone()), Some("one-token"))
        .await;
    let first_id = assert_the_answer(
        &emulator,
        "the first create",
        REGION,
        &farm_id,
        &queue_id,
        first_status,
        &first,
    )
    .await;

    let (retry_status, retry) = emulator
        .call("POST", &path, Some(body), Some("one-token"))
        .await;
    let retried_id = assert_the_answer(
        &emulator,
        "the retry of the same clientToken",
        REGION,
        &farm_id,
        &queue_id,
        retry_status,
        &retry,
    )
    .await;
    assert_eq!(
        retried_id, first_id,
        "case \"the retry of the same clientToken\": expected the first job's id {first_id}, \
         got {retried_id}"
    );
    assert_eq!(
        string_at(&retry, "arn"),
        string_at(&first, "arn"),
        "case \"the retry of the same clientToken\": expected the first job's ARN, got \
         {retry}"
    );
}

/// The Region the answered ARN names is the Region the request was signed for, not a fixed
/// one.
#[tokio::test]
async fn the_answered_arn_names_the_region_the_request_was_signed_for() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("regions").await;
    let queue_id = emulator.queue(&farm_id, "regions").await;

    for region in [REGION, OTHER_REGION] {
        let (status, answer) = create_job_signed_for(
            &emulator,
            region,
            &farm_id,
            &queue_id,
            json!({
                "priority": 50,
                "template": json_template(&format!("in-{region}")),
                "templateType": "JSON",
            }),
        )
        .await;
        let case = format!("a create signed for {region}");
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateJob to answer 200, got {status} with {answer}"
        );
        let job_id = id_of(&answer, "jobId");
        let expected = expected_job_arn(region, &farm_id, &queue_id, &job_id);
        let reported = string_at(&answer, "arn");
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the ARN {expected}, got {reported:?}"
        );
    }
}
