// SPDX-License-Identifier: CC0-1.0

//! The snapshot-export ESTATE a CloudFormation stack deploys, on a router that VERIFIES
//! request signatures — the configuration the emulator serves traffic in.
//!
//! RULE: **a stack declaring the resources a snapshot export needs — a destination bucket, an
//! IAM role the export principal may assume, a KMS key and a DB instance — reaches a TERMINAL
//! status with every declared output resolved, whatever the request authentication of the
//! router it is deployed through, and each resource it reports created is one the service that
//! OWNS it holds and reports READY; a manual snapshot of that instance then leaves `creating`
//! for `available`, and `StartExportTask` against it is DECIDED on the call — a destination the
//! object store holds no bucket under is refused with the modelled `InvalidS3BucketFault` and
//! records no task, while the same export to the bucket the stack created is accepted.**
//!
//! What this suite adds beside `cloudformation_rds_s3_export_estate_chain.rs`, which pins the
//! same chain with request authentication OFF, is the axis that suite cannot see: CloudFormation
//! creates each declared resource by CALLING the service that owns it THROUGH THE EMULATOR'S OWN
//! CALLBACK, and those in-process calls are signed with this process's keys. A deployment whose
//! provisioning call never lands leaves its resource waiting for a readiness nobody will report,
//! and a stack held at such a wait is one a deploying client polls until its own budget runs out
//! — so the terminal status has to be reached on an authenticating router too, which is the only
//! configuration a client ever meets.
//!
//! Only a cross-service suite can pin this: the chain is served by five services over ONE
//! engine, exactly as `core/router/src/lib.rs` mounts them — CloudFormation deploys the estate,
//! Amazon S3 owns the destination bucket, IAM the export role, AWS KMS the key the exported data
//! is encrypted under, and Amazon RDS the DB instance, its snapshot and the export task.
//!
//! The rows differ along what the rule generalises over: WHICH destination the export names — two
//! well-formed names of different form and length the object store holds nothing under, and the
//! bucket the stack itself created, which is the control that must be accepted. The estate's own
//! declaration is the one that suite writes
//! ([`crate::cloudformation_rds_s3_export_estate_chain::template`]), named here with this suite's
//! own resources through the template's parameters: the two suites differ along the ROUTER, so
//! sharing the template is what keeps that the only difference.
//!
//! Every wait is on the CONDITION the next step needs, looked at again until it holds or a
//! deadline far beyond this emulator's own spans passes, so a loaded host cannot decide any
//! outcome here.

use std::sync::Arc;

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The estate's own declaration and the password its DB instance is created with, written once by
// the suite that deploys the same estate through a router that verifies nothing.
use crate::cloudformation_rds_s3_export_estate_chain::{template, MASTER_PASSWORD};

// The signed wire, the signer this process's keys produce, the poll on a condition and the
// Amazon RDS call this crate already writes once for its signed RDS export suite, reused rather
// than copied.
use crate::rds_s3_export_grant_on_an_authenticating_router::{
    dispatch, message_of, params, poll_until, query, rds, Answer, Signer, BOOT_STACK_SIZE, REGION,
};
use crate::query_wire::{element, members_of, opt_element, outputs_of};

/// How many worker threads the runtime this suite drives the emulator on carries: more than
/// one, so the deployment's own task and the calls made while it runs are carried at the same
/// time, as they are on the emulator a client reaches.
const WORKER_THREADS: usize = 4;

/// The stack the estate is deployed as.
const STACK: &str = "rds-export-signed-estate";

/// The bucket the stack creates, which is the destination the control export writes to.
const GOOD_BUCKET: &str = "rds-export-signed-estate-destination";

/// The export role the stack creates.
const EXPORT_ROLE: &str = "rds-export-signed-estate-role";

/// The DB instance the stack creates, whose snapshot every export below reads.
const INSTANCE: &str = "rds-export-signed-estate-instance";

/// The manual snapshot of [`INSTANCE`] the exports read.
const SNAPSHOT: &str = "rds-export-signed-estate-snapshot";

