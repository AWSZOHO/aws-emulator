// SPDX-License-Identifier: CC0-1.0

//! The TYPE of a job queue: which orchestration the work it dispatches runs through.
//!
//! `JobQueueDetail$jobQueueType` is "the type of job queue. For service jobs that run on
//! SageMaker Training, this value is `SAGEMAKER_TRAINING`. For regular container jobs, this
//! value is `EKS`, `ECS`, or `ECS_FARGATE` depending on the compute environment." The
//! member is OPTIONAL on the create, so a queue created without it still has a type: the
//! one the environments it orders give it
//! ([`ComAmazonawsBatchAwsbatchv20160810State::derived_job_queue_type`]), settled where the
//! queue is created because no update carries a member for it.
//!
//! A queue orders compute environments OR service environments, never both
//! (`serviceEnvironmentOrder`: "A job queue can't have both a `serviceEnvironmentOrder` and
//! a `computeEnvironmentOrder` field"), so one of the two decides:
//!
//! * a queue over SERVICE environments dispatches service jobs to the service that runs
//!   them, so its type is the type of that environment;
//! * a queue over COMPUTE environments runs container jobs, so its type is what the
//!   environment places them through: the orchestration an environment orchestrated with
//!   Amazon EKS reports ([`orchestration_type`]), else the `CRType` of the compute
//!   resources Batch manages for it — the Fargate pair ([`FARGATE_COMPUTE_TYPES`]) placing
//!   jobs as Fargate tasks, `ECS_MANAGED_INSTANCES` placing them on Amazon ECS Managed
//!   Instances, and Amazon EC2 capacity (`EC2`, `SPOT`, and an environment Batch manages no
//!   compute resources for) placing them as plain Amazon ECS tasks.
//!
//! "Compute environments are tried in ascending order" (`ComputeEnvironmentOrder`), so the
//! derivation reads the environment the queue would place a job on FIRST — and all of a
//! queue's environments share one orchestration anyway ("All of the compute environments
//! must be either Amazon EC2 … or Fargate … Amazon EC2 and Fargate compute environments
//! can't be mixed").
//!
//! A create that STATES the member settles the type itself, so it is the create that must
//! come with the order that type takes ([`validate_job_queue_type_order`]): a queue whose
//! work runs through service environments is created over a `serviceEnvironmentOrder` and a
//! container queue over a `computeEnvironmentOrder`, and a create whose type and order
//! disagree is refused before any queue is stored.
//!
//! The same split decides which `jobStateTimeLimitActions` actions a queue may carry
//! ([`validate_job_state_time_limit_action_kinds`]): the member's own doc gives one supported
//! action per kind of queue, so the kind the request configures is what its actions are held
//! to.

use super::*;

/// `JobQueueType` of a queue whose container jobs run as Amazon ECS tasks on Amazon EC2
/// capacity. One of the model's `JobQueueType` values
/// (`smithy_query(query="shape", shape="JobQueueType")`).
pub const JOB_QUEUE_TYPE_ECS: &str = "ECS";

/// `JobQueueType` of a queue whose container jobs run as Fargate tasks.
pub const JOB_QUEUE_TYPE_ECS_FARGATE: &str = "ECS_FARGATE";

/// `JobQueueType` of a queue whose container jobs run on Amazon ECS Managed Instances.
pub const JOB_QUEUE_TYPE_ECS_MANAGED_INSTANCES: &str = "ECS_MANAGED_INSTANCES";

/// `JobQueueType` of a queue whose container jobs run on Amazon EKS.
pub const JOB_QUEUE_TYPE_EKS: &str = "EKS";

/// The `OrchestrationType` of a compute environment: EKS for one created with an
/// `eksConfiguration`, else ECS.
///
/// `ComputeEnvironmentDetail$containerOrchestrationType` is "the orchestration type of the
/// compute environment. The valid values are `ECS` (default) or `EKS`", and
/// `eksConfiguration` is "the configuration for the Amazon EKS cluster that supports the
/// Batch compute environment. Only specify this parameter if the
/// `containerOrchestrationType` is `EKS`" — so the cluster configuration the environment
/// was created with is what tells the two apart. Takes the member rather than the whole
/// record so the derivation is reachable from a reader that has already taken the
/// environment's other fields apart.
pub fn orchestration_type(eks_configuration: Option<&EksConfiguration>) -> &'static str {
    if eks_configuration.is_some() {
        ORCHESTRATION_TYPE_EKS
    } else {
        ORCHESTRATION_TYPE_ECS
    }
}

