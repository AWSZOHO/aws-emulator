// SPDX-License-Identifier: CC0-1.0

//! The CloudWatch Logs GROUP and STREAM a job's container writes to, materialised where
//! CloudWatch Logs holds them.
//!
//! # The rule
//!
//! SageMaker runs a job's container on the account's behalf and publishes that container's
//! output to CloudWatch Logs: the containers of each KIND of job write to the group SageMaker
//! publishes that kind's logs in — [`TRAINING_JOB_LOG_GROUP`] for a training job,
//! [`PROCESSING_JOB_LOG_GROUP`] for a processing job, [`TRANSFORM_JOB_LOG_GROUP`] for a batch
//! transform job — one stream per container that ran,
//! named for the job and that container ([`job_container_log_stream_name`]), which is the
//! layout AWS documents for monitoring any kind of job's logs. So the group and the stream
//! are CloudWatch Logs' OWN resources from the moment the container starts: a client that
//! lists the streams of a job that has run finds them, reads them, attaches a retention policy
//! to the group or deletes it, and gets `ResourceNotFoundException` only for a group nobody
//! published.
//!
//! Naming a stream and HOLDING it are two different things, and this module is the second:
//! the group and the stream are created in CloudWatch Logs' own store, and the records go in
//! through that service's own ingest path, over this emulator's in-process callback — so what
//! a client reads back with `DescribeLogStreams`, `GetLogEvents` or `DeleteLogGroup` is what
//! the log service holds rather than a second copy kept here. Nothing here deletes a group or
//! a stream: the records in it belong to the account.
//!
//! What a stream HOLDS is only what the container really wrote: a log event is never invented
//! for one. This emulator starts no algorithm image ([`super::container_run`]); what it runs
//! is the program a job DECLARES, and the lines that program printed on its standard streams
//! ([`super::ContainerOutcome::output`]) are the records of its container's stream. A
//! container that printed nothing — a job that declared no program of its own, so that only
//! the service's own work ran — leaves its stream open and empty rather than carrying a line
//! nothing wrote. A hook's script publishes its lines the same way
//! ([`super::notebook_hook_logs`]).
//!
//! # Best effort, never fatal
//!
//! The group and the records go through the workspace's ONE vended-logs write
//! (`::service_common::cloudwatch_logs`), which every service delivering records on an
//! account's behalf uses; only the opening of a stream a container has written nothing to yet
//! is this module's own ([`opened_stream`]), because that write delivers records and creates
//! nothing for an empty batch. All of it is BEST EFFORT: an emulator with no CloudWatch Logs
//! mounted beside SageMaker, or a write CloudWatch Logs refuses, is reported in this service's
//! own tracing rather than failing the job, whose own work succeeded or failed on its own
//! terms.

use super::*;

/// The log group SageMaker publishes every training job's container logs in, as AWS
/// documents for monitoring training jobs with CloudWatch Logs.
///
/// One group for the account's training jobs, with a stream per container
/// ([`job_container_log_stream_name`]) rather than a group per job — so deleting the group is
/// an account-wide act and a teardown that keeps it deletes the job's streams instead.
pub const TRAINING_JOB_LOG_GROUP: &str = "/aws/sagemaker/TrainingJobs";

/// The log group SageMaker publishes every processing job's container logs in, as AWS
/// documents for monitoring processing jobs with CloudWatch Logs.
///
/// The same shape as [`TRAINING_JOB_LOG_GROUP`], for the other kind of job whose container
/// this service runs: one group for the account's processing jobs, with a stream per container
/// that ran.
pub const PROCESSING_JOB_LOG_GROUP: &str = "/aws/sagemaker/ProcessingJobs";

/// The log group SageMaker publishes every batch transform job's container logs in, as AWS
/// documents for monitoring transform jobs with CloudWatch Logs.
///
/// The same shape as [`TRAINING_JOB_LOG_GROUP`], for the kind of job whose model container this
/// service runs over a dataset: one group for the account's transform jobs, with a stream per
/// container that served the job.
pub const TRANSFORM_JOB_LOG_GROUP: &str = "/aws/sagemaker/TransformJobs";

/// The container of a job's cluster that RAN: the job's first container, which is the one
/// whose work this emulator performs (one fit for a training job, one program for a processing
/// job, each once and in process).
///
/// AWS names a job's containers `algo-1` upwards, one per ML compute instance of the cluster;
/// a stream is published for the container that did the work and for no instance nothing ran
/// on.
const FIRST_ALGORITHM_CONTAINER: &str = "algo-1";

/// The stream a job's first container writes to: the job's own name, the container, and the
/// second the container started at — the layout AWS documents for a job's log streams
/// (`[job-name]/algo-[container]-[epoch timestamp]`), which a training job's and a processing
/// job's streams are named by alike.
#[must_use]
pub fn job_container_log_stream_name(job_name: &str, started_at: SystemTime) -> String {
    format!(
        "{job_name}/{FIRST_ALGORITHM_CONTAINER}-{}",
        epoch_seconds(started_at)
    )
}

