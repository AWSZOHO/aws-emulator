// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the Amazon Resource Name an answer that reports a resource of
//! AWS Deadline Cloud names.
//!
//! The rule under test: every create, read and listing that reports a farm, fleet, queue,
//! job, worker, budget or license endpoint names that resource's own ARN — the fixed
//! `arn:aws:deadline:` prefix and the `farm/`, `fleet/`, `queue/`, `job/`, `worker/`,
//! `budget/` and `license-endpoint/` segments,
//! with the Region the call was signed for, the one account this emulator presents and the
//! ids the resource's own path names, nested exactly as the model's URIs nest it. The three
//! answers about one resource name the SAME ARN, and that ARN ADDRESSES the resource: the
//! tagging plane, which resolves a `resourceArn` to a stored record, reaches that resource
//! through it and reaches no other.
//!
//! The rows of each table differ along what the rule generalises over: the KIND of resource
//! reported (all seven), its DEPTH in the hierarchy (a license endpoint that hangs off
//! nothing, a farm, a fleet or queue or budget of a farm, a job of a queue and a worker of a
//! fleet), the PARENT it hangs under (two farms, each with children of its own) and, in its
//! own test, the REGION the call is signed for.
//!
//! The harness (`Emulator`), the fleet helpers and the tagging calls are the ones the other
//! suites drive the service with, so every call goes through routing, deserialization,
//! constraint validation, the handler and serialization, exactly as the router does in
//! production.

use serde_json::{json, Value};

use crate::farm_queue_job::{string_at, Emulator};
use crate::fleet::{create_fleet_path, customer_managed, get_fleet_path, ROLE_ARN};
use crate::get_session_action::template;
use crate::resource_tags::{deadline_arn_in, list_tags, tag_resource};
use crate::worker::{create_worker_path, get_worker_path, SIGNED_REGION};

/// The collection path of the farm resource (`smithy_query(query="operation",
/// operation="CreateFarm")`: `/2023-10-12/farms`).
fn farms_path() -> String {
    "/2023-10-12/farms".to_string()
}

fn farm_path(farm_id: &str) -> String {
    format!("{}/{farm_id}", farms_path())
}

fn queues_path(farm_id: &str) -> String {
    format!("{}/queues", farm_path(farm_id))
}

fn queue_path(farm_id: &str, queue_id: &str) -> String {
    format!("{}/{queue_id}", queues_path(farm_id))
}

fn jobs_path(farm_id: &str, queue_id: &str) -> String {
    format!("{}/jobs", queue_path(farm_id, queue_id))
}

fn job_path(farm_id: &str, queue_id: &str, job_id: &str) -> String {
    format!("{}/{job_id}", jobs_path(farm_id, queue_id))
}

fn budgets_path(farm_id: &str) -> String {
    format!("{}/budgets", farm_path(farm_id))
}

fn budget_path(farm_id: &str, budget_id: &str) -> String {
    format!("{}/{budget_id}", budgets_path(farm_id))
}

/// The collection path of the license-endpoint resource (`smithy_query(query="operation",
/// operation="CreateLicenseEndpoint")`: `/2023-10-12/license-endpoints`), which hangs off no
/// parent at all.
fn license_endpoints_path() -> String {
    "/2023-10-12/license-endpoints".to_string()
}

fn license_endpoint_path(license_endpoint_id: &str) -> String {
    format!("{}/{license_endpoint_id}", license_endpoints_path())
}

/// `POST /2023-10-12/batch-get-job`, from `smithy_query(query="operation",
/// operation="BatchGetJob")`.
fn batch_get_job_path() -> String {
    "/2023-10-12/batch-get-job".to_string()
}

/// One answer that reports a resource, and the ARN every answer about it has to name.
struct Reported {
    /// What this row varies, for the assertion messages.
    case: &'static str,
    /// The member the resource's own id travels under.
    id_member: &'static str,
    id: String,
    /// The hierarchical path the resource field of its ARN spells.
    resource_path: String,
    /// Where the single resource is read.
    read_path: String,
    /// Where its parent's listing of that kind is read.
    list_path: String,
    /// The member the listing reports the summaries under.
    list_member: &'static str,
    /// The create's own answer, kept so the ARN it named is asserted too.
    created: Value,
}

impl Reported {
    /// The ARN every answer about this resource names, for a call signed for `region`.
    fn expected_arn(&self, region: &str) -> String {
        deadline_arn_in(region, &self.resource_path)
    }
}

