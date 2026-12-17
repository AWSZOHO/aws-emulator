// SPDX-License-Identifier: CC0-1.0

//! The Amazon Resource Name this service REPORTS for a resource it holds.
//!
//! Every resource of this API is addressed by an ARN whose resource field is the
//! hierarchical path the model's own URIs nest the resource under — `farm/<farmId>`,
//! `farm/<farmId>/fleet/<fleetId>`, `farm/<farmId>/fleet/<fleetId>/worker/<workerId>`,
//! `farm/<farmId>/queue/<queueId>/job/<jobId>` — so an answer that reports a resource
//! reports that ARN, and a client can tag it, name it in a policy or cross-reference it
//! without re-deriving one from the ids.
//!
//! This is the WRITING side of the one ARN form this service has; the READING side — which
//! resource an ARN a tagging call carries names — is `super::tags`. Both spell the vendor
//! field with [`super::ARN_NAMESPACE`] and the segments with the same
//! `super::RESOURCE_TYPE_*` constants, so an ARN this service hands out is an ARN it then
//! resolves back to the resource it was built for.
//!
//! The partition, Region and account are the emulator's: one partition ([`ARN_PARTITION`]),
//! the Region the request was signed for (`super::request_region`, which every other
//! Region-stamped answer of this service reads) and the one account this emulator presents
//! (`::engine::emulator_account_id`).

/// The partition field of the ARNs this emulator reports.
///
/// This emulator presents one partition: its resources are reached through its own endpoint
/// in whatever Region a request is signed for, and nothing here is in a government, China or
/// isolated partition.
pub const ARN_PARTITION: &str = "aws";

/// The ARN of the resource whose hierarchical path is `resource`, in `region`.
///
/// The one place an ARN of this service is built: the fixed `arn:<partition>:deadline:`
/// prefix, the Region the request named, the account this emulator presents, and the
/// resource path its caller composed out of the `super::RESOURCE_TYPE_*` segments.
pub fn resource_arn(region: &str, resource: &str) -> String {
    format!(
        "arn:{ARN_PARTITION}:{}:{region}:{}:{resource}",
        super::ARN_NAMESPACE,
        ::engine::emulator_account_id()
    )
}

/// The resource path of the farm `farm_id`, as the resource field of its ARN spells it.
///
/// A farm is the top of this service's hierarchy — every other resource nests under one —
/// so its path is the farm segment and its own id, exactly as the model's path for the farm
/// does (`/2023-10-12/farms/{farmId}`).
pub fn farm_resource_path(farm_id: &str) -> String {
    format!("{}/{farm_id}", super::RESOURCE_TYPE_FARM)
}

/// The ARN of the farm `farm_id`, in `region`.
///
/// What [`super::Farm::arn`] answers for a STORED farm, reachable from the id alone so that
/// an answer about a farm it does not hold a record in hand for — the create's own reply —
/// names the same ARN every later read of that farm will.
pub fn farm_arn(region: &str, farm_id: &str) -> String {
    resource_arn(region, &farm_resource_path(farm_id))
}

impl super::Farm {
    /// This farm's own ARN, as an answer that reports the farm reports it.
    ///
    /// Built from the id the farm is stored under and the Region the request naming it was
    /// signed for, so every reader of one farm reports one ARN for it.
    pub fn arn(&self, region: &str) -> String {
        farm_arn(region, &self.farm_id)
    }
}

/// The resource path of the license endpoint `license_endpoint_id`, as the resource field of
/// its ARN spells it.
///
/// A license endpoint hangs off nothing — its paths carry no parent id
/// (`/2023-10-12/license-endpoints/{licenseEndpointId}`) — so its path is the
/// license-endpoint segment and its own id, which is the one `<type>/<id>` pair the tagging
/// side resolves back to a stored endpoint (`super::tags`).
pub fn license_endpoint_resource_path(license_endpoint_id: &str) -> String {
    format!(
        "{}/{license_endpoint_id}",
        super::RESOURCE_TYPE_LICENSE_ENDPOINT
    )
}

/// The ARN of the license endpoint `license_endpoint_id`, in `region`.
///
/// What [`super::LicenseEndpoint::arn`] answers for a STORED endpoint, reachable from the id
/// alone so that an answer about an endpoint it does not hold a record in hand for — the
/// create's own reply — names the same ARN every later read of that endpoint will.
pub fn license_endpoint_arn(region: &str, license_endpoint_id: &str) -> String {
    resource_arn(region, &license_endpoint_resource_path(license_endpoint_id))
}

impl super::LicenseEndpoint {
    /// This license endpoint's own ARN, as an answer that reports the endpoint reports it.
    ///
    /// Built from the id the endpoint is stored under and the Region the request naming it
    /// was signed for, so every reader of one endpoint reports one ARN for it.
    pub fn arn(&self, region: &str) -> String {
        license_endpoint_arn(region, &self.license_endpoint_id)
    }
}