/// The `JobQueueType` a queue that places its container jobs through `environment`
/// reports.
pub fn job_queue_type_of_compute_environment(environment: &ComputeEnvironment) -> &'static str {
    if orchestration_type(environment.eks_configuration.as_ref()) == ORCHESTRATION_TYPE_EKS {
        return JOB_QUEUE_TYPE_EKS;
    }
    let Some(resources) = environment.compute_resources.as_ref() else {
        // An environment Batch manages no compute resources for runs its jobs as Amazon ECS
        // tasks on capacity the account keeps, which is the ECS queue type.
        return JOB_QUEUE_TYPE_ECS;
    };
    if is_fargate_compute_type(&resources.r#type) {
        return JOB_QUEUE_TYPE_ECS_FARGATE;
    }
    if resources.r#type == JOB_QUEUE_TYPE_ECS_MANAGED_INSTANCES {
        return JOB_QUEUE_TYPE_ECS_MANAGED_INSTANCES;
    }
    JOB_QUEUE_TYPE_ECS
}

/// Whether a queue of this `JobQueueType` dispatches its work to SERVICE environments
/// rather than placing it on compute environments.
///
/// `jobQueueType` is "the type of job queue. For service jobs that run on SageMaker
/// Training, this value is `SAGEMAKER_TRAINING`. For regular container jobs, this value is
/// `EKS`, `ECS`, or `ECS_FARGATE` depending on the compute environment" — so the types a
/// SERVICE environment can have (`ServiceEnvironmentType`,
/// `smithy_query(query="shape", shape="ServiceEnvironmentType")`) are exactly the queue
/// types whose work runs through a service environment, and every other `JobQueueType`
/// value is a container type that places work on compute environments.
pub fn orders_service_environments(job_queue_type: &str) -> bool {
    crate::ops::types::SERVICE_ENVIRONMENT_TYPE_VALUES.contains(&job_queue_type)
}

/// How Batch states that a queue does not carry the environment order its TYPE takes: the
/// type the request stated and the member that order would have arrived on.
pub fn job_queue_order_required_detail(job_queue_type: &str, order_member: &str) -> String {
    format!("Job queues of type {job_queue_type} must have {order_member}.")
}

/// The input member a queue's SERVICE environments arrive on.
const SERVICE_ENVIRONMENT_ORDER_MEMBER: &str = "serviceEnvironmentOrder";

/// The input member a queue's COMPUTE environments arrive on.
const COMPUTE_ENVIRONMENT_ORDER_MEMBER: &str = "computeEnvironmentOrder";

/// How Batch states a missing `computeEnvironmentOrder`: the member itself, which is the
/// order a queue carries unless its work runs through a service environment.
pub const COMPUTE_ENVIRONMENT_ORDER_REQUIRED: &str = "computeEnvironmentOrder is required.";

/// The detail refusing a job queue whose stated `JobQueueType` does not come with the kind
/// of environment order that type takes, or `Ok(())` when the two agree.
///
/// A queue dispatches the work of its type, and only one of the two orders it can carry
/// reaches the environments that type runs on ("A job queue can't have both a
/// `serviceEnvironmentOrder` and a `computeEnvironmentOrder` field"), so the stated type
/// DECIDES which order must be there: a service type
/// ([`orders_service_environments`]) takes a `serviceEnvironmentOrder`, every other type a
/// `computeEnvironmentOrder`, and a create whose stated type and carried order DISAGREE is
/// told which order its type takes ([`job_queue_order_required_detail`]). A create that
/// carries NO order at all is told the member a queue carries unless its work runs through
/// a service environment ([`COMPUTE_ENVIRONMENT_ORDER_REQUIRED`]), except where the type it
/// stated takes no compute order at all. A create that states no type has its type derived
/// from whichever order it carries
/// ([`ComAmazonawsBatchAwsbatchv20160810State::derived_job_queue_type`]), so it needs only
/// one of the two.
pub fn validate_job_queue_type_order(
    job_queue_type: Option<&str>,
    has_compute_environment_order: bool,
    has_service_environment_order: bool,
) -> Result<(), String> {
    match job_queue_type {
        Some(queue_type) if orders_service_environments(queue_type) => {
            if !has_service_environment_order {
                return Err(job_queue_order_required_detail(
                    queue_type,
                    SERVICE_ENVIRONMENT_ORDER_MEMBER,
                ));
            }
        }
        Some(queue_type) if !has_compute_environment_order => {
            return Err(if has_service_environment_order {
                job_queue_order_required_detail(queue_type, COMPUTE_ENVIRONMENT_ORDER_MEMBER)
            } else {
                COMPUTE_ENVIRONMENT_ORDER_REQUIRED.to_string()
            });
        }
        Some(_) => {}
        None => {
            if !has_compute_environment_order && !has_service_environment_order {
                return Err(COMPUTE_ENVIRONMENT_ORDER_REQUIRED.to_string());
            }
        }
    }
    Ok(())
}