/// Make one resource and return the create's answer, failing the test if it did not succeed.
async fn created(emulator: &Emulator, what: &str, path: &str, body: Value) -> Value {
    let (status, answer) = emulator.post(path, body).await;
    assert_eq!(
        status, 200,
        "creating {what}: expected 200, got {status} with {answer}"
    );
    answer
}

/// A farm with a fleet, a queue, a job of that queue, a worker of that fleet and a budget
/// tracking that queue — a second farm with a fleet and a queue of its own, so every row
/// nests under its OWN parent — and, beside them, a license endpoint, which hangs off nothing
/// and belongs to the account.
async fn reported_resources(emulator: &Emulator) -> Vec<Reported> {
    let mut reported = Vec::new();
    for (case, vpc_id) in [
        ("a license endpoint of the account", "vpc-0123456789abcdef0"),
        ("a second license endpoint", "vpc-0123456789abcdef1"),
    ] {
        let license_endpoint = created(
            emulator,
            "a license endpoint",
            &license_endpoints_path(),
            json!({
                "vpcId": vpc_id,
                "subnetIds": ["subnet-0123456789abcdef0"],
                "securityGroupIds": ["sg-0123456789abcdef0"],
            }),
        )
        .await;
        let license_endpoint_id = string_at(&license_endpoint, "licenseEndpointId");
        reported.push(Reported {
            case,
            id_member: "licenseEndpointId",
            id: license_endpoint_id.clone(),
            resource_path: format!("license-endpoint/{license_endpoint_id}"),
            read_path: license_endpoint_path(&license_endpoint_id),
            list_path: license_endpoints_path(),
            list_member: "licenseEndpoints",
            created: license_endpoint,
        });
    }
    for (farm_case, label, with_children) in [
        ("a farm", "arn-reported", true),
        ("a second farm", "arn-reported-sibling", false),
    ] {
        let farm = created(
            emulator,
            "a farm",
            &farms_path(),
            json!({"displayName": label}),
        )
        .await;
        let farm_id = string_at(&farm, "farmId");

        let fleet = created(
            emulator,
            "a fleet",
            &create_fleet_path(&farm_id),
            json!({
                "displayName": format!("{label}-fleet"),
                "roleArn": ROLE_ARN,
                "maxWorkerCount": 4,
                "configuration": customer_managed("LINUX", "x86_64", json!({})),
            }),
        )
        .await;
        let fleet_id = string_at(&fleet, "fleetId");

        let queue = created(
            emulator,
            "a queue",
            &queues_path(&farm_id),
            json!({"displayName": format!("{label}-queue")}),
        )
        .await;
        let queue_id = string_at(&queue, "queueId");

        reported.push(Reported {
            case: farm_case,
            id_member: "farmId",
            id: farm_id.clone(),
            resource_path: format!("farm/{farm_id}"),
            read_path: farm_path(&farm_id),
            list_path: farms_path(),
            list_member: "farms",
            created: farm,
        });
        reported.push(Reported {
            case: "a fleet of a farm",
            id_member: "fleetId",
            id: fleet_id.clone(),
            resource_path: format!("farm/{farm_id}/fleet/{fleet_id}"),
            read_path: get_fleet_path(&farm_id, &fleet_id),
            list_path: create_fleet_path(&farm_id),
            list_member: "fleets",
            created: fleet,
        });
        reported.push(Reported {
            case: "a queue of a farm",
            id_member: "queueId",
            id: queue_id.clone(),
            resource_path: format!("farm/{farm_id}/queue/{queue_id}"),
            read_path: queue_path(&farm_id, &queue_id),
            list_path: queues_path(&farm_id),
            list_member: "queues",
            created: queue,
        });

        if !with_children {
            continue;
        }

        let job = created(
            emulator,
            "a job",
            &jobs_path(&farm_id, &queue_id),
            json!({
                "template": template("arn-reported-job", 2),
                "templateType": "JSON",
                "priority": 50,
            }),
        )
        .await;
        let job_id = string_at(&job, "jobId");
        reported.push(Reported {
            case: "a job of a queue",
            id_member: "jobId",
            id: job_id.clone(),
            resource_path: format!("farm/{farm_id}/queue/{queue_id}/job/{job_id}"),
            read_path: job_path(&farm_id, &queue_id, &job_id),
            list_path: jobs_path(&farm_id, &queue_id),
            list_member: "jobs",
            created: job,
        });

        let worker = created(
            emulator,
            "a worker",
            &create_worker_path(&farm_id, &fleet_id),
            json!({}),
        )
        .await;
        let worker_id = string_at(&worker, "workerId");
        reported.push(Reported {
            case: "a worker of a fleet",
            id_member: "workerId",
            id: worker_id.clone(),
            resource_path: format!("farm/{farm_id}/fleet/{fleet_id}/worker/{worker_id}"),
            read_path: get_worker_path(&farm_id, &fleet_id, &worker_id),
            list_path: create_worker_path(&farm_id, &fleet_id),
            list_member: "workers",
            created: worker,
        });

        let budget = created(
            emulator,
            "a budget",
            &budgets_path(&farm_id),
            json!({
                "displayName": format!("{label}-budget"),
                "description": "a budget",
                "usageTrackingResource": {"queueId": queue_id},
                "approximateDollarLimit": 100.0,
                "actions": [{
                    "type": "STOP_SCHEDULING_AND_COMPLETE_TASKS",
                    "thresholdPercentage": 80.0,
                }],
                "schedule": {"fixed": {
                    "startTime": "2026-01-01T00:00:00Z",
                    "endTime": "2026-02-01T00:00:00Z",
                }},
            }),
        )
        .await;
        let budget_id = string_at(&budget, "budgetId");
        reported.push(Reported {
            case: "a budget of a farm",
            id_member: "budgetId",
            id: budget_id.clone(),
            resource_path: format!("farm/{farm_id}/budget/{budget_id}"),
            read_path: budget_path(&farm_id, &budget_id),
            list_path: budgets_path(&farm_id),
            list_member: "budgets",
            created: budget,
        });
    }
    reported
}

