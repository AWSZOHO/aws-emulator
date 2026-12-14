// SPDX-License-Identifier: CC0-1.0

//! The HTTP STATUS this service answers a CREATE with, over every create it serves.
//!
//! The rule under test: a create of this API that minted a resource is answered with HTTP
//! 200 — the code the model's `@http` binding declares for each of its creates
//! (`smithy_query(query="operation",operation="CreateFarm,CreateQueue,CreateFleet,CreateWorker,CreateStorageProfile,CreateLimit,CreateBudget,CreateQueueEnvironment,CreateQueueFleetAssociation,CreateQueueLimitAssociation")`
//! reports `code: 200` for every one of them, and the recorded wire answers the same for
//! `CreateJob`, whose own on-disk binding still declares the stale 201; see `SUCCESS_STATUS`
//! in `src/ops/create_job.rs`) — and the status belongs to the OPERATION, so it does not
//! move with the resource type created, the parent the resource is nested under, the request
//! body or the HTTP method the model binds the create to. A create this service REFUSES keeps
//! its own modelled status instead, so the 200 is a success status rather than a blanket
//! answer.
//!
//! Why it is worth pinning: 200 and 201 are different success codes to any client that
//! switches on the exact code, and a create whose status drifts from the one every other
//! create of the same service answers is invisible to a check that only asks for "some 2xx".
//!
//! The rows span what the rule generalises over: each resource type this service can create
//! (farm, queue, fleet, worker, storage profile, limit, budget, queue environment, job) and
//! each association it can create (queue-fleet, queue-limit), which between them cover a
//! create at the top of the API and creates nested one, two and three levels down, creates
//! bound to `POST` and to `PUT`, creates whose modelled output names a minted id and creates
//! whose modelled output is empty. Every created resource is then read back through its own
//! reader, so the status is asserted of a create that really did mint something.
//!
//! Every assertion is driven through a request on the harness the other suites use, so
//! routing, deserialization, constraint validation, the handler and serialization all run,
//! exactly as the router does in production.

use serde_json::{json, Value};

use crate::farm_queue_job::{absent_id, error_code, is_resource_id, string_at, Emulator};
use crate::fleet::{customer_managed, ROLE_ARN};

/// The status this service answers a create that minted a resource with.
const CREATE_STATUS: u16 = 200;

/// The status a read of an existing resource is answered with, from the `@http` binding of
/// every `Get*` of this model (`code: 200`).
const READ_STATUS: u16 = 200;

/// A job template written in JSON, carrying the job's name at the top level.
fn job_template(name: &str) -> String {
    json!({
        "specificationVersion": "jobtemplate-2023-09",
        "name": name,
        "steps": [],
    })
    .to_string()
}

/// A queue-environment template naming the environment it describes.
fn environment_template(name: &str) -> String {
    json!({
        "specificationVersion": "environment-2023-09",
        "environment": {"name": name, "variables": {"SEAT": "1"}},
    })
    .to_string()
}

/// Drive one create and return the id it minted.
///
/// `minted` names the member the answer reports the new resource by and the prefix its
/// modelled id pattern fixes; it is `None` for a create whose modelled output structure is
/// empty, as both association creates are.
async fn create(
    emulator: &Emulator,
    operation: &str,
    method: &str,
    path: &str,
    body: Value,
    minted: Option<(&str, &str)>,
) -> Option<String> {
    let (status, answer) = emulator.call(method, path, Some(body), None).await;
    assert_eq!(
        status, CREATE_STATUS,
        "case {operation:?}: expected HTTP {CREATE_STATUS} from {method} {path}, got {status} \
         with {answer}"
    );
    minted.map(|(member, prefix)| {
        let id = string_at(&answer, member);
        assert!(
            is_resource_id(&id, prefix),
            "case {operation:?}: expected {member} to be a minted id of the modelled form \
             ^{prefix}-[0-9a-f]{{32}}$, got {id:?}"
        );
        id
    })
}