/// Open the log stream the container of the job `job_name` writes to, in `log_group` — the
/// group SageMaker publishes that kind of job's logs in.
///
/// Called where that container STARTS, so a run that never got that far — a training job whose
/// input data could not be downloaded — publishes no stream for a container that never ran.
///
/// The stream is opened with NO event in it, and this publication delivers none: what the
/// container printed is known only once its work has finished, which is what
/// [`publish_job_container_output`] then delivers into this same stream. A container that
/// printed nothing leaves it open and empty, which is what a client reads for it.
///
/// `true` once CloudWatch Logs holds the group and the stream. Best effort — see this
/// module's header. Call it with NO store guard held: it awaits.
pub async fn publish_job_container_start(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    log_group: &str,
    job_name: &str,
    started_at: SystemTime,
) -> bool {
    let log_stream = job_container_log_stream_name(job_name, started_at);
    published_container_logs(ctx, region, log_group, &log_stream, &[]).await
}

/// Publish `records` — the lines the container of the job `job_name` printed — into the stream
/// that container writes to, in `log_group`.
///
/// The same stream [`publish_job_container_start`] opened, so what a container wrote while it
/// served the job is appended to the stream it has been writing to rather than opening a second
/// one, and a container that printed nothing leaves that stream open and empty.
///
/// `true` once CloudWatch Logs holds the group, the stream and whatever was written. Best
/// effort — see this module's header. Call it with NO store guard held: it awaits.
pub async fn publish_job_container_records(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    log_group: &str,
    job_name: &str,
    started_at: SystemTime,
    records: &[String],
) -> bool {
    let log_stream = job_container_log_stream_name(job_name, started_at);
    published_container_logs(ctx, region, log_group, &log_stream, records).await
}

/// Publish the stream the container of the job `job_name` wrote to, in `log_group`, carrying
/// the lines that container printed.
///
/// The ONE publication of a job container's own logs, called by each kind of job's run with
/// the group SageMaker publishes that kind's logs in: the stream is named for the job and the
/// container that ran ([`job_container_log_stream_name`]) and the records are the lines the
/// container's program left ([`super::ContainerOutcome::output`]) — so a stream holds what the
/// container wrote and nothing else, and a container that printed nothing has an open, empty
/// stream.
///
/// `outcome` is what that container's program did: a program nothing PERFORMED started no
/// container, so no stream is published for it at all — a job that never ran leaves the
/// `ResourceNotFoundException` for a group nobody published, which is the only thing it is
/// for.
///
/// `true` once CloudWatch Logs holds the group, the stream and whatever the container wrote.
/// Best effort — see this module's header. Call it with NO store guard held: it awaits.
pub async fn publish_job_container_output(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    log_group: &str,
    job_name: &str,
    started_at: SystemTime,
    outcome: &super::ContainerOutcome,
) -> bool {
    if !outcome.performed() {
        return false;
    }
    publish_job_container_records(
        ctx,
        region,
        log_group,
        job_name,
        started_at,
        outcome.output(),
    )
    .await
}

/// Materialise `log_group` and `log_stream` where CloudWatch Logs does not hold them yet, and
/// deliver one log event per entry of `records` into the stream.
///
/// The ONE publication path of this crate's job logs, so a training job's stream and a
/// notebook instance's hook stream are brought into existence the same way: the group, which
/// SageMaker publishes under its own name, then the stream, then the records — and an empty
/// `records` leaves the stream open and empty rather than unopened.
///
/// `true` once CloudWatch Logs holds the group and the stream, whether or not there was
/// anything to write into it. Call it with NO store guard held: it awaits.
pub async fn published_container_logs(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    log_group: &str,
    log_stream: &str,
    records: &[String],
) -> bool {
    // The group is one this service PUBLISHES rather than one it was pointed at, so it exists
    // from the moment a container starts writing to it and before any record is in it.
    if !::service_common::cloudwatch_logs::provisioned(ctx, region, log_group).await {
        return false;
    }
    if !opened_stream(ctx, region, log_group, log_stream).await {
        return false;
    }
    if records.is_empty() {
        return true;
    }
    // The records go in through CloudWatch Logs' own ingest path, inside the bounds
    // `PutLogEvents` publishes for one batch, by the one vended-logs write this workspace has.
    ::service_common::cloudwatch_logs::delivered(ctx, region, log_group, log_stream, records).await
}