/// The logical ids [`template`] declares, each of which the deployment has to conclude.
const DECLARED: [&str; 4] = ["GoodBucket", "ExportRole", "ExportKmsKey", "DbInstance"];

/// `StackStatus` — the status a create that deployed every declared resource settles at.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The suffix every status of an operation still in flight ends with, which is what a deploying
/// client polls past.
const IN_PROGRESS: &str = "_IN_PROGRESS";

/// `ExportTask$Status` — the statuses an accepted export can be reported at while it is still
/// running, which is what the start call itself may answer.
const RUNNING_EXPORT_STATUSES: [&str; 2] = ["STARTING", "IN_PROGRESS"];

/// One row: the destination an export names, and whether the object store holds a bucket under
/// that name.
struct Row {
    case: &'static str,
    /// The export task's own identifier, so each row is a task of its own.
    task: &'static str,
    /// The destination bucket, as the request names it.
    bucket: &'static str,
    /// Whether the object store HOLDS a bucket of that name — the stack's own destination.
    held: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a destination the object store holds nothing under",
        task: "rds-export-signed-estate-absent",
        bucket: "rds-export-signed-estate-no-such-bucket",
        held: false,
    },
    Row {
        // Another absent destination, of a different form and length: the refusal is about the
        // destination not being there, not about one particular name.
        case: "a second absent destination, named differently",
        task: "rds-export-signed-estate-absent-two",
        bucket: "exports.signed-elsewhere-99",
        held: false,
    },
    Row {
        case: "the destination the stack itself created",
        task: "rds-export-signed-estate-held",
        bucket: GOOD_BUCKET,
        held: true,
    },
];

/// The sentence Amazon RDS refuses an export whose destination it cannot find with, built from
/// the name the REQUEST carried: the two sentences are fixed and the bucket name is the only
/// part that varies.
fn invalid_bucket_sentence(bucket: &str) -> String {
    format!(
        "The S3 bucket {bucket} isn't valid. Either it isn't located in the current AWS Region \
         or it doesn't exist."
    )
}

/// One SIGNED awsQuery call to CloudFormation.
async fn cloudformation(
    router: &MultiServiceRouter,
    signer: &Signer,
    action: &str,
    members: &[(&str, String)],
) -> Answer {
    query(router, signer, "cloudformation", "2010-05-15", action, members).await
}

/// Every event the stack recorded, as `logical id` and `ResourceStatus` with the reason the
/// status carries — what a deployment that did not reach the status it must quotes, and what a
/// settled one is counted over.
async fn stack_events(
    router: &MultiServiceRouter,
    signer: &Signer,
    stack: &str,
) -> Vec<(String, String, String)> {
    let body = cloudformation(
        router,
        signer,
        "DescribeStackEvents",
        &params!["StackName" => stack],
    )
    .await
    .served("read the stack's events");
    members_of(&body)
        .into_iter()
        .filter_map(|member| {
            let status = first(member, "ResourceStatus")?;
            Some((
                first(member, "LogicalResourceId").unwrap_or_default(),
                status,
                first(member, "ResourceStatusReason").unwrap_or_default(),
            ))
        })
        .collect()
}

/// The first `name` element of one event block.
fn first(member: &str, name: &str) -> Option<String> {
    crate::query_wire::elements(member, name).into_iter().next()
}

/// The whole chain, against ONE assembled, authenticating router.
#[test]
fn a_deployed_export_estate_settles_and_decides_its_exports_on_a_signing_router() {
    std::thread::Builder::new()
        .name("cfn-rds-export-estate-signed".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                // The shape the emulator serves traffic in: several worker threads, so the task
                // this service's own deployment runs on and the calls a client makes while it
                // runs are carried at the same time rather than interleaved by one thread.
                .worker_threads(WORKER_THREADS)
                .thread_stack_size(BOOT_STACK_SIZE)
                // `enable_all`, which is what the emulator's own boot path builds: a DB instance
                // create opens the instance's engine listener through the core, and binding a
                // socket needs the runtime's I/O driver.
                .enable_all()
                .build()
                .expect("a multi-threaded runtime");
            runtime.block_on(drive());
        })
        .expect("the sized thread starts")
        .join()
        .expect("the suite runs to completion");
}