/// The resource path of the fleet `fleet_id` of the farm `farm_id`, as the resource field of
/// its ARN spells it.
///
/// The fleet nests under its farm, exactly as the model's path for the fleet does
/// (`/2023-10-12/farms/{farmId}/fleets/{fleetId}`), and each segment is named by the
/// constant the rest of this service names that level with.
pub fn fleet_resource_path(farm_id: &str, fleet_id: &str) -> String {
    format!(
        "{}/{farm_id}/{}/{fleet_id}",
        super::RESOURCE_TYPE_FARM,
        super::RESOURCE_TYPE_FLEET
    )
}

/// The ARN of the fleet `fleet_id` of the farm `farm_id`, in `region`.
///
/// What [`super::Fleet::arn`] answers for a STORED fleet, reachable from the ids alone so
/// that an answer about a fleet it does not hold a record in hand for — the create's own
/// reply — names the same ARN every later read of that fleet will.
pub fn fleet_arn(region: &str, farm_id: &str, fleet_id: &str) -> String {
    resource_arn(region, &fleet_resource_path(farm_id, fleet_id))
}

impl super::Fleet {
    /// This fleet's own ARN, as an answer that reports the fleet reports it.
    ///
    /// Built from the ids the fleet is stored under and the Region the request naming it was
    /// signed for, so every reader of one fleet reports one ARN for it.
    pub fn arn(&self, region: &str) -> String {
        fleet_arn(region, &self.farm_id, &self.fleet_id)
    }
}

/// The resource path of the queue `queue_id` of the farm `farm_id`, as the resource field of
/// its ARN spells it.
///
/// The queue nests under its farm, exactly as the model's path for the queue does
/// (`/2023-10-12/farms/{farmId}/queues/{queueId}`), and each segment is named by the
/// constant the rest of this service names that level with.
pub fn queue_resource_path(farm_id: &str, queue_id: &str) -> String {
    format!(
        "{}/{farm_id}/{}/{queue_id}",
        super::RESOURCE_TYPE_FARM,
        super::RESOURCE_TYPE_QUEUE
    )
}

/// The ARN of the queue `queue_id` of the farm `farm_id`, in `region`.
///
/// What [`super::Queue::arn`] answers for a STORED queue, reachable from the ids alone so
/// that an answer about a queue it does not hold a record in hand for — the create's own
/// reply — names the same ARN every later read of that queue will.
pub fn queue_arn(region: &str, farm_id: &str, queue_id: &str) -> String {
    resource_arn(region, &queue_resource_path(farm_id, queue_id))
}

impl super::Queue {
    /// This queue's own ARN, as an answer that reports the queue reports it.
    ///
    /// Built from the ids the queue is stored under and the Region the request naming it was
    /// signed for, so every reader of one queue reports one ARN for it.
    pub fn arn(&self, region: &str) -> String {
        queue_arn(region, &self.farm_id, &self.queue_id)
    }
}

/// The resource path of the budget `budget_id` of the farm `farm_id`, as the resource field
/// of its ARN spells it.
///
/// The budget nests under its farm, exactly as the model's path for the budget does
/// (`/2023-10-12/farms/{farmId}/budgets/{budgetId}`), and each segment is named by the
/// constant the rest of this service names that level with — for the budget itself the
/// segment its path spells ([`super::BUDGET_PATH_SEGMENT`]), which is not the type a refusal
/// reports for it.
pub fn budget_resource_path(farm_id: &str, budget_id: &str) -> String {
    format!(
        "{}/{farm_id}/{}/{budget_id}",
        super::RESOURCE_TYPE_FARM,
        super::BUDGET_PATH_SEGMENT
    )
}

/// The ARN of the budget `budget_id` of the farm `farm_id`, in `region`.
///
/// What [`super::Budget::arn`] answers for a STORED budget, reachable from the ids alone so
/// that an answer about a budget it does not hold a record in hand for — the create's own
/// reply — names the same ARN every later read of that budget will.
pub fn budget_arn(region: &str, farm_id: &str, budget_id: &str) -> String {
    resource_arn(region, &budget_resource_path(farm_id, budget_id))
}

impl super::Budget {
    /// This budget's own ARN, as an answer that reports the budget reports it.
    ///
    /// Built from the ids the budget is stored under and the Region the request naming it
    /// was signed for, so every reader of one budget reports one ARN for it.
    pub fn arn(&self, region: &str) -> String {
        budget_arn(region, &self.farm_id, &self.budget_id)
    }
}

/// The resource path of the worker `worker_id` of the fleet `fleet_id` of the farm
/// `farm_id`, as the resource field of its ARN spells it.
///
/// The worker nests under its fleet and the fleet under its farm, exactly as the model's
/// path for the worker does
/// (`/2023-10-12/farms/{farmId}/fleets/{fleetId}/workers/{workerId}`), and each segment is
/// named by the constant the rest of this service names that level with.
pub fn worker_resource_path(farm_id: &str, fleet_id: &str, worker_id: &str) -> String {
    format!(
        "{}/{farm_id}/{}/{fleet_id}/{}/{worker_id}",
        super::RESOURCE_TYPE_FARM,
        super::RESOURCE_TYPE_FLEET,
        super::RESOURCE_TYPE_WORKER
    )
}

