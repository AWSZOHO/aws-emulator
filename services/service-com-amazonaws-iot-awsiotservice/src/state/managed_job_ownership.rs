// SPDX-License-Identifier: CC0-1.0

//! Which jobs of the shared store this plane may MUTATE on a caller's behalf, and how a
//! mutation of one it may not is refused.
//!
//! A job is minted either through this plane's own `CreateJob` or by another control plane
//! that rolls a release out with one — an IoT Greengrass deployment creates one per
//! deployment to a thing group, and the deployment surface is what cancels and deletes it
//! ([`::service_common::iot_jobs::IotJob::greengrass_deployment_id`]). Those jobs are
//! READ through this plane exactly like any other, but they are not the caller's to change
//! here: a delete, a cancel or an update applied straight to one would leave the owning
//! deployment pointing at a job that no longer says what the deployment says, so the jobs
//! plane refuses the mutation and directs the caller at the surface that manages it.
//!
//! The refusal is the modelled `InvalidRequestException` (HTTP 400) every job mutation of
//! this model declares, carrying [`greengrass_managed_job_message`], and it leaves the job
//! and its executions exactly as it found them.

/// How this plane refuses a mutation of a job an IoT Greengrass deployment manages.
///
/// The fixed text is that refusal's sentence; its one variable part is the `jobId` the
/// request named.
pub fn greengrass_managed_job_message(job_id: &str) -> String {
    format!(
        "The job {job_id} is fully managed by AWS IoT Greengrass Deployment. Please retry \
         the operation using management feature provided by AWS IoT Greengrass Deployment."
    )
}

/// The refusal sentence for a mutation of `job`, or `None` when this plane owns the job's
/// lifecycle and may apply the mutation.
///
/// Asked of the JOB and not of the operation, so every mutation of the job surface takes
/// the same decision from the same record.
pub fn managed_elsewhere_refusal(job: &::service_common::iot_jobs::IotJob) -> Option<String> {
    job.is_managed_externally()
        .then(|| greengrass_managed_job_message(&job.job_id))
}

#[cfg(test)]
mod tests {
    use ::service_common::iot_jobs::IotJob;

    /// A job as a creator mints one, optionally owned by a Greengrass deployment.
    fn job(job_id: &str, deployment_id: Option<&str>) -> IotJob {
        IotJob {
            greengrass_deployment_id: deployment_id.map(str::to_string),
            ..IotJob::in_progress(
                job_id.to_string(),
                format!("arn:aws:iot:us-east-1:000000000000:job/{job_id}"),
                1_700_000_000,
            )
        }
    }

    /// RULE: a job another control plane manages is not mutated through this plane, and the
    /// refusal names the job the request addressed; a job this plane owns is mutable.
    ///
    /// The rows differ along what the rule generalises over: whether a deployment owns the
    /// job, and the form of the job id (an opaque identifier, a caller-chosen name).
    #[test]
    fn only_a_job_this_plane_owns_may_be_mutated() {
        // (case, job id, the owning deployment, whether the mutation is refused)
        let rows: [(&str, &str, Option<&str>, bool); 4] = [
            (
                "a job a deployment manages",
                "4a1d0f1e-0a2b-4c3d-8e4f-5a6b7c8d9e0f",
                Some("d-0001"),
                true,
            ),
            (
                "a deployment-managed job under a caller-shaped id",
                "greengrass-rollout-1",
                Some("d-0002"),
                true,
            ),
            ("a job this plane created", "caller-job", None, false),
            (
                "another job this plane created",
                "0000ffff-1111-4222-8333-444455556666",
                None,
                false,
            ),
        ];
        for (case, job_id, deployment_id, refused) in rows {
            let actual = super::managed_elsewhere_refusal(&job(job_id, deployment_id));
            assert_eq!(
                actual.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {actual:?}"
            );
            if let Some(message) = actual {
                let expected = format!(
                    "The job {job_id} is fully managed by AWS IoT Greengrass Deployment. \
                     Please retry the operation using management feature provided by AWS \
                     IoT Greengrass Deployment."
                );
                assert_eq!(
                    message, expected,
                    "case {case:?}: expected {expected:?}, got {message:?}"
                );
            }
        }
    }
}