/// Deploy the estate on an authenticating router and assert every row of it.
async fn drive() {
    let case = "the deployed export estate, signed";
    let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
    let mut router = build_router(engine);
    // Request authentication ON, as the emulator serves traffic: every call below carries the
    // signature this process's keys produce, and so does every call CloudFormation makes to
    // Amazon S3, IAM, AWS KMS and Amazon RDS in process while it deploys this stack.
    router.set_request_authentication(true);
    let published = ::emulator_server::SigV4Authenticator::minted_credentials()
        .expect("turning authentication on publishes this process's keys");
    let signer = Signer {
        key_id: published.access_key_id.clone(),
        secret: published.secret_access_key.clone(),
    };

    // ---- the estate: the stack settles at CREATE_COMPLETE and publishes what it created ----
    let template = template();
    let submitted = cloudformation(
        &router,
        &signer,
        "CreateStack",
        &params![
            "StackName" => STACK,
            "TemplateBody" => template,
            "Capabilities.member.1" => "CAPABILITY_NAMED_IAM",
            "Parameters.member.1.ParameterKey" => "RoleName",
            "Parameters.member.1.ParameterValue" => EXPORT_ROLE,
            "Parameters.member.2.ParameterKey" => "GoodBucketName",
            "Parameters.member.2.ParameterValue" => GOOD_BUCKET,
            "Parameters.member.3.ParameterKey" => "DbInstanceId",
            "Parameters.member.3.ParameterValue" => INSTANCE,
            "Parameters.member.4.ParameterKey" => "MasterUserPassword",
            "Parameters.member.4.ParameterValue" => MASTER_PASSWORD,
        ],
    )
    .await;
    submitted.served(&format!("case {case:?}: submit the stack"));

    let described = poll_until(case, || async {
        let described = cloudformation(
            &router,
            &signer,
            "DescribeStacks",
            &params!["StackName" => STACK],
        )
        .await
        .served(&format!("case {case:?}: describe the stack"));
        let reported = opt_element(&described, "StackStatus").unwrap_or_default();
        (!reported.is_empty() && !reported.ends_with(IN_PROGRESS)).then_some(described)
    })
    .await;
    let settled = element(&described, "StackStatus");
    let events = stack_events(&router, &signer, STACK).await;
    assert_eq!(
        settled, CREATE_COMPLETE,
        "case {case:?}: expected the estate to settle at {CREATE_COMPLETE}, got {settled:?}; the \
         events it recorded: {events:?}"
    );
    // Every declared resource reports its create CONCLUDED, exactly once: a resource the
    // deployment left without a conclusion is one whose readiness nothing reported, and a
    // conclusion recorded again and again is a walk that never finished — either way a client
    // polling the stack is reading a deployment that is still moving.
    for logical in DECLARED {
        let concluded = events
            .iter()
            .filter(|(id, status, _)| id == logical && status == "CREATE_COMPLETE")
            .count();
        assert_eq!(
            concluded, 1,
            "case {case:?}: expected {logical} to report its create complete exactly once, got \
             {concluded} in {events:?}"
        );
    }
    let outputs = outputs_of(&described);
    for (key, expected) in [
        ("GoodBucketName", GOOD_BUCKET.to_string()),
        ("DbInstanceId", INSTANCE.to_string()),
    ] {
        assert_eq!(
            outputs.get(key).map(String::as_str),
            Some(expected.as_str()),
            "case {case:?}: expected the stack to publish {key} as {expected:?}, got {outputs:?}"
        );
    }
    let role_arn = outputs
        .get("ExportRoleArn")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the stack publishes its role, got {outputs:?}"));
    let key_arn = outputs
        .get("ExportKmsKeyArn")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the stack publishes its key, got {outputs:?}"));
    assert!(
        key_arn.starts_with(&format!("arn:aws:kms:{REGION}:")),
        "case {case:?}: expected the key ARN AWS KMS minted, got {key_arn:?}"
    );

    // ---- the DB instance the stack reports created is READY in the service that owns it ----
    let instance = rds(
        &router,
        &signer,
        "DescribeDBInstances",
        &params!["DBInstanceIdentifier" => INSTANCE],
    )
    .await
    .served(&format!("case {case:?}: describe the deployed instance"));
    assert_eq!(
        element(&instance, "DBInstanceStatus"),
        "available",
        "case {case:?}: expected Amazon RDS to report the deployed instance available once the \
         stack reports it created, got {instance}"
    );

    // ---- the manual snapshot every export below reads ----
    rds(
        &router,
        &signer,
        "CreateDBSnapshot",
        &params![
            "DBInstanceIdentifier" => INSTANCE,
            "DBSnapshotIdentifier" => SNAPSHOT,
        ],
    )
    .await
    .served(&format!("case {case:?}: snapshot the deployed instance"));
    let snapshot = poll_until(case, || async {
        let described = rds(
            &router,
            &signer,
            "DescribeDBSnapshots",
            &params!["DBSnapshotIdentifier" => SNAPSHOT],
        )
        .await
        .served(&format!("case {case:?}: describe the snapshot"));
        (element(&described, "Status") == "available").then_some(described)
    })
    .await;
    let snapshot_arn = element(&snapshot, "DBSnapshotArn");

    // ---- the exports: each destination decided on the call ----
    for row in ROWS {
        let Row { case, task, .. } = row;
        let answered = rds(
            &router,
            &signer,
            "StartExportTask",
            &params![
                "ExportTaskIdentifier" => task,
                "SourceArn" => snapshot_arn,
                "S3BucketName" => row.bucket,
                "IamRoleArn" => role_arn,
                "KmsKeyId" => key_arn,
            ],
        )
        .await;
        if !row.held {
            assert_eq!(
                answered.status, 400,
                "case {case:?}: expected the export to a destination nobody holds to be refused \
                 with HTTP 400, got {} with {}",
                answered.status, answered.body
            );
            assert_eq!(
                opt_element(&answered.body, "Code").unwrap_or_default(),
                "InvalidS3BucketFault",
                "case {case:?}: expected the fault that reports a destination this export cannot \
                 be run to, got {}",
                answered.body
            );
            let expected = invalid_bucket_sentence(row.bucket);
            let message = message_of(&answered.body);
            assert_eq!(
                message, expected,
                "case {case:?}: expected the sentence that fault carries for the bucket the \
                 request named, got {message:?}"
            );
            // The refused call created NOTHING: a client that reads the identifier it tried
            // finds no task under it.
            let read = rds(
                &router,
                &signer,
                "DescribeExportTasks",
                &params!["ExportTaskIdentifier" => task],
            )
            .await
            .served(&format!("case {case:?}: describe the refused export"));
            assert!(
                opt_element(&read, "ExportTaskIdentifier").is_none(),
                "case {case:?}: a refused export must record no task, got {read}"
            );
            continue;
        }

        let body = answered.served(&format!("case {case:?}: start the export"));
        let accepted = element(&body, "Status");
        assert!(
            RUNNING_EXPORT_STATUSES.contains(&accepted.as_str()),
            "case {case:?}: expected the accepted export to be reported running, got \
             {accepted:?} in {body}"
        );
        assert_eq!(
            element(&body, "S3Bucket"),
            row.bucket,
            "case {case:?}: the task reports the destination the request named, got {body}"
        );
    }

    // The key the stack published is one AWS KMS really holds, read through its own reporting
    // call: a stack output naming a key nothing holds would make every export above meaningless.
    let key: Value = serde_json::from_str(
        &dispatch(
            &router,
            &signer,
            "kms",
            "POST",
            "/",
            &[
                ("content-type", "application/x-amz-json-1.1"),
                ("x-amz-target", "TrentService.DescribeKey"),
            ],
            json!({"KeyId": key_arn}).to_string(),
        )
        .await
        .served(&format!("case {case:?}: describe the stack's key")),
    )
    .expect("AWS KMS answers JSON");
    assert_eq!(
        key["KeyMetadata"]["Arn"].as_str(),
        Some(key_arn.as_str()),
        "case {case:?}: expected AWS KMS to hold the key the stack published, got {key}"
    );
}
