// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of WHICH jobs of the SHARED jobs store
//! (`service_common::iot_jobs`) this control plane may MUTATE on a caller's behalf, and of
//! the executions a CONTINUOUS job gains when a thing JOINS a group it targets.
//!
//! Both rules are about a record of the shared stores, so every case here drives the real
//! wire path of THIS service alone — `MultiServiceRouter::dispatch` over restJson1 signed
//! for the `iot` signing name — and the job another control plane owns is seeded into the
//! shared store exactly as the owning plane records one (`greengrass_deployment_id` set).
//! That a Greengrass V2 deployment is what SETS that marker, and that deleting the
//! deployment takes the job with it, needs two services and is pinned in
//! `core/router/tests/all/greengrass_deployment_iot_job.rs`.
//!
//! The rules under test:
//!
//! * a job whose lifecycle another control plane owns is READ here like any other, but
//!   never MUTATED here: every mutation — of the job or of one device's work under it — is
//!   refused `InvalidRequestException` (400) naming the job and the surface that manages
//!   it, and the job and its executions are left exactly as they stand, while the same
//!   mutation of a job this plane created itself is carried out;
//! * a `CONTINUOUS` job "may also be run on a thing when a change is detected in a target",
//!   so a thing that JOINS a group such a job targets gains a `QUEUED` execution of it,
//!   whichever call wrote the membership; a `SNAPSHOT` job, a terminal job, a job over
//!   another group and a thing in no group gain nothing.
//!
//! Each table spans the class the rule generalises over — every mutation the job surface
//! declares, both membership writers, each `targetSelection` and a terminal job — rather
//! than one recorded request.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use service_common::iot_job_executions::{JobExecutionStore, STATUS_QUEUED};
use service_common::iot_jobs::{IotJob, IotJobStore, JOB_STATUS_CANCELED, TARGET_SELECTION_CONTINUOUS};
use smithy_server_runtime::MultiServiceRouter;

/// The account id every emulated ARN carries (`emulator_server::EMULATOR_ACCOUNT_ID`).
const ACCOUNT_ID: &str = "000000000000";
/// The region the harness signs for.
const REGION: &str = "us-east-1";

/// The sentence this plane refuses a mutation of a job another control plane manages with,
/// as that plane words it.
fn managed_elsewhere_message(job_id: &str) -> String {
    format!(
        "The job {job_id} is fully managed by AWS IoT Greengrass Deployment. Please retry \
         the operation using management feature provided by AWS IoT Greengrass Deployment."
    )
}

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_code: String,
    body: Value,
}

impl Reply {
    fn text(&self, pointer: &str) -> String {
        self.body
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// The emulator under test: ONE shared engine with the IoT service mounted on it, with the
/// engine kept so a case can seed the SHARED jobs store the way another control plane
/// records a job it owns.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Reply {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(&value).expect("a request body serializes")
        });
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDTESTIOT/20260101/{REGION}/iot/aws4_request, \
             SignedHeaders=host, Signature=0000"
        );
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://iot.{REGION}.amazonaws.com{path}"))
            .header("authorization", authorization)
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let raw = response.into_body();
        let body = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_code,
            body,
        }
    }

    /// Create the thing or thing group `space`/`name` addresses, the prerequisite a job's
    /// targets and a membership both have.
    async fn ensure_registry_record(&self, space: &str, name: &str) {
        let created = self
            .call("POST", &format!("/{space}/{name}"), Some(json!({})))
            .await;
        assert!(
            created.status == 200 || created.error_code.starts_with("ResourceAlreadyExists"),
            "setup: creating {space}/{name} must succeed, got {} {:?}",
            created.status,
            created.body
        );
    }

    /// Record a job in the SHARED jobs store the way its creator does, optionally as a job
    /// another control plane OWNS.
    fn seed_job(
        &self,
        job_id: &str,
        targets: &[String],
        target_selection: Option<&str>,
        status: Option<&str>,
        owning_deployment: Option<&str>,
    ) {
        let mut job = IotJob::in_progress(
            job_id.to_string(),
            format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:job/{job_id}"),
            1_700_000_000,
        );
        job.targets = targets.to_vec();
        job.target_selection = target_selection.map(str::to_string);
        job.greengrass_deployment_id = owning_deployment.map(str::to_string);
        if let Some(status) = status {
            job.status = status.to_string();
        }
        let store = self.engine.state::<IotJobStore>();
        store
            .lock()
            .register(job)
            .unwrap_or_else(|refusal| panic!("seeding {job_id}: {refusal}"));
    }

    /// The status the SHARED execution store holds for (thing, job), or an empty string
    /// where it holds none — what a device polling the Jobs data plane would see.
    fn stored_execution_status(&self, thing_name: &str, job_id: &str) -> String {
        let store = self.engine.state::<JobExecutionStore>();
        let store = store.lock();
        store
            .execution_index(thing_name, job_id, None)
            .and_then(|index| store.record(thing_name, index))
            .map(|record| record.status.clone())
            .unwrap_or_default()
    }
}

