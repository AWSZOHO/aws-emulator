// SPDX-License-Identifier: CC0-1.0

//! AWS Batch's own wire facts, for the calls this emulator makes to it: the job a `Task`
//! state SUBMITS, the two calls the run-a-job (`.sync`) pattern reports and stops that job
//! through, and the tag write a caller names through the AWS SDK integration FAMILY.
//!
//! `arn:aws:states:::batch:submitJob` names the submission through the OPTIMIZED
//! integration family, and `arn:aws:states:::batch:submitJob.sync` asks for the run-a-job
//! pattern over it — whose reporting and stopping calls are the catalogue's
//! ([`super::RUN_A_JOB`], which names the operations below). `aws-sdk:batch:<operation>`
//! names the same operations through the AWS SDK family, which is also how Amazon
//! EventBridge Scheduler's UNIVERSAL target names a call ([`super::aws_sdk_call`]). So this
//! service's entry is carried in [`super::APIS`], the table the optimized family is looked
//! up in, and the AWS SDK family reaches the same entry there under its own token for the
//! service ([`super::sdk_or_optimized_api`]) — one statement of one service's wire facts,
//! whichever `Resource` names them.
//!
//! Its protocol is `restJson1`, so each operation's own bindings are what a request to it
//! is built from ([`BATCH_REST`]): the submission, the report and the stop each carry their
//! whole input as the document body, and the tag write addresses the resource it acts on by
//! a path label and carries the rest of its input as that body.

use super::*;

/// This service's ARN namespace, its signing name and its endpoint prefix, which are the
/// same label.
pub(super) const BATCH_NAMESPACE: &str = "batch";

/// AWS Batch, for the calls this crate makes to it: a `Task` state whose `Resource` names
/// the job submission through the optimized integration family or one of its operations
/// through the AWS SDK family, the calls the run-a-job pattern over that submission makes,
/// and an EventBridge Scheduler universal target that names one the same way.
///
/// `services/service-com-amazonaws-batch-awsbatchv20160810/smithy-model/
/// com-amazonaws-batch-awsbatchv20160810.json`
/// (`smithy_query(query="service_info")`): restJson1, sigv4Name `batch`, endpointPrefix
/// `batch`, arnNamespace `batch`, sdkId `Batch`, service shape `AWSBatchV20160810`.
pub(super) const BATCH_API: Api = Api {
    namespace: BATCH_NAMESPACE,
    action_prefix: None,
    signing_name: BATCH_NAMESPACE,
    endpoint_prefix: BATCH_NAMESPACE,
    wire: Wire::Rest(BATCH_REST),
    sdk_id: "Batch",
    error_prefix: "Batch",
    // The AWS SDK names the service `Batch`, which its own `Batch` client carries — the
    // SDK id itself, and the family's own token for it is that id lower-cased.
    sdk_error_prefix: "Batch",
    // The client class `AWSBatchClient`, whose base exception is `AWSBatchException`; the
    // model's service shape carries the API's date (`AWSBatchV20160810`), which the SDK's
    // own names do not.
    sdk_client: "AWSBatch",
    sdk_exception: "AWSBatchException",
    // The operations bound below model only this service's own client and server faults
    // (`smithy_query(query="operation",operation="SubmitJob,DescribeJobs,TerminateJob,\
    // TagResource")` on that model declares `ClientException` and `ServerException` and
    // nothing else), so a call its caller may not make is answered by AWS's authorization
    // layer in the terms this service's own front door words it in: the AWS-common code,
    // under a Forbidden (`service-com-amazonaws-batch-awsbatchv20160810`'s
    // `service::authorization`).
    access_denied_status: TARGET_FORBIDDEN_STATUS,
    access_denied_code: COMMON_ACCESS_DENIED_CODE,
    lowercases_refused_action: false,
    // `SubmitJob`'s input: `jobName`, `jobQueue`, `jobDefinition`, `containerOverrides`.
    // No member of the operations bound below carries a `jsonName`, and none is spelled in
    // a way case-folding its first character does not produce, so no
    // [`super::MODEL_MEMBERS`] entry is needed.
    member_case: MemberCase::LowerCamel,
    query_compatible: false,
    models_errors: true,
};

/// The operation that SUBMITS a job to a queue, as that model spells it — the one the
/// optimized integration's `submitJob` action names, and the call the run-a-job pattern
/// STARTS its job with.
pub(super) const SUBMIT_JOB_OPERATION: &str = "SubmitJob";

/// The operation that REPORTS jobs, which the pattern polls the submitted job through.
pub(super) const DESCRIBE_JOBS_OPERATION: &str = "DescribeJobs";

/// The operation that STOPS one job, which the pattern ends a job nothing waits for with.
pub(super) const TERMINATE_JOB_OPERATION: &str = "TerminateJob";

/// The operation that applies tags to one of this service's resources, as that model
/// spells it.
pub(super) const TAG_RESOURCE_OPERATION: &str = "TagResource";