/// Read a created resource back through its own reader and check it reports the members
/// `expected` names, so the create under test is known to have minted something.
async fn read_back(emulator: &Emulator, operation: &str, path: &str, expected: &[(&str, &str)]) {
    let (status, body) = emulator.get(path).await;
    assert_eq!(
        status, READ_STATUS,
        "case {operation:?}: expected the created resource to be readable at GET {path} with \
         HTTP {READ_STATUS}, got {status} with {body}"
    );
    for (member, value) in expected {
        let actual = string_at(&body, member);
        assert_eq!(
            &actual, value,
            "case {operation:?}: expected {member} of GET {path} to be {value:?}, got \
             {actual:?} in {body}"
        );
    }
}

#[tokio::test]
async fn every_create_answers_the_status_this_service_serves_a_minted_resource_with() {
    let emulator = Emulator::new();
    let name = "create status";

    // A farm: the create at the top of this API.
    let farm_id = create(
        &emulator,
        "CreateFarm",
        "POST",
        "/2023-10-12/farms",
        json!({"displayName": name}),
        Some(("farmId", "farm")),
    )
    .await
    .expect("CreateFarm mints a farm id");
    read_back(
        &emulator,
        "CreateFarm",
        &format!("/2023-10-12/farms/{farm_id}"),
        &[("farmId", &farm_id), ("displayName", name)],
    )
    .await;

    // A queue of that farm.
    let queues = format!("/2023-10-12/farms/{farm_id}/queues");
    let queue_id = create(
        &emulator,
        "CreateQueue",
        "POST",
        &queues,
        json!({"displayName": name}),
        Some(("queueId", "queue")),
    )
    .await
    .expect("CreateQueue mints a queue id");
    read_back(
        &emulator,
        "CreateQueue",
        &format!("{queues}/{queue_id}"),
        &[("queueId", &queue_id), ("displayName", name)],
    )
    .await;

    // A fleet of the same farm, whose create carries a whole configuration union.
    let fleets = format!("/2023-10-12/farms/{farm_id}/fleets");
    let fleet_id = create(
        &emulator,
        "CreateFleet",
        "POST",
        &fleets,
        json!({
            "displayName": name,
            "roleArn": ROLE_ARN,
            "maxWorkerCount": 4,
            "configuration": customer_managed("LINUX", "x86_64", json!({})),
        }),
        Some(("fleetId", "fleet")),
    )
    .await
    .expect("CreateFleet mints a fleet id");
    read_back(
        &emulator,
        "CreateFleet",
        &format!("{fleets}/{fleet_id}"),
        &[("fleetId", &fleet_id), ("displayName", name)],
    )
    .await;

    // A worker of that fleet, whose create carries no required member at all.
    let workers = format!("{fleets}/{fleet_id}/workers");
    let worker_id = create(
        &emulator,
        "CreateWorker",
        "POST",
        &workers,
        json!({}),
        Some(("workerId", "worker")),
    )
    .await
    .expect("CreateWorker mints a worker id");
    read_back(
        &emulator,
        "CreateWorker",
        &format!("{workers}/{worker_id}"),
        &[("workerId", &worker_id), ("fleetId", &fleet_id)],
    )
    .await;

    // A storage profile of the farm.
    let profiles = format!("/2023-10-12/farms/{farm_id}/storage-profiles");
    let storage_profile_id = create(
        &emulator,
        "CreateStorageProfile",
        "POST",
        &profiles,
        // `osFamily` is a modelled enum value of `StorageProfileOperatingSystemFamily`.
        json!({"displayName": name, "osFamily": "LINUX"}),
        Some(("storageProfileId", "sp")),
    )
    .await
    .expect("CreateStorageProfile mints a storage profile id");
    read_back(
        &emulator,
        "CreateStorageProfile",
        &format!("{profiles}/{storage_profile_id}"),
        &[
            ("storageProfileId", &storage_profile_id),
            ("osFamily", "LINUX"),
        ],
    )
    .await;

    // A limit of the farm.
    let limits = format!("/2023-10-12/farms/{farm_id}/limits");
    let limit_id = create(
        &emulator,
        "CreateLimit",
        "POST",
        &limits,
        json!({
            "displayName": name,
            "amountRequirementName": "amount.limit_seats",
            "maxCount": 5,
        }),
        Some(("limitId", "limit")),
    )
    .await
    .expect("CreateLimit mints a limit id");
    read_back(
        &emulator,
        "CreateLimit",
        &format!("{limits}/{limit_id}"),
        &[("limitId", &limit_id), ("displayName", name)],
    )
    .await;

    // A budget tracking that queue's usage.
    let budgets = format!("/2023-10-12/farms/{farm_id}/budgets");
    let budget_id = create(
        &emulator,
        "CreateBudget",
        "POST",
        &budgets,
        json!({
            "displayName": name,
            "usageTrackingResource": {"queueId": queue_id},
            "approximateDollarLimit": 100.0,
            "actions": [{
                "type": "STOP_SCHEDULING_AND_COMPLETE_TASKS",
                "thresholdPercentage": 80.0,
            }],
            // Two fixed instants, so the schedule depends on nothing the clock does while
            // the test runs.
            "schedule": {"fixed": {
                "startTime": "2020-01-01T00:00:00Z",
                "endTime": "2030-01-01T00:00:00Z",
            }},
        }),
        Some(("budgetId", "budget")),
    )
    .await
    .expect("CreateBudget mints a budget id");
    read_back(
        &emulator,
        "CreateBudget",
        &format!("{budgets}/{budget_id}"),
        &[("budgetId", &budget_id), ("displayName", name)],
    )
    .await;

    // A queue environment: a create nested two levels down, carrying a template.
    let environments = format!("{queues}/{queue_id}/environments");
    let environment_id = create(
        &emulator,
        "CreateQueueEnvironment",
        "POST",
        &environments,
        json!({
            "priority": 50,
            "templateType": "JSON",
            "template": environment_template("seats"),
        }),
        Some(("queueEnvironmentId", "queueenv")),
    )
    .await
    .expect("CreateQueueEnvironment mints a queue environment id");
    read_back(
        &emulator,
        "CreateQueueEnvironment",
        &format!("{environments}/{environment_id}"),
        &[
            ("queueEnvironmentId", &environment_id),
            ("name", "seats"),
            ("templateType", "JSON"),
        ],
    )
    .await;

    // The queue-fleet association: a create bound to PUT whose modelled output is empty, so
    // the status is the whole of its answer.
    let queue_fleet = format!("/2023-10-12/farms/{farm_id}/queue-fleet-associations");
    assert!(
        create(
            &emulator,
            "CreateQueueFleetAssociation",
            "PUT",
            &queue_fleet,
            json!({"queueId": queue_id, "fleetId": fleet_id}),
            None,
        )
        .await
        .is_none(),
        "CreateQueueFleetAssociation names no minted id"
    );
    read_back(
        &emulator,
        "CreateQueueFleetAssociation",
        &format!("{queue_fleet}/{queue_id}/{fleet_id}"),
        &[("queueId", &queue_id), ("fleetId", &fleet_id)],
    )
    .await;

    // The queue-limit association, the other create of this API with an empty output.
    let queue_limit = format!("/2023-10-12/farms/{farm_id}/queue-limit-associations");
    assert!(
        create(
            &emulator,
            "CreateQueueLimitAssociation",
            "PUT",
            &queue_limit,
            json!({"queueId": queue_id, "limitId": limit_id}),
            None,
        )
        .await
        .is_none(),
        "CreateQueueLimitAssociation names no minted id"
    );
    read_back(
        &emulator,
        "CreateQueueLimitAssociation",
        &format!("{queue_limit}/{queue_id}/{limit_id}"),
        &[("queueId", &queue_id), ("limitId", &limit_id)],
    )
    .await;

    // A job of that queue: the create whose on-disk `@http` binding is the stale 201, which
    // the recorded wire and every other create of this API answer as 200.
    let jobs = format!("{queues}/{queue_id}/jobs");
    let job_id = create(
        &emulator,
        "CreateJob",
        "POST",
        &jobs,
        json!({
            "template": job_template("a render"),
            "templateType": "JSON",
            "priority": 50,
        }),
        Some(("jobId", "job")),
    )
    .await
    .expect("CreateJob mints a job id");
    read_back(
        &emulator,
        "CreateJob",
        &format!("{jobs}/{job_id}"),
        &[("jobId", &job_id), ("name", "a render")],
    )
    .await;
}