/// The ARN of the worker `worker_id` of the fleet `fleet_id` of the farm `farm_id`, in
/// `region`.
///
/// What [`super::Worker::arn`] answers for a STORED worker, reachable from the ids alone so
/// that an answer about a worker it does not hold a record in hand for — a registration's
/// own reply — names the same ARN every later read of that worker will.
pub fn worker_arn(region: &str, farm_id: &str, fleet_id: &str, worker_id: &str) -> String {
    resource_arn(region, &worker_resource_path(farm_id, fleet_id, worker_id))
}

impl super::Worker {
    /// This worker's own ARN, as an answer that reports the worker reports it.
    ///
    /// Built from the ids the worker is stored under and the Region the request naming it
    /// was signed for, so every reader of one worker reports one ARN for it.
    pub fn arn(&self, region: &str) -> String {
        worker_arn(region, &self.farm_id, &self.fleet_id, &self.worker_id)
    }
}

/// The resource path of the job `job_id` of the queue `queue_id` of the farm `farm_id`, as
/// the resource field of its ARN spells it.
///
/// The job nests under its queue and the queue under its farm, exactly as the model's path
/// for the job does (`/2023-10-12/farms/{farmId}/queues/{queueId}/jobs/{jobId}`), and each
/// segment is named by the constant the rest of this service names that level with.
pub fn job_resource_path(farm_id: &str, queue_id: &str, job_id: &str) -> String {
    format!(
        "{}/{farm_id}/{}/{queue_id}/{}/{job_id}",
        super::RESOURCE_TYPE_FARM,
        super::RESOURCE_TYPE_QUEUE,
        super::RESOURCE_TYPE_JOB
    )
}

/// The ARN of the job `job_id` of the queue `queue_id` of the farm `farm_id`, in `region`.
///
/// What [`super::Job::arn`] answers for a STORED job, reachable from the ids alone so that
/// an answer about a job it does not hold a record in hand for — the create's own reply —
/// names the same ARN every later read of that job will.
pub fn job_arn(region: &str, farm_id: &str, queue_id: &str, job_id: &str) -> String {
    resource_arn(region, &job_resource_path(farm_id, queue_id, job_id))
}

impl super::Job {
    /// This job's own ARN, as an answer that reports the job reports it.
    ///
    /// Built from the ids the job is stored under and the Region the request naming it was
    /// signed for, so every reader of one job reports one ARN for it.
    pub fn arn(&self, region: &str) -> String {
        job_arn(region, &self.farm_id, &self.queue_id, &self.job_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An ARN this service hands out is one it reads back: the workspace's own ARN parse
    /// resolves the fields, and the resource field is the nesting the tagging side matches
    /// a worker on.
    #[test]
    fn a_worker_arn_parses_back_into_its_own_fields() {
        let region = "eu-west-2";
        let farm_id = "farm-0123456789abcdef0123456789abcdef";
        let fleet_id = "fleet-0123456789abcdef0123456789abcdef";
        let worker_id = "worker-0123456789abcdef0123456789abcdef";
        let resource = worker_resource_path(farm_id, fleet_id, worker_id);
        let arn = resource_arn(region, &resource);
        let parsed = ::service_common::arn::parse_of(&arn, crate::state::ARN_NAMESPACE)
            .unwrap_or_else(|| panic!("expected {arn} to parse as an ARN of this service"));
        assert_eq!(
            (
                parsed.partition,
                parsed.region,
                parsed.account,
                parsed.resource
            ),
            (
                ARN_PARTITION,
                region,
                ::engine::emulator_account_id(),
                format!("farm/{farm_id}/fleet/{fleet_id}/worker/{worker_id}").as_str()
            ),
            "expected the ARN's own fields in {arn}"
        );
        assert_eq!(
            parsed.resource, resource,
            "expected the path the worker nests under in {arn}"
        );
    }

    /// The same holds for a job, which nests one level deeper under its queue: the ARN
    /// parses back into its own fields, and its resource field is the nesting the tagging
    /// side matches a job on.
    #[test]
    fn a_job_arn_parses_back_into_its_own_fields() {
        let region = "ap-southeast-2";
        let farm_id = "farm-0123456789abcdef0123456789abcdef";
        let queue_id = "queue-0123456789abcdef0123456789abcdef";
        let job_id = "job-0123456789abcdef0123456789abcdef";
        let arn = job_arn(region, farm_id, queue_id, job_id);
        let parsed = ::service_common::arn::parse_of(&arn, crate::state::ARN_NAMESPACE)
            .unwrap_or_else(|| panic!("expected {arn} to parse as an ARN of this service"));
        assert_eq!(
            (
                parsed.partition,
                parsed.region,
                parsed.account,
                parsed.resource
            ),
            (
                ARN_PARTITION,
                region,
                ::engine::emulator_account_id(),
                format!("farm/{farm_id}/queue/{queue_id}/job/{job_id}").as_str()
            ),
            "expected the ARN's own fields in {arn}"
        );
        assert_eq!(
            parsed.resource,
            job_resource_path(farm_id, queue_id, job_id),
            "expected the path the job nests under in {arn}"
        );
    }
}