/// Open `log_stream` in `log_group`, where CloudWatch Logs does not hold it yet.
///
/// The one piece of the publication the shared vended-logs write does not cover: that write
/// delivers RECORDS, so it creates nothing at all for a container that has written none, and a
/// container's stream exists from the moment the container starts.
///
/// `true` once CloudWatch Logs holds the stream — including a stream it already held, which is
/// the one this container has been writing to.
async fn opened_stream(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    log_group: &str,
    log_stream: &str,
) -> bool {
    match cloudwatch_logs_client(ctx, region)
        .create_log_stream()
        .log_group_name(log_group)
        .log_stream_name(log_stream)
        .send()
        .await
    {
        Ok(_) => true,
        // The stream this container already published under: a later write appends to it
        // rather than opening a second one.
        Err(error)
            if error
                .as_service_error()
                .is_some_and(|service| service.is_resource_already_exists_exception()) =>
        {
            true
        }
        Err(error) => {
            // The names are rendered in their escaped `Debug` form, so a value a caller had
            // a hand in cannot forge a log line.
            ::tracing::warn!(
                log_group = ?log_group,
                log_stream = ?log_stream,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the log stream this job's container writes to could not be opened, so \
                 nothing can read or delete it"
            );
            false
        }
    }
}

/// `at` in whole seconds since the Unix epoch, which is the stamp a log stream's name
/// carries ([`job_container_log_stream_name`]).
///
/// An instant before the epoch, which no container start can be, clamps to the epoch rather
/// than wrapping.
fn epoch_seconds(at: SystemTime) -> u64 {
    at.duration_since(::std::time::SystemTime::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or_default()
}

/// A CloudWatch Logs client over the in-process callback into this same emulator.
///
/// The same seam, and the same reasoning, as this service's Amazon S3 client
/// ([`super::s3_access::s3_client`]): the callback routes in process, so the `endpoint_url`
/// is an ADDRESS the in-process router reads rather than a host any resolver looks up, no
/// socket is opened and this client reaches the emulator's own CloudWatch Logs and nothing
/// else. There is nothing to retry, time out or cache an identity for, each of which would
/// need a sleep implementation this client is not given.
fn cloudwatch_logs_client(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> ::aws_sdk_cloudwatchlogs::Client {
    let region = ::service_common::arn::region_label(region).unwrap_or(DEFAULT_REGION);
    let config = ::aws_sdk_cloudwatchlogs::Config::builder()
        .behavior_version(::aws_sdk_cloudwatchlogs::config::BehaviorVersion::latest())
        .region(::aws_sdk_cloudwatchlogs::config::Region::new(
            region.to_string(),
        ))
        .endpoint_url(format!("https://logs.{region}.amazonaws.com"))
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .http_client(ctx.callback().http_client())
        .retry_config(::aws_sdk_cloudwatchlogs::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_cloudwatchlogs::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_cloudwatchlogs::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_cloudwatchlogs::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_cloudwatchlogs::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The stream a job's container writes to is the job's name, the container and the second
    /// it started at — one row per shape of job name and start instant.
    #[test]
    fn a_container_stream_is_named_for_its_job_and_start() {
        let epoch = ::std::time::SystemTime::UNIX_EPOCH;
        let cases = [
            ("xgboost-2026-01-01-00-00-00-000", 0_u64),
            ("a", 1_762_000_000),
            ("Aa0123456789-0123456789", 59),
        ];
        for (job, seconds) in cases {
            let started_at = epoch + Duration::from_secs(seconds);
            let actual = job_container_log_stream_name(job, started_at);
            let expected = format!("{job}/algo-1-{seconds}");
            assert_eq!(
                actual, expected,
                "case {job:?} at {seconds}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The groups this service publishes a job container's logs in are the ones AWS
    /// documents for monitoring each kind of job, both under the `/aws/` prefix CloudWatch
    /// Logs reserves for a group an AWS service publishes on an account's behalf.
    #[test]
    fn each_job_kind_has_the_group_aws_publishes_it_in() {
        for (kind, group) in [
            ("a training job", TRAINING_JOB_LOG_GROUP),
            ("a processing job", PROCESSING_JOB_LOG_GROUP),
            ("a batch transform job", TRANSFORM_JOB_LOG_GROUP),
        ] {
            assert!(
                group.starts_with("/aws/sagemaker/")
                    && ::service_common::cloudwatch_logs::is_log_group_name(group),
                "case {kind}: expected a SageMaker-published group CloudWatch Logs holds, got \
                 {group:?}"
            );
        }
    }

    /// An instant before the epoch — which no container start is — stamps the epoch rather
    /// than wrapping.
    #[test]
    fn an_instant_before_the_epoch_stamps_the_epoch() {
        let before = ::std::time::SystemTime::UNIX_EPOCH - Duration::from_secs(1);
        assert_eq!(
            epoch_seconds(before),
            0,
            "an instant before the epoch: expected 0, got {}",
            epoch_seconds(before)
        );
    }
}