/// One create this service refuses, and the answer its own model declares for that refusal.
struct Refused {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Value,
    status: u16,
    code: &'static str,
}

#[tokio::test]
async fn a_create_this_service_refuses_keeps_its_own_modelled_status() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("refused creates").await;
    let queue_id = emulator.queue(&farm_id, "refused creates").await;
    // Ids of the modelled form that name nothing this emulator holds, so the request passes
    // the boundary validator and the handler decides the outcome.
    let absent_farm = absent_id("farm", &"0".repeat(32));
    let absent_queue = absent_id("queue", &"1".repeat(32));
    let absent_fleet = absent_id("fleet", &"2".repeat(32));

    // `ResourceNotFoundException` is `httpError` 404 and `ValidationException` 400 on every
    // create of this model
    // (`smithy_query(query="operation",operation="CreateQueue,CreateJob,CreateLimit,CreateQueueFleetAssociation")`).
    let rows = vec![
        Refused {
            case: "a queue under a farm that does not exist",
            method: "POST",
            path: format!("/2023-10-12/farms/{absent_farm}/queues"),
            body: json!({"displayName": "refused"}),
            status: 404,
            code: "ResourceNotFoundException",
        },
        Refused {
            case: "a job under a queue that does not exist",
            method: "POST",
            path: format!("/2023-10-12/farms/{farm_id}/queues/{absent_queue}/jobs"),
            body: json!({
                "template": job_template("refused"),
                "templateType": "JSON",
                "priority": 50,
            }),
            status: 404,
            code: "ResourceNotFoundException",
        },
        Refused {
            case: "a queue-fleet association naming a fleet that does not exist",
            method: "PUT",
            path: format!("/2023-10-12/farms/{farm_id}/queue-fleet-associations"),
            body: json!({"queueId": queue_id, "fleetId": absent_fleet}),
            status: 404,
            code: "ResourceNotFoundException",
        },
        Refused {
            // `JobPriority` is `@range(min: 0, max: 100)`, so 101 is one past the maximum.
            case: "a job whose priority is one past the modelled range maximum",
            method: "POST",
            path: format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs"),
            body: json!({
                "template": job_template("refused"),
                "templateType": "JSON",
                "priority": 101,
            }),
            status: 400,
            code: "ValidationException",
        },
        Refused {
            // `MaxCount` is `@range(min: -1, max: 2147483647)`, so -2 is one below the
            // minimum.
            case: "a limit whose maxCount is one below the modelled range minimum",
            method: "POST",
            path: format!("/2023-10-12/farms/{farm_id}/limits"),
            body: json!({
                "displayName": "refused",
                "amountRequirementName": "amount.limit_seats",
                "maxCount": -2,
            }),
            status: 400,
            code: "ValidationException",
        },
    ];

    for row in rows {
        let (status, body) = emulator
            .call(row.method, &row.path, Some(row.body.clone()), None)
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (row.status, row.code),
            "case {:?}: expected the refusal {} {} the model declares, got {status} with {body}",
            row.case,
            row.status,
            row.code
        );
    }
}