/// Whether the queue a request configures dispatches its work to SERVICE environments: the
/// `jobQueueType` it STATES decides ([`orders_service_environments`]), and a request that
/// states none is read from the order it carries, which is what the type is derived from
/// ([`ComAmazonawsBatchAwsbatchv20160810State::derived_job_queue_type`]).
pub fn queue_runs_service_environments(
    job_queue_type: Option<&str>,
    has_service_environment_order: bool,
) -> bool {
    job_queue_type.map_or(has_service_environment_order, orders_service_environments)
}

/// The operations that reconfigure a STORED job queue (`smithy_query(query="operation",
/// operation="UpdateJobQueue")`), where which actions a `jobStateTimeLimitActions` entry may
/// name is decided by the queue the request NAMES rather than by anything the request itself
/// states.
const JOB_QUEUE_RECONFIGURING_OPERATIONS: [&str; 1] = ["UpdateJobQueue"];

/// The member such a request names the queue on (`UpdateJobQueue$jobQueue`, `@required`).
const JOB_QUEUE_MEMBER: &str = "jobQueue";

/// Whether the job queue `body` reconfigures dispatches its work to SERVICE environments,
/// read off the queue this service holds for the reference it names.
///
/// `None` for a request that reconfigures no stored queue at all — one of another operation,
/// one naming no queue, and one naming a queue this service holds nothing for — so a refusal
/// worded from the queue's kind states only what the queue really is.
pub fn reconfigured_job_queue_kind<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    operation: &str,
    body: &[u8],
) -> Option<bool> {
    if !JOB_QUEUE_RECONFIGURING_OPERATIONS.contains(&operation) {
        return None;
    }
    let document: ::serde_json::Value = ::serde_json::from_slice(body).ok()?;
    let reference = document.get(JOB_QUEUE_MEMBER)?.as_str()?;
    let state = service_state(engine)?;
    let state = state.lock();
    let queue = state.job_queue(reference)?;
    Some(queue_runs_service_environments(
        queue.job_queue_type.as_deref(),
        queue.service_environment_order.is_some(),
    ))
}

/// The `JobStateTimeLimitActionsAction` a queue whose work runs through service environments
/// supports, and the one a queue over compute environments supports.
///
/// `JobStateTimeLimitAction$action`: "For job queues connected to a `ECS`, `FARGATE` or
/// `EKS` compute environment, the only supported value is `CANCEL`, which will cancel the
/// job. For job queues connected to a `SAGEMAKER_TRAINING` service environment, the only
/// supported value is `TERMINATE`, which will terminate the job." So the member's enum
/// (`JobStateTimeLimitActionsAction`, `smithy_query(query="shape",
/// shape="JobStateTimeLimitActionsAction")`) is the union of two single-value sets, one per
/// kind of queue, and WHICH of them a request is held to is decided by the environments that
/// queue dispatches to ([`queue_runs_service_environments`]).
const SERVICE_QUEUE_TIME_LIMIT_ACTIONS: [&str; 1] = ["TERMINATE"];

/// The action a queue over COMPUTE environments supports; see
/// [`SERVICE_QUEUE_TIME_LIMIT_ACTIONS`].
const COMPUTE_QUEUE_TIME_LIMIT_ACTIONS: [&str; 1] = ["CANCEL"];

/// The `jobStateTimeLimitActions` actions a queue of this kind supports (see
/// [`SERVICE_QUEUE_TIME_LIMIT_ACTIONS`]).
pub fn supported_job_state_time_limit_actions(
    runs_service_environments: bool,
) -> &'static [&'static str] {
    if runs_service_environments {
        &SERVICE_QUEUE_TIME_LIMIT_ACTIONS
    } else {
        &COMPUTE_QUEUE_TIME_LIMIT_ACTIONS
    }
}

/// How AWS Batch words the refusal of a `jobStateTimeLimitActions` action the queue the
/// request configures does not support: one fixed clause and the actions that queue DOES
/// support, bracketed.
///
/// Recorded behaviour of the validator that reads this member, which states the actions
/// valid for the queue in the request rather than the member's whole enum, and echoes
/// nothing of the value it rejected — the same sentence answers a value outside the enum and
/// one inside it that the other kind of queue takes. The sibling rules of the same validator
/// are worded the same way ([`invalid_job_state_detail`],
/// [`super::job_action_wait_time_detail`]): a fixed clause, the values or the range
/// admitted, and no envelope.
pub fn invalid_job_action_detail(supported: &[&str]) -> String {
    invalid_job_member_detail("action", "actions", &supported.join(", "))
}