/// The ARN of a thing group, as a job's `targets` entry names one.
fn thing_group_arn(name: &str) -> String {
    format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:thinggroup/{name}")
}

/// Every mutation of the job surface, as the request that performs it: the method, the path
/// under the job and the body it carries.
fn job_mutations(job_id: &str, thing_name: &str) -> Vec<(&'static str, &'static str, String, Option<Value>)> {
    vec![
        (
            "an unforced delete",
            "DELETE",
            format!("/jobs/{job_id}?force=false"),
            None,
        ),
        (
            "a forced delete",
            "DELETE",
            format!("/jobs/{job_id}?force=true"),
            None,
        ),
        (
            "a cancel",
            "PUT",
            format!("/jobs/{job_id}/cancel"),
            Some(json!({})),
        ),
        (
            "an update",
            "PATCH",
            format!("/jobs/{job_id}"),
            Some(json!({ "description": "rewritten" })),
        ),
        (
            "a retarget",
            "POST",
            format!("/jobs/{job_id}/targets"),
            Some(json!({ "targets": [thing_group_arn("ManagedJobGroup")] })),
        ),
        (
            "a cancel of one device's execution",
            "PUT",
            format!("/things/{thing_name}/jobs/{job_id}/cancel"),
            Some(json!({})),
        ),
        (
            "a delete of one device's execution",
            "DELETE",
            format!("/things/{thing_name}/jobs/{job_id}/executionNumber/1?force=true"),
            None,
        ),
    ]
}