/// The REST bindings of the AWS Batch operations a call is made for.
///
/// Read from that service's own model with
/// `smithy_query(query="operation",operation="SubmitJob,DescribeJobs,TerminateJob,\
/// TagResource",model_path="services/
/// service-com-amazonaws-batch-awsbatchv20160810/smithy-model/
/// com-amazonaws-batch-awsbatchv20160810.json")`: the submission is `POST /v1/submitjob`,
/// the report `POST /v1/describejobs` and the stop `POST /v1/terminatejob`, none of whose
/// inputs binds a member to the path, the query or a header, so each request carries its
/// whole input as the document body; the tag write is `POST /v1/tags/{resourceArn}`, whose
/// `resourceArn` is an `httpLabel` and whose `tags` no other binding carries, so the body
/// is that one member's document. None of the four binds an output member to the status or
/// to a header, so each answer's body IS its output document — the tag write's and the
/// stop's output shapes carrying no member at all.
///
/// An operation of this service with no entry is one no call is made for
/// ([`super::read`]), which is every other one until the change that grounds it: the tag
/// REMOVAL carries its keys as a repeated `httpQuery` parameter, a list binding no request
/// built here renders, and the remaining reads of this service are no call a `Task` state
/// or a schedule makes.
pub(super) const BATCH_REST: &[Rest] = &[
    Rest {
        operation: SUBMIT_JOB_OPERATION,
        method: "POST",
        uri: "/v1/submitjob",
        request_body: Body::Document,
        headers: &[],
        query: &[],
        response_body: Body::Document,
        response_status: "",
        response_headers: &[],
    },
    Rest {
        operation: DESCRIBE_JOBS_OPERATION,
        method: "POST",
        uri: "/v1/describejobs",
        request_body: Body::Document,
        headers: &[],
        query: &[],
        response_body: Body::Document,
        response_status: "",
        response_headers: &[],
    },
    Rest {
        operation: TERMINATE_JOB_OPERATION,
        method: "POST",
        uri: "/v1/terminatejob",
        request_body: Body::Document,
        headers: &[],
        query: &[],
        response_body: Body::Document,
        response_status: "",
        response_headers: &[],
    },
    Rest {
        operation: TAG_RESOURCE_OPERATION,
        method: "POST",
        uri: "/v1/tags/{resourceArn}",
        request_body: Body::Document,
        headers: &[],
        query: &[],
        // The output shape carries no member, so a successful tag answers no document; the
        // body binding is the default a REST-JSON protocol gives an output with no payload
        // member either way.
        response_body: Body::Document,
        response_status: "",
        response_headers: &[],
    },
];

/// The integration the optimized family names the job submission by
/// (`<namespace>:<lowerCamelCase operation>`), which is the key its
/// [`super::TARGET_RESOURCES`] and [`super::RUN_A_JOB`] entries are carried under — and the
/// key the AWS SDK family's `aws-sdk:batch:submitJob` resolves to as well.
pub(super) const SUBMIT_JOB_INTEGRATION: &str = "batch:submitJob";

/// The integration the AWS SDK family names the tag write by, keyed the same way.
pub(super) const TAG_RESOURCE_INTEGRATION: &str = "batch:tagResource";

/// The member of the tag write's request that names the resource the call acts on, as that
/// model spells it: an ARN, so it IS the resource an access request over it is taken on.
pub(super) const RESOURCE_ARN_MEMBER: &str = "resourceArn";

/// The member of the submission's request that names the QUEUE the job is submitted to —
/// "the job queue into which the job is submitted", `SubmitJobRequest`'s `@required`
/// `jobQueue`, which "can be either the name or the Amazon Resource Name (ARN) of the queue"
/// — named by the spelling that operation's own MODEL uses, which the reading of it resolves
/// either way, member names being compared without regard to case
/// ([`TargetResource::every_named_in`]).
pub(super) const JOB_QUEUE_MEMBER: &str = "jobQueue";

/// A JOB QUEUE, named by the `jobQueue` a submission takes.
///
/// The member is the queue's name or its ARN, and that ARN writes the name under the
/// `job-queue` resource type, which is the form AWS Batch mints and reports
/// (`service-com-amazonaws-batch-awsbatchv20160810`'s `state::job_queue_arn`), so the
/// resource an access request over one is taken on is minted from a name and is the value
/// itself where the request already wrote the ARN.
pub(super) const BATCH_JOB_QUEUE: TargetNaming = TargetNaming::Named {
    service: BATCH_NAMESPACE,
    prefix: "job-queue/",
};

/// Where the submission's answer identifies the job it accepted: "the unique identifier for
/// the job", `SubmitJobResponse`'s `@required` `jobId`.
pub(super) const JOB_ID_MEMBER: &str = "jobId";

/// The member of the reporting call's answer carrying the jobs it was asked about —
/// `DescribeJobsResponse$jobs`, one `JobDetail` per job — and the member of its request
/// carrying the identifiers to report, `DescribeJobsRequest`'s `@required` `jobs` LIST.
pub(super) const JOBS_MEMBER: &str = "jobs";