/// The summary `resource` has in its parent's listing, read through `region`.
async fn listed_summary(emulator: &Emulator, region: &str, resource: &Reported) -> Value {
    let (status, body) = emulator.get_signed_for(region, &resource.list_path).await;
    assert_eq!(
        status, 200,
        "case {:?}: expected the listing at {} to answer 200, got {status} with {body}",
        resource.case, resource.list_path
    );
    let summaries = body[resource.list_member]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: expected a {} list in {body}",
                resource.case, resource.list_member
            )
        })
        .clone();
    summaries
        .iter()
        .find(|item| item.get(resource.id_member).and_then(Value::as_str) == Some(&resource.id))
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: expected {} among {summaries:?}",
                resource.case, resource.id
            )
        })
        .clone()
}

#[tokio::test]
async fn every_create_read_and_listing_names_the_resources_own_arn() {
    let emulator = Emulator::new();
    let reported = reported_resources(&emulator).await;

    for resource in &reported {
        let want = resource.expected_arn(SIGNED_REGION);
        let case = resource.case;
        assert_eq!(
            resource.created.get("arn").and_then(Value::as_str),
            Some(want.as_str()),
            "case {case:?}: expected the create to name the resource's own ARN, got {}",
            resource.created
        );

        let (status, read) = emulator.get(&resource.read_path).await;
        assert_eq!(
            (status, read.get("arn").and_then(Value::as_str)),
            (200, Some(want.as_str())),
            "case {case:?}: expected the read of the one resource to name the same ARN, got \
             {read}"
        );

        let summary = listed_summary(&emulator, SIGNED_REGION, resource).await;
        assert_eq!(
            summary.get("arn").and_then(Value::as_str),
            Some(want.as_str()),
            "case {case:?}: expected the listing to name the same ARN, got {summary}"
        );
    }

    // One ARN per resource: no two of them — not even two resources of the same kind under
    // different farms — are reported under the same name.
    let mut arns: Vec<String> = reported
        .iter()
        .map(|resource| resource.expected_arn(SIGNED_REGION))
        .collect();
    let reported_count = arns.len();
    arns.sort();
    arns.dedup();
    assert_eq!(
        arns.len(),
        reported_count,
        "expected one ARN per reported resource, got {arns:?}"
    );
}

#[tokio::test]
async fn the_arn_an_answer_names_carries_the_region_the_call_was_signed_for() {
    let emulator = Emulator::new();
    let reported = reported_resources(&emulator).await;

    // The rows are Regions of this partition: the one the creates were signed for and two
    // others, read through the same store, because the Region an answer stamps comes from
    // the call that asked rather than from the one that created the resource.
    for region in [SIGNED_REGION, "eu-west-2", "ap-southeast-2"] {
        for resource in &reported {
            let want = resource.expected_arn(region);
            let case = resource.case;
            let (status, read) = emulator
                .get_signed_for(region, &resource.read_path)
                .await;
            assert_eq!(
                (status, read.get("arn").and_then(Value::as_str)),
                (200, Some(want.as_str())),
                "case {case:?} in {region}: expected the read to name the ARN of that Region, \
                 got {read}"
            );

            let summary = listed_summary(&emulator, region, resource).await;
            assert_eq!(
                summary.get("arn").and_then(Value::as_str),
                Some(want.as_str()),
                "case {case:?} in {region}: expected the listing to name the ARN of that \
                 Region, got {summary}"
            );
        }
    }
}