/// RULE: a job whose lifecycle another control plane owns is read here like any other but
/// never mutated here — every mutation is refused `InvalidRequestException` (400) naming
/// the job and the surface that manages it, and nothing it would have written is written.
///
/// The rows differ along what the rule generalises over: the mutation attempted (both
/// delete forms, a cancel, an update, a retarget, and the two that address one device's
/// work under the job) — and the other side of the decision is the same mutation of a job
/// this plane owns, which is carried out.
#[tokio::test]
async fn a_job_another_plane_manages_is_not_mutated_here() {
    let emulator = Emulator::new();
    let group = "ManagedJobGroup";
    let member = "managed-job-member";
    emulator.ensure_registry_record("thing-groups", group).await;
    emulator.ensure_registry_record("things", member).await;

    // The job another plane owns, and one this plane owns, over the same group and the same
    // device — so the only difference between them is the ownership the record carries.
    let managed = "deployment-managed-job";
    let own = "caller-created-job";
    for job_id in [managed, own] {
        emulator.seed_job(
            job_id,
            &[thing_group_arn(group)],
            Some(TARGET_SELECTION_CONTINUOUS),
            None,
            (job_id == managed).then_some("d-0001"),
        );
        // The device's work under each job, as targeting a thing with a job creates it.
        let joined = emulator
            .call(
                "PUT",
                "/thing-groups/addThingToThingGroup",
                Some(json!({ "thingGroupName": group, "thingName": member })),
            )
            .await;
        assert_eq!(
            joined.status, 200,
            "setup: the membership must be written, got {} {:?}",
            joined.status, joined.body
        );
    }
    assert_eq!(
        (
            emulator.stored_execution_status(member, managed),
            emulator.stored_execution_status(member, own),
        ),
        (STATUS_QUEUED.to_string(), STATUS_QUEUED.to_string()),
        "setup: both jobs must have queued the device's work"
    );

    let expected = managed_elsewhere_message(managed);
    for (case, method, path, body) in job_mutations(managed, member) {
        let refused = emulator.call(method, &path, body).await;
        assert_eq!(
            (
                refused.status,
                refused.error_code.starts_with("InvalidRequestException"),
                refused.text("/message"),
            ),
            (400, true, expected.clone()),
            "case {case:?}: expected the managed-job refusal, got {} {:?} {:?}",
            refused.status,
            refused.error_code,
            refused.body
        );
        // Nothing the refusal would have written is written: the job is still reported and
        // the device still holds the work it was handed.
        let read = emulator.call("GET", &format!("/jobs/{managed}"), None).await;
        assert_eq!(
            (
                read.status,
                read.text("/job/status"),
                emulator.stored_execution_status(member, managed),
            ),
            (200, "IN_PROGRESS".to_string(), STATUS_QUEUED.to_string()),
            "case {case:?}: expected the job and its execution untouched, got {} {:?}",
            read.status,
            read.body
        );
    }

    // The other side of the decision: the same mutations against a job this plane OWNS.
    // Each row drives a fresh one, so what decides the answer is the ownership the record
    // carries and not the order the rows ran in: every mutation is carried out (200),
    // except the unforced delete of a job that has not reached a terminal status, which is
    // refused by the state rule this operation documents (409) — a DIFFERENT refusal from
    // the ownership one, and never worded as it.
    for (index, (case, method, _, body)) in job_mutations(own, member).into_iter().enumerate() {
        let own_id = format!("caller-job-{index}");
        emulator.seed_job(
            &own_id,
            &[thing_group_arn(group)],
            Some(TARGET_SELECTION_CONTINUOUS),
            None,
            None,
        );
        // Re-writing the membership hands the device this job's work, since the join
        // queues an execution of every continuous job the thing does not hold one of.
        emulator
            .call(
                "PUT",
                "/thing-groups/addThingToThingGroup",
                Some(json!({ "thingGroupName": group, "thingName": member })),
            )
            .await;
        let (_, _, path, _) = job_mutations(&own_id, member)
            .into_iter()
            .nth(index)
            .expect("the same table, addressed at the same row");
        let answered = emulator.call(method, &path, body).await;
        assert_ne!(
            answered.text("/message"),
            managed_elsewhere_message(&own_id),
            "case {case:?}: a job this plane owns is never refused as managed elsewhere, \
             got {:?}",
            answered.body
        );
        let unforced_delete = method == "DELETE" && path.ends_with("force=false");
        assert_eq!(
            answered.status,
            if unforced_delete { 409 } else { 200 },
            "case {case:?}: a job this plane owns is the caller's to change, got {} {:?}",
            answered.status,
            answered.body
        );
    }

    // …and the managed job is still exactly where it was through all of it, while the
    // caller's own job deletes and takes its executions with it.
    let deleted = emulator
        .call("DELETE", &format!("/jobs/{own}?force=true"), None)
        .await;
    let gone = emulator.call("GET", &format!("/jobs/{own}"), None).await;
    assert_eq!(
        (
            deleted.status,
            gone.status,
            emulator.stored_execution_status(member, own),
        ),
        (200, 404, String::new()),
        "case \"the caller's own job\": expected the delete to succeed and leave nothing, \
         got {:?} / {:?}",
        deleted.body,
        gone.body
    );
    let managed_read = emulator.call("GET", &format!("/jobs/{managed}"), None).await;
    assert_eq!(
        (
            managed_read.status,
            managed_read.text("/job/status"),
            emulator.stored_execution_status(member, managed),
        ),
        (200, "IN_PROGRESS".to_string(), STATUS_QUEUED.to_string()),
        "case \"the managed job at the end\": expected it untouched, got {} {:?}",
        managed_read.status,
        managed_read.body
    );
}

/// How the membership a case writes is written.
#[derive(Debug, Clone, Copy)]
enum Join {
    /// `AddThingToThingGroup`.
    AddThingToThingGroup,
    /// `UpdateThingGroupsForThing`, the bulk writer of the same relation.
    UpdateThingGroupsForThing,
    /// The thing is left out of every group.
    None,
}

/// One row of the join table: the case, the thing, the group it joins (where it joins one),
/// how it joins and whether it gains an execution of the continuous job over `Fleet`.
struct JoinCase {
    case: &'static str,
    thing: &'static str,
    group: &'static str,
    join: Join,
    gains_the_execution: bool,
}