/// The member of a reported job carrying "the current status for the job", a `JobStatus`.
pub(super) const JOB_STATUS_MEMBER: &str = "status";

/// The member the stop names the job by, `TerminateJobRequest`'s `@required` `jobId`.
pub(super) const TERMINATE_JOB_ID_MEMBER: &str = "jobId";

/// The member the stop carries its reason in, `TerminateJobRequest`'s `@required` `reason`
/// — "a message to attach to the job that explains the reason for terminating it", which
/// "is returned by future DescribeJobs operations on the job".
pub(super) const TERMINATE_REASON_MEMBER: &str = "reason";

/// What this emulator attaches to a job it terminates for the pattern, which is the stop's
/// own `reason`.
///
/// This emulator's own words, not AWS's: the member is required and its text is a message
/// rather than a modelled value, so it states why the stop went out — a job the pattern
/// started that nothing is waiting at any more ([`super::stop_abandoned`]).
pub(super) const TERMINATE_REASON: &str =
    "The Step Functions execution whose task submitted this job is no longer waiting for it.";

/// The `JobStatus` a job that finished its work rests in, and the one a job that ended
/// without finishing it rests in (`smithy_query(query="shape",shape="JobStatus")`:
/// SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED — the two below being
/// the only members a job never moves out of again).
pub(super) const JOB_SUCCEEDED: &str = "SUCCEEDED";
/// See [`JOB_SUCCEEDED`].
pub(super) const JOB_FAILED: &str = "FAILED";

#[cfg(test)]
mod tests {
    use super::*;

    /// The Region a row's call is made in, which an access request's resource ARN carries.
    const REGION: &str = "eu-west-2";

    /// RULE: the AWS SDK family names this service by its SDK id lower-cased, the optimized
    /// family by its ARN namespace, and BOTH reach the same operations of it — an operation
    /// whose bindings are stated is one a call is made for, and one with none is not.
    #[test]
    fn the_family_names_this_service_by_its_sdk_id() {
        assert_eq!(
            BATCH_API.sdk_token(),
            BATCH_NAMESPACE,
            "the family's token for this service is its SDK id lower-cased, got {:?}",
            BATCH_API.sdk_token()
        );
        // (case, the operation, whether a request to it is bound)
        let rows: [(&str, &str, bool); 5] = [
            ("the submission a `Task` state makes", SUBMIT_JOB_OPERATION, true),
            ("the report the run-a-job pattern polls", DESCRIBE_JOBS_OPERATION, true),
            ("the stop that pattern ends an abandoned job with", TERMINATE_JOB_OPERATION, true),
            ("the tag removal, whose keys are a query list", "UntagResource", false),
            ("a read of the same service", "ListTagsForResource", false),
        ];
        for (case, operation, expected) in rows {
            let bound = BATCH_REST.iter().any(|rest| rest.operation == operation);
            assert_eq!(
                bound, expected,
                "case {case:?}: expected bound={expected}, got {bound}"
            );
        }
    }

    /// RULE: the access request a submission is subject to is `batch:SubmitJob` over the
    /// queue its `jobQueue` names — minted under the `job-queue` resource type in the
    /// Region the call is made in for a request naming the queue by NAME, and the ARN
    /// itself for one naming it that way.
    #[test]
    fn the_access_request_is_the_queue_the_submission_names() {
        let account = ::engine::emulator_account_id();
        // (case, the request, the resource the access request is over)
        let rows: [(&str, Value, Option<String>); 4] = [
            (
                "a queue named by name, in the model's own spelling",
                ::serde_json::json!({ "jobQueue": "nightly" }),
                Some(format!("arn:aws:batch:{REGION}:{account}:job-queue/nightly")),
            ),
            (
                "the same member keyed the way an integration's parameters are",
                ::serde_json::json!({ "JobQueue": "nightly" }),
                Some(format!("arn:aws:batch:{REGION}:{account}:job-queue/nightly")),
            ),
            (
                "a queue named by its own ARN, of another Region and account",
                ::serde_json::json!({
                    "JobQueue": "arn:aws:batch:us-east-1:000000000000:job-queue/other",
                }),
                Some("arn:aws:batch:us-east-1:000000000000:job-queue/other".to_string()),
            ),
            (
                "a request naming no queue at all",
                ::serde_json::json!({ "JobName": "nightly" }),
                None,
            ),
        ];
        for (case, request, expected) in rows {
            // Both families name the same call on the same resource, so each row is
            // decided through both.
            for resource in [
                "arn:aws:states:::batch:submitJob",
                "arn:aws:states:::aws-sdk:batch:submitJob",
            ] {
                let call = read(resource).expect("the submission names a call");
                let asked = access_request(&call, &request, REGION);
                let expected = expected
                    .clone()
                    .map(|queue| ("batch:SubmitJob".to_string(), queue));
                assert_eq!(
                    asked, expected,
                    "case {case:?} through {resource}: expected {expected:?}, got {asked:?}"
                );
            }
        }
    }
}
