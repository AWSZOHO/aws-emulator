// SPDX-License-Identifier: CC0-1.0

//! A job queue's stated `jobQueueType` and the kind of environment order it is created over
//! must AGREE, over the wire.
//!
//! `jobQueueType` is "the type of job queue. For service jobs that run on SageMaker
//! Training, this value is `SAGEMAKER_TRAINING`. For regular container jobs, this value is
//! `EKS`, `ECS`, or `ECS_FARGATE` depending on the compute environment"
//! (`smithy_query(query="operation", operation="CreateJobQueue")`), and a queue carries one
//! environment order or the other, never both ("A job queue can't have both a
//! `serviceEnvironmentOrder` and a `computeEnvironmentOrder` field"). So the type a create
//! STATES decides which order must be there: a type whose work runs through service
//! environments (`ServiceEnvironmentType`'s values) takes a `serviceEnvironmentOrder`, every
//! other modelled type a `computeEnvironmentOrder`.
//!
//! The rules under test, each over a table that spans the modelled `JobQueueType` values
//! (`smithy_query(query="shape", shape="JobQueueType")`: EKS, ECS, ECS_FARGATE,
//! SAGEMAKER_TRAINING, ECS_MANAGED_INSTANCES) crossed with the order kinds a create can
//! carry — the compute order alone, the service order alone, and neither:
//!
//! * a create whose stated type does not come with the order that type runs on is refused
//!   with the modelled `ClientException` (HTTP 400) inside Batch's frontend envelope — told
//!   which order its type takes where the two disagree, and told the order a queue carries
//!   unless it is a service queue where the create carries none — and leaves NO job queue
//!   behind ([`a_create_must_carry_the_environment_order_its_type_runs_on`]);
//! * the agreeing creates of the same table are accepted and read back
//!   ([`a_create_whose_type_and_order_agree_is_accepted`]).

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::ops::types::JOB_QUEUE_TYPE_VALUES;

use crate::job_lifecycle::{compute_environment, error_code, error_message, Batch};
use crate::refusal_contract::enveloped;
use crate::service_job_submission::service_environment;

/// Which environment order a create carries.
#[derive(Clone, Copy, Debug)]
enum Order {
    /// A `computeEnvironmentOrder` naming the compute environment the suite created.
    Compute,
    /// A `serviceEnvironmentOrder` naming the service environment the suite created.
    Service,
    /// Neither order at all.
    Neither,
}

impl Order {
    /// The `CreateJobQueue` members this order contributes.
    fn members(self, compute: &str, service: &str) -> Value {
        match self {
            Self::Compute => {
                json!({"computeEnvironmentOrder": [{"order": 1, "computeEnvironment": compute}]})
            }
            Self::Service => {
                json!({"serviceEnvironmentOrder": [{"order": 1, "serviceEnvironment": service}]})
            }
            Self::Neither => json!({}),
        }
    }
}

/// The detail a create stating `job_queue_type` and carrying `order` must be refused with,
/// or `None` when the two agree and the create is accepted.
///
/// This is the rule itself, written out independently of the handler: the order a type runs
/// on must be there, a create whose stated type and carried order disagree is told which
/// order its type takes, a create carrying no order at all is told the member a queue
/// carries unless it is a service queue, and a create that states no type needs only one of
/// the two (whichever it carries decides the type it reports).
fn wanted_detail(job_queue_type: Option<&str>, order: Order) -> Option<String> {
    let takes_service = job_queue_type.is_some_and(|value| value == "SAGEMAKER_TRAINING");
    match (job_queue_type, takes_service, order) {
        (_, true, Order::Service) => None,
        (Some(stated), true, _) => Some(format!(
            "Job queues of type {stated} must have serviceEnvironmentOrder."
        )),
        (_, true, _) => unreachable!("only a stated type can take service environments"),
        (_, false, Order::Compute) => None,
        // A create that states no type is a service queue when it carries the service order.
        (None, false, Order::Service) => None,
        (Some(stated), false, Order::Service) => Some(format!(
            "Job queues of type {stated} must have computeEnvironmentOrder."
        )),
        (_, false, _) => Some("computeEnvironmentOrder is required.".to_string()),
    }
}

/// Every row of the table: each modelled `JobQueueType` plus the create that states none,
/// crossed with the three order kinds.
fn rows() -> Vec<(Option<&'static str>, Order)> {
    JOB_QUEUE_TYPE_VALUES
        .iter()
        .map(|value| Some(*value))
        .chain(std::iter::once(None))
        .flat_map(|value| {
            [Order::Compute, Order::Service, Order::Neither]
                .into_iter()
                .map(move |order| (value, order))
        })
        .collect()
}

/// The `CreateJobQueue` body for one row.
fn create_body(
    name: &str,
    job_queue_type: Option<&str>,
    order: Order,
    compute: &str,
    service: &str,
) -> Value {
    let mut body = order.members(compute, service);
    body["jobQueueName"] = json!(name);
    body["priority"] = json!(1);
    if let Some(value) = job_queue_type {
        body["jobQueueType"] = json!(value);
    }
    body
}