/// RULE: a CONTINUOUS job's execution set follows group MEMBERSHIP — it "may also be run on
/// a thing when a change is detected in a target" — so a thing that joins a group such a
/// job targets gains a `QUEUED` execution of it; a snapshot job, a terminal job, a job over
/// another group and a thing in no group gain nothing.
///
/// The rows differ along what the rule generalises over: which call wrote the membership,
/// which group was joined, and whether the thing joined one at all. The jobs the rows are
/// driven against span the `targetSelection` values and a terminal job, so what decides is
/// the job's selection and status rather than the group.
#[tokio::test]
async fn a_thing_joining_a_group_gains_the_continuous_jobs_execution() {
    let emulator = Emulator::new();
    for group in ["Fleet", "OtherFleet"] {
        emulator.ensure_registry_record("thing-groups", group).await;
    }

    // (job id, the group it targets, its targetSelection, its status) — only the first is a
    // continuous, non-terminal job over `Fleet`, so only its executions follow membership.
    let jobs: [(&str, &str, Option<&str>, Option<&str>); 4] = [
        ("continuous-fleet", "Fleet", Some(TARGET_SELECTION_CONTINUOUS), None),
        ("snapshot-fleet", "Fleet", Some("SNAPSHOT"), None),
        ("unselected-fleet", "Fleet", None, None),
        (
            "cancelled-fleet",
            "Fleet",
            Some(TARGET_SELECTION_CONTINUOUS),
            Some(JOB_STATUS_CANCELED),
        ),
    ];
    for (job_id, group, target_selection, status) in jobs {
        emulator.seed_job(
            job_id,
            &[thing_group_arn(group)],
            target_selection,
            status,
            None,
        );
    }
    // A continuous job over the OTHER group, so joining `Fleet` is not joining every group.
    emulator.seed_job(
        "continuous-other",
        &[thing_group_arn("OtherFleet")],
        Some(TARGET_SELECTION_CONTINUOUS),
        None,
        None,
    );

    let rows: [JoinCase; 4] = [
        JoinCase {
            case: "a thing added to the targeted group",
            thing: "late-member",
            group: "Fleet",
            join: Join::AddThingToThingGroup,
            gains_the_execution: true,
        },
        JoinCase {
            case: "a thing whose group memberships are updated into the targeted group",
            thing: "updated-member",
            group: "Fleet",
            join: Join::UpdateThingGroupsForThing,
            gains_the_execution: true,
        },
        JoinCase {
            case: "a thing added to another group",
            thing: "other-group-member",
            group: "OtherFleet",
            join: Join::AddThingToThingGroup,
            gains_the_execution: false,
        },
        JoinCase {
            case: "a thing in no group at all",
            thing: "loner",
            group: "",
            join: Join::None,
            gains_the_execution: false,
        },
    ];

    for JoinCase {
        case,
        thing,
        group,
        join,
        gains_the_execution,
    } in rows
    {
        emulator.ensure_registry_record("things", thing).await;
        let written = match join {
            Join::AddThingToThingGroup => Some(
                emulator
                    .call(
                        "PUT",
                        "/thing-groups/addThingToThingGroup",
                        Some(json!({ "thingGroupName": group, "thingName": thing })),
                    )
                    .await,
            ),
            Join::UpdateThingGroupsForThing => Some(
                emulator
                    .call(
                        "PUT",
                        "/thing-groups/updateThingGroupsForThing",
                        Some(json!({ "thingName": thing, "thingGroupsToAdd": [group] })),
                    )
                    .await,
            ),
            Join::None => None,
        };
        if let Some(written) = written {
            assert_eq!(
                written.status, 200,
                "case {case:?}: the membership write must answer 200, got {} {:?}",
                written.status, written.body
            );
        }

        // The one job whose executions follow membership, read back through this plane.
        let execution = emulator
            .call("GET", &format!("/things/{thing}/jobs/continuous-fleet"), None)
            .await;
        if gains_the_execution {
            assert_eq!(
                (
                    execution.status,
                    execution.text("/execution/status"),
                    execution.text("/execution/thingArn"),
                ),
                (
                    200,
                    STATUS_QUEUED.to_string(),
                    format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:thing/{thing}"),
                ),
                "case {case:?}: expected a {STATUS_QUEUED} execution of the continuous job, \
                 got {} {:?}",
                execution.status,
                execution.body
            );
        } else {
            assert_eq!(
                (
                    execution.status,
                    execution.error_code.as_str(),
                    execution.text("/message"),
                ),
                (
                    404,
                    "ResourceNotFoundException",
                    format!(
                        "Job execution for thing {thing} cannot be found within job \
                         continuous-fleet."
                    ),
                ),
                "case {case:?}: expected the modelled 404 and its sentence, got {} {:?}",
                execution.status,
                execution.body
            );
        }

        // Every other job over the joined group gains nothing: a snapshot job's targets are
        // the ones its create named, a job whose create named no selection says nothing
        // about either, and a cancelled job rolls out to nothing further.
        for other in ["snapshot-fleet", "unselected-fleet", "cancelled-fleet"] {
            assert_eq!(
                emulator.stored_execution_status(thing, other),
                String::new(),
                "case {case:?}: {other:?} must hand {thing:?} no work"
            );
        }
    }
}