/// How AWS Batch words the refusal of a `JobStateTimeLimitAction$state` outside the states
/// the member declares: the same validator's sentence as [`invalid_job_action_detail`], over
/// the states that member admits.
///
/// The state is the one the job must be in for the action to be taken ("The only supported
/// value is `RUNNABLE`"), so the list is the member's own enum, which the validating walk
/// hands over rather than this module restating it.
pub fn invalid_job_state_detail(allowed: &[String]) -> String {
    invalid_job_member_detail("state", "states", &allowed.join(", "))
}

/// The form the validator reading a `jobStateTimeLimitActions` entry words a refusal in:
/// what of the job was invalid, then the values that member admits for the queue in hand.
fn invalid_job_member_detail(noun: &str, plural: &str, values: &str) -> String {
    format!("Invalid job {noun}. Valid job {plural}: [{values}]")
}

/// Refuse a `jobStateTimeLimitActions` list whose entries name an action the queue does not
/// support, answering the detail of the first offending entry
/// ([`invalid_job_action_detail`]).
///
/// Shared by every operation that accepts the list (`CreateJobQueue`, `UpdateJobQueue`), so
/// one rule covers both; `runs_service_environments` is the kind of queue the list is being
/// attached to ([`queue_runs_service_environments`]).
pub fn validate_job_state_time_limit_action_kinds(
    actions: &[JobStateTimeLimitAction],
    runs_service_environments: bool,
) -> Result<(), String> {
    let supported = supported_job_state_time_limit_actions(runs_service_environments);
    for action in actions {
        if !supported.contains(&action.action.as_str()) {
            return Err(invalid_job_action_detail(supported));
        }
    }
    Ok(())
}

impl ComAmazonawsBatchAwsbatchv20160810State {
    /// The `JobQueueType` of a queue that orders these environments, or `None` when it
    /// orders none at all.
    ///
    /// The orders are the STORED ones — each entry already normalised to the ARN of the
    /// environment it resolved to — so the derivation reads the environment the queue is
    /// actually attached to, whichever form named it at the create.
    pub fn derived_job_queue_type(
        &self,
        compute_environment_order: &[ComputeEnvironmentOrder],
        service_environment_order: &[ServiceEnvironmentOrder],
    ) -> Option<String> {
        if let Some(environment) = self.first_service_environment_of(service_environment_order) {
            // A service queue's type is the type of the environment it dispatches to: the
            // value `ServiceEnvironmentType` and `JobQueueType` name alike
            // (`SAGEMAKER_TRAINING`). An environment whose type names no queue type at all
            // is still a queue for SERVICE jobs, which is the type
            // `SubmitServiceJob$jobQueue` documents.
            let environment_type = environment.environment_type.as_str();
            return Some(
                if crate::ops::types::JOB_QUEUE_TYPE_VALUES.contains(&environment_type) {
                    environment_type.to_string()
                } else {
                    JOB_QUEUE_TYPE_SAGEMAKER_TRAINING.to_string()
                },
            );
        }
        let environment = self.first_compute_environment_of(compute_environment_order)?;
        Some(job_queue_type_of_compute_environment(environment).to_string())
    }

    /// The compute environment a queue ordering `entries` would place a job on first: the
    /// lowest `order` whose entry still resolves to an environment this service holds.
    fn first_compute_environment_of(
        &self,
        entries: &[ComputeEnvironmentOrder],
    ) -> Option<&ComputeEnvironment> {
        let mut ordered: Vec<&ComputeEnvironmentOrder> = entries.iter().collect();
        ordered.sort_by_key(|entry| entry.order);
        ordered
            .into_iter()
            .find_map(|entry| self.compute_environment(&entry.compute_environment))
    }

    /// The service environment a queue ordering `entries` would dispatch to: the lowest
    /// `order` whose entry still resolves to an environment this service holds, which is
    /// how [`Self::first_compute_environment_of`] reads the other order a queue carries.
    fn first_service_environment_of(
        &self,
        entries: &[ServiceEnvironmentOrder],
    ) -> Option<&ServiceEnvironment> {
        let mut ordered: Vec<&ServiceEnvironmentOrder> = entries.iter().collect();
        ordered.sort_by_key(|entry| entry.order);
        ordered
            .into_iter()
            .find_map(|entry| self.service_environment(&entry.service_environment))
    }
}