#[tokio::test]
async fn the_arn_an_answer_names_addresses_that_resource() {
    let emulator = Emulator::new();
    let reported = reported_resources(&emulator).await;

    // The ARN reported for a resource is the ARN of that resource: the tagging plane, which
    // resolves a `resourceArn` to a stored record, reaches it through that value — and
    // reaches no other resource, so what was written is read back on exactly one of them.
    for resource in &reported {
        let arn = string_at(&resource.created, "arn");
        let (status, answer) = tag_resource(
            &emulator,
            &arn,
            json!({"tags": {"addressed-by": resource.id.clone()}}),
        )
        .await;
        assert_eq!(
            status, 204,
            "case {:?}: expected TagResource through the reported ARN to answer its modelled \
             204, got {status} with {answer}",
            resource.case
        );
    }
    for resource in &reported {
        let arn = string_at(&resource.created, "arn");
        let (status, body) = list_tags(&emulator, &arn).await;
        assert_eq!(
            (status, body.get("tags")),
            (200, Some(&json!({"addressed-by": resource.id.clone()}))),
            "case {:?}: expected the ARN to resolve to the resource it was reported for, got \
             {status} with {body}",
            resource.case
        );
    }
}

#[tokio::test]
async fn a_batch_read_of_jobs_names_the_same_arn_the_single_read_does() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("batch arns").await;
    let queue_id = emulator.queue(&farm_id, "batch arns").await;

    // The rows differ along the count of jobs the batch asks about and along which queue
    // they hang under, because the ARN of each item is built from the identifier that item
    // was asked for.
    let other_queue_id = emulator.queue(&farm_id, "batch arns elsewhere").await;
    let mut wanted: Vec<(String, String, String)> = Vec::new();
    for (queue, name) in [
        (&queue_id, "first"),
        (&queue_id, "second"),
        (&other_queue_id, "elsewhere"),
    ] {
        let job = created(
            &emulator,
            "a job",
            &jobs_path(&farm_id, queue),
            json!({
                "template": template(name, 1),
                "templateType": "JSON",
                "priority": 50,
            }),
        )
        .await;
        let job_id = string_at(&job, "jobId");
        let arn = deadline_arn_in(
            SIGNED_REGION,
            &format!("farm/{farm_id}/queue/{queue}/job/{job_id}"),
        );
        assert_eq!(
            job.get("arn").and_then(Value::as_str),
            Some(arn.as_str()),
            "expected the create of {name} to name the job's own ARN, got {job}"
        );
        wanted.push((queue.clone(), job_id, arn));
    }

    for count in 1..=wanted.len() {
        let asked = &wanted[..count];
        let identifiers: Vec<Value> = asked
            .iter()
            .map(|(queue_id, job_id, _)| {
                json!({"farmId": farm_id, "queueId": queue_id, "jobId": job_id})
            })
            .collect();
        let (status, body) = emulator
            .post(&batch_get_job_path(), json!({"identifiers": identifiers}))
            .await;
        assert_eq!(
            status, 200,
            "case {count} identifiers: expected BatchGetJob to answer 200, got {status} with \
             {body}"
        );
        let items = body["jobs"]
            .as_array()
            .unwrap_or_else(|| panic!("case {count} identifiers: expected a jobs list in {body}"))
            .clone();
        let named: Vec<Option<&str>> = items
            .iter()
            .map(|item| item.get("arn").and_then(Value::as_str))
            .collect();
        let expected: Vec<Option<&str>> = asked
            .iter()
            .map(|(_, _, arn)| Some(arn.as_str()))
            .collect();
        assert_eq!(
            named, expected,
            "case {count} identifiers: expected each item to name its own job's ARN, got {items:?}"
        );

        for (queue_id, job_id, arn) in asked {
            let (status, read) = emulator.get(&job_path(&farm_id, queue_id, job_id)).await;
            assert_eq!(
                (status, read.get("arn").and_then(Value::as_str)),
                (200, Some(arn.as_str())),
                "case {count} identifiers: expected the single read of {job_id} to name the \
                 same ARN, got {read}"
            );
        }
    }
}
