// SPDX-License-Identifier: CC0-1.0

//! The job executions a CONTINUOUS job gains when a thing JOINS a group that job targets.
//!
//! `Job$targetSelection` distinguishes a `SNAPSHOT` job, which "will be complete after all
//! those things specified as targets have completed the job", from a `CONTINUOUS` one,
//! which "will continue to run" and "may also be run on a thing when a change is detected
//! in a target — for example, a job will run on a device when the thing representing the
//! device is added to a target group, even after the job was completed by all things
//! originally in the group". So the execution set of a continuous group job is kept in
//! step with group MEMBERSHIP: a thing that joins the group afterwards is targeted by the
//! job exactly as a thing that was in it at the create was, and targeting a thing with a
//! job IS creating that thing's `QUEUED` execution of it.
//!
//! That is the one rule, and it holds whichever call wrote the membership
//! (`AddThingToThingGroup`, `UpdateThingGroupsForThing`) and whichever plane minted the
//! job — a job this plane created and the job an IoT Greengrass deployment rolls a group
//! out with are one record in one store, which is why a core device provisioned into a
//! deployed group picks that deployment up.
//!
//! A `SNAPSHOT` job gains nothing: its targets are the ones its create named. Neither does
//! a job that has reached a status it never leaves — a cancelled or completed job rolls
//! out to nothing further — and neither does a thing that already holds an execution of
//! the job, since one membership is one targeting.

use ::service_common::iot_jobs::{IotJob, IotJobStore, TARGET_SELECTION_CONTINUOUS};

/// The continuous, non-terminal jobs of `registry` that target any of `thing_group_names`.
///
/// Borrowed from the store rather than copied out of it: a job carries its document, and
/// there is no bound on how many jobs the account holds that a copy of each would not
/// multiply.
fn continuous_jobs_targeting<'store>(
    registry: &'store IotJobStore,
    thing_group_names: &[String],
) -> Vec<&'store IotJob> {
    registry
        .jobs()
        .filter(|job| {
            job.target_selection.as_deref() == Some(TARGET_SELECTION_CONTINUOUS)
                && !job.is_terminal()
                && job.targets.iter().any(|target_arn| {
                    matches!(
                        super::parse_job_target(target_arn),
                        Ok(super::JobTarget::ThingGroup(ref group))
                            if thing_group_names.iter().any(|joined| joined == group)
                    )
                })
        })
        .collect()
}

/// Queue one `QUEUED` execution of every continuous job targeting `thing_group_names` for
/// the thing `thing_name`, which has just joined those groups.
///
/// Called with this service's own store RELEASED, after the membership write it follows:
/// the job and the execution live in the shared stores, which are taken in the order
/// [`super::job_store`] documents — the jobs store first, the execution store second.
///
/// A store this process cannot reach queues nothing, and a store ceiling that refuses the
/// execution is logged: the membership is already recorded and the caller is answered for
/// the membership it asked for.
pub fn queue_continuous_group_job_executions<Eng: Send + Sync + 'static>(
    engine: &Eng,
    thing_group_names: &[String],
    thing_name: &str,
    now: i64,
) {
    if thing_group_names.is_empty() {
        return;
    }
    let (Some(jobs), Some(executions)) = (super::job_store(engine), super::job_execution_store(engine))
    else {
        return;
    };
    let registry = jobs.lock();
    let targeting = continuous_jobs_targeting(&registry, thing_group_names);
    if targeting.is_empty() {
        return;
    }
    let things = [thing_name.to_string()];
    let mut pending = executions.lock();
    for job in targeting {
        // One membership is one targeting: a thing that already holds an execution of the
        // job keeps the one it has, so a thing that leaves and rejoins is not handed the
        // same work twice.
        if pending
            .executions_for(thing_name)
            .iter()
            .any(|held| held.job_id == job.job_id)
        {
            continue;
        }
        if let Err(quota) = super::queue_job_executions(
            &mut pending,
            &job.job_id,
            job.document.as_deref(),
            job.in_progress_timeout_minutes,
            &things,
            now,
        ) {
            ::tracing::warn!(
                thing_name,
                job_id = job.job_id,
                quota,
                "the continuous job's execution was not queued for the joining thing"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use ::service_common::iot_jobs::{
        IotJob, IotJobStore, JOB_STATUS_CANCELED, TARGET_SELECTION_CONTINUOUS,
        TARGET_SELECTION_SNAPSHOT,
    };

    /// A job targeting `targets`, under `selection`, in `status`.
    fn job(job_id: &str, selection: Option<&str>, targets: &[&str], status: &str) -> IotJob {
        IotJob {
            targets: targets.iter().map(|target| (*target).to_string()).collect(),
            target_selection: selection.map(str::to_string),
            status: status.to_string(),
            ..IotJob::in_progress(
                job_id.to_string(),
                format!("arn:aws:iot:us-east-1:000000000000:job/{job_id}"),
                1_700_000_000,
            )
        }
    }

    /// RULE: a thing joining a thing group is targeted by exactly the CONTINUOUS,
    /// non-terminal jobs that target that group.
    ///
    /// The rows differ along what the rule generalises over: the `targetSelection` (a
    /// continuous job, a snapshot job, a create that named none), the job's own status,
    /// the kind of target ARN (a thing group, a thing), and a group the thing did not
    /// join.
    #[test]
    fn only_a_continuous_job_over_the_joined_group_targets_the_new_member() {
        let group = "arn:aws:iot:us-east-1:000000000000:thinggroup/Fleet";
        let other_group = "arn:aws:iot:us-east-1:000000000000:thinggroup/OtherFleet";
        let thing = "arn:aws:iot:us-east-1:000000000000:thing/Edge";
        // (case, job, whether the joining thing gains an execution of it)
        let rows: [(&str, IotJob, bool); 6] = [
            (
                "a continuous job over the joined group",
                job("continuous", Some(TARGET_SELECTION_CONTINUOUS), &[group], "IN_PROGRESS"),
                true,
            ),
            (
                "a continuous job over the joined group among others",
                job(
                    "continuous-multi",
                    Some(TARGET_SELECTION_CONTINUOUS),
                    &[thing, group],
                    "IN_PROGRESS",
                ),
                true,
            ),
            (
                "a snapshot job over the joined group",
                job("snapshot", Some(TARGET_SELECTION_SNAPSHOT), &[group], "IN_PROGRESS"),
                false,
            ),
            (
                "a job whose create named no selection",
                job("unselected", None, &[group], "IN_PROGRESS"),
                false,
            ),
            (
                "a continuous job that is already terminal",
                job(
                    "cancelled",
                    Some(TARGET_SELECTION_CONTINUOUS),
                    &[group],
                    JOB_STATUS_CANCELED,
                ),
                false,
            ),
            (
                "a continuous job over a group the thing did not join",
                job(
                    "elsewhere",
                    Some(TARGET_SELECTION_CONTINUOUS),
                    &[other_group],
                    "IN_PROGRESS",
                ),
                false,
            ),
        ];

        let mut registry = IotJobStore::default();
        for (case, job, _) in &rows {
            registry
                .register(job.clone())
                .unwrap_or_else(|refusal| panic!("case {case:?}: registering the job: {refusal}"));
        }
        let joined = ["Fleet".to_string()];
        let targeting: Vec<String> = super::continuous_jobs_targeting(&registry, &joined)
            .into_iter()
            .map(|job| job.job_id.clone())
            .collect();
        for (case, job, expected) in &rows {
            assert_eq!(
                targeting.contains(&job.job_id),
                *expected,
                "case {case:?}: expected targeted={expected}, got {targeting:?}"
            );
        }
    }
}