/// RULE: a `CreateJobQueue` whose stated `jobQueueType` does not come with the environment
/// order that type runs on is refused with `ClientException`/400 inside Batch's envelope,
/// naming the id of the refused call, and stores nothing — `DescribeJobQueues` for the name
/// answers an empty list afterwards.
#[tokio::test]
async fn a_create_must_carry_the_environment_order_its_type_runs_on() {
    let batch = Batch::new();
    let compute = compute_environment(&batch, "ce-agreement").await;
    let service = service_environment(&batch, "se-agreement").await;

    let mut request_ids: Vec<String> = Vec::new();
    for (index, (job_queue_type, order)) in rows().into_iter().enumerate() {
        let Some(detail) = wanted_detail(job_queue_type, order) else {
            continue;
        };
        let case = format!(
            "a create stating {} over {order:?}",
            job_queue_type.unwrap_or("<no jobQueueType>")
        );
        let name = format!("jq-disagree-{index}");
        let (status, body) = batch
            .call(
                "/v1/createjobqueue",
                create_body(&name, job_queue_type, order, &compute, &service),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected the modelled ClientException 400, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ClientException",
            "case {case}: expected the modelled ClientException, got {body}"
        );
        let message = error_message(&body);
        let (reported, request_id) = enveloped(&case, &message);
        assert_eq!(
            reported, detail,
            "case {case}: expected the detail {detail:?}, got {message:?}"
        );
        request_ids.push(request_id);

        // A refused create writes nothing: the name names no queue afterwards.
        let described = batch
            .ok("/v1/describejobqueues", json!({"jobQueues": [&name]}))
            .await;
        assert_eq!(
            described["jobQueues"].as_array().map(Vec::len),
            Some(0),
            "case {case}: expected no job queue behind the refusal, got {described}"
        );
    }

    assert!(
        request_ids.len() >= JOB_QUEUE_TYPE_VALUES.len(),
        "case the disagreement table: expected a refusal for every modelled JobQueueType \
         {JOB_QUEUE_TYPE_VALUES:?}, got {} refusals",
        request_ids.len()
    );
    let mut distinct = request_ids.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        request_ids.len(),
        "case every refusal of the table: expected one request id per call, got {request_ids:?}"
    );
}

/// RULE: the rows of the same table whose type and order AGREE are accepted, and the queue
/// each one creates reads back with the type it stated over the order it was given.
#[tokio::test]
async fn a_create_whose_type_and_order_agree_is_accepted() {
    let batch = Batch::new();
    let compute = compute_environment(&batch, "ce-agree").await;
    let service = service_environment(&batch, "se-agree").await;

    let mut accepted = 0usize;
    for (index, (job_queue_type, order)) in rows().into_iter().enumerate() {
        if wanted_detail(job_queue_type, order).is_some() {
            continue;
        }
        let case = format!(
            "a create stating {} over {order:?}",
            job_queue_type.unwrap_or("<no jobQueueType>")
        );
        let name = format!("jq-agree-{index}");
        let created = batch
            .ok(
                "/v1/createjobqueue",
                create_body(&name, job_queue_type, order, &compute, &service),
            )
            .await;
        assert_eq!(
            created["jobQueueName"].as_str(),
            Some(name.as_str()),
            "case {case}: expected the created queue's name, got {created}"
        );

        let described = batch
            .ok("/v1/describejobqueues", json!({"jobQueues": [&name]}))
            .await;
        let queue = &described["jobQueues"][0];
        assert_eq!(
            queue["jobQueueArn"].as_str(),
            created["jobQueueArn"].as_str(),
            "case {case}: expected the created queue to read back, got {described}"
        );
        // The order the create carried is the one the queue holds, and the type it stated
        // is the one it reports.
        let (carried, other) = match order {
            Order::Compute => ("computeEnvironmentOrder", "serviceEnvironmentOrder"),
            Order::Service => ("serviceEnvironmentOrder", "computeEnvironmentOrder"),
            Order::Neither => unreachable!("a create over neither order is never accepted"),
        };
        assert_eq!(
            queue[carried].as_array().map(Vec::len),
            Some(1),
            "case {case}: expected the {carried} the create carried, got {described}"
        );
        assert_eq!(
            queue[other].as_array().map(Vec::len),
            Some(0),
            "case {case}: expected no {other}, got {described}"
        );
        if let Some(stated) = job_queue_type {
            assert_eq!(
                queue["jobQueueType"].as_str(),
                Some(stated),
                "case {case}: expected the stated jobQueueType, got {described}"
            );
        }
        accepted += 1;
    }

    assert_eq!(
        accepted,
        JOB_QUEUE_TYPE_VALUES.len() + 2,
        "case the agreement table: expected one accepted create per modelled JobQueueType \
         {JOB_QUEUE_TYPE_VALUES:?} plus the two a create stating none can carry, got {accepted}"
    );
}
