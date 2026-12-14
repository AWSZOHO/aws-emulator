// SPDX-License-Identifier: CC0-1.0

//! The TRANSFER ACCELERATION state and the SERVER ACCESS LOGGING an `AWS::S3::Bucket`
//! declares, end to end over the wires a client uses, and what a member those structures do
//! not publish does to the deployment.
//!
//! **The first rule.** A sub-resource configuration of a bucket is no member of `CreateBucket`
//! at all: each is applied by the ONE call Amazon S3 publishes for it, made on the bucket the
//! stack created, and the same call applies a CHANGED declaration to the bucket that exists —
//! so a read of that sub-resource straight after the stack settles reports what the template
//! declared. `AccelerateConfiguration.AccelerationStatus` maps onto
//! `PutBucketAccelerateConfiguration`, whose state `GetBucketAccelerateConfiguration` reads
//! back, and `LoggingConfiguration` onto `PutBucketLogging`, whose status `GetBucketLogging`
//! reads back.
//!
//! **The second rule.** CloudFormation validates each declared resource against its resource
//! type's schema BEFORE it provisions anything, and that schema states each property
//! structure's members in full and the value set of each member it states an `enum` for — so a
//! declaration naming a member one of them does not publish, or a value outside such a set,
//! fails the operation at that stage: nothing is asked of Amazon S3, the stack carries
//! CloudFormation's own summary over the stage's errors and the diagnosis is the validation
//! result recorded for the resource it failed on. A template typo or an unsupported field is
//! refused rather than dropped, which is the only thing that tells a client the configuration is
//! not as written.
//!
//! The rows differ along what the rules generalise over: which state is declared and in which
//! direction it is changed, whether the logs go to another bucket or to the logged bucket
//! itself and under which prefix, WHICH structure carries the member the type does not
//! publish (the logging configuration, the acceleration one) beside a control that names only
//! published members, and how a declared acceleration status misses the set the schema states.
//!
//! Nothing here sleeps for a span: a stack's terminal status is waited for by looking again
//! until it settles (`crate::harness::settled_stack_status`).

use serde_json::{json, Value};

use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, router, settled_stack_status, xml_blocks, xml_text, REGION,
};
use crate::stack_resource_provisioning::s3;
use service_com_amazonaws_cloudformation_cloudformation::state::property_validation::enum_properties::S3_BUCKET_ACCELERATION_STATUS_VALUES;
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The logical id the logged bucket is declared under in every template below.
const BUCKET_LOGICAL_ID: &str = "Store";

/// The logical id the bucket that RECEIVES the access logs is declared under.
const LOG_BUCKET_LOGICAL_ID: &str = "AuditLogs";

/// The template a row deploys: the bucket under `bucket` carrying the row's properties, beside
/// the bucket its access logs may be delivered to.
///
/// The destination is named with `Ref`, so the declaration resolves to the bucket THIS stack
/// created and the deployment creates it first.
fn template(bucket: &str, log_bucket: &str, properties: &Value) -> String {
    let mut declared = json!({ "BucketName": bucket });
    if let (Some(target), Some(source)) = (declared.as_object_mut(), properties.as_object()) {
        for (key, value) in source {
            target.insert(key.clone(), value.clone());
        }
    }
    json!({
        "Resources": {
            LOG_BUCKET_LOGICAL_ID: {
                "Type": "AWS::S3::Bucket",
                "Properties": { "BucketName": log_bucket },
            },
            BUCKET_LOGICAL_ID: {
                "Type": "AWS::S3::Bucket",
                "DependsOn": [LOG_BUCKET_LOGICAL_ID],
                "Properties": declared,
            },
        },
    })
    .to_string()
}

/// Deploy `body` as the stack's FIRST revision and answer the status it settled on.
async fn deployed(case: &str, router: &MultiServiceRouter, stack: &str, body: &str) -> String {
    let (code, created) = create_stack(router, stack, body, &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {created}"
    );
    settled_stack_status(case, router, REGION, stack).await
}

/// Submit `body` as the stack's next revision and answer the status it settled on.
async fn updated(case: &str, router: &MultiServiceRouter, stack: &str, body: &str) -> String {
    let (code, answered) = call(
        router,
        "UpdateStack",
        &[member("StackName", stack), member("TemplateBody", body)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: UpdateStack must be accepted, got {code} {answered}"
    );
    settled_stack_status(case, router, REGION, stack).await
}

/// The Transfer Acceleration state Amazon S3 itself reports for `bucket`, or `None` for a
/// bucket it reports no state for — which is the state a bucket is created in.
async fn accelerate_status(
    case: &str,
    router: &MultiServiceRouter,
    bucket: &str,
) -> Option<String> {
    let answer = s3(router, "GET", &format!("/{bucket}?accelerate"), b"").await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: GetBucketAccelerateConfiguration({bucket:?}) must answer 200, got {} {}",
        answer.status, answer.body
    );
    xml_text(&answer.body, "Status")
}

/// The destination bucket and the prefix Amazon S3 itself reports for `bucket`'s access logs,
/// or `None` for a bucket it reports no logging status for.
async fn logging_status(
    case: &str,
    router: &MultiServiceRouter,
    bucket: &str,
) -> Option<(String, String)> {
    let answer = s3(router, "GET", &format!("/{bucket}?logging"), b"").await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: GetBucketLogging({bucket:?}) must answer 200, got {} {}",
        answer.status, answer.body
    );
    let target = xml_text(&answer.body, "TargetBucket")?;
    Some((
        target,
        xml_text(&answer.body, "TargetPrefix").unwrap_or_default(),
    ))
}

/// RULE: the `AccelerationStatus` a template declares is the state the deployed bucket is in,
/// whichever of the published states it names — and a bucket that declares none is left in the
/// state every bucket is created in.
///
/// The rows differ along the declared value, which is what the rule generalises over.
#[tokio::test]
async fn the_declared_acceleration_state_is_the_state_the_bucket_is_in() {
    let rows: &[(&str, &str, Option<&str>)] = &[
        ("acceleration turned on", "enabled", Some("Enabled")),
        ("acceleration suspended", "suspended", Some("Suspended")),
    ];
    for (case, slug, expected) in rows {
        let router = router();
        let stack = format!("bucket-acceleration-{slug}");
        let bucket = format!("{stack}-store");
        let log_bucket = format!("{stack}-logs");
        let declared = json!({
            "AccelerateConfiguration": { "AccelerationStatus": expected.unwrap_or_default() }
        });
        let settled = deployed(
            case,
            &router,
            &stack,
            &template(&bucket, &log_bucket, &declared),
        )
        .await;
        assert_eq!(
            settled,
            status::CREATE_COMPLETE,
            "case {case:?}: the stack must reach CREATE_COMPLETE, got {settled:?}"
        );
        let reported = accelerate_status(case, &router, &bucket).await;
        assert_eq!(
            reported.as_deref(),
            *expected,
            "case {case:?}: expected the bucket to report {expected:?}, got {reported:?}"
        );
    }

    // A bucket whose declaration carries no acceleration at all is not accelerated: Amazon S3
    // reports no state for it.
    let case = "a bucket declaring no acceleration";
    let router = router();
    let stack = "bucket-acceleration-absent";
    let bucket = "bucket-acceleration-absent-store";
    let settled = deployed(
        case,
        &router,
        stack,
        &template(bucket, "bucket-acceleration-absent-logs", &json!({})),
    )
    .await;
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: the stack must reach CREATE_COMPLETE, got {settled:?}"
    );
    let reported = accelerate_status(case, &router, bucket).await;
    assert_eq!(
        reported, None,
        "case {case:?}: expected no state to be reported, got {reported:?}"
    );
}

/// RULE, in the other direction: an UPDATE that changes the declared `AccelerationStatus` is
/// applied to the bucket that exists — the stack settles `UPDATE_COMPLETE` and the new state is
/// what Amazon S3 reports.
#[tokio::test]
async fn an_update_that_flips_the_acceleration_state_is_applied_in_place() {
    let case = "the Transfer Acceleration state flipped from Enabled to Suspended";
    let router = router();
    let stack = "bucket-acceleration-flip";
    let bucket = "bucket-acceleration-flip-store";
    let log_bucket = "bucket-acceleration-flip-logs";
    let revision = |status: &str| {
        template(
            bucket,
            log_bucket,
            &json!({ "AccelerateConfiguration": { "AccelerationStatus": status } }),
        )
    };

    let settled = deployed(case, &router, stack, &revision("Enabled")).await;
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: the stack must reach CREATE_COMPLETE, got {settled:?}"
    );
    assert_eq!(
        accelerate_status(case, &router, bucket).await.as_deref(),
        Some("Enabled"),
        "case {case:?}: the created bucket must report the state the template declared"
    );

    let settled = updated(case, &router, stack, &revision("Suspended")).await;
    assert_eq!(
        settled,
        status::UPDATE_COMPLETE,
        "case {case:?}: expected the flip to be applied in place, the stack settled {settled:?}"
    );
    let reported = accelerate_status(case, &router, bucket).await;
    assert_eq!(
        reported.as_deref(),
        Some("Suspended"),
        "case {case:?}: expected the updated state to be reported, got {reported:?}"
    );
}

/// One row of the logging table: the case, the declaration the revision carries, and the
/// destination and prefix Amazon S3 must then report — `None` where it must report no logging.
type LoggingRow = (&'static str, Value, Option<(&'static str, &'static str)>);

/// One row of the schema table: the case, the slug its stack and buckets are named after, the
/// declaration, and the structure and member the validation must refuse — `None` for the
/// control, which is deployed.
type SchemaRow = (
    &'static str,
    &'static str,
    Value,
    Option<(&'static str, &'static str)>,
);

/// RULE: the `LoggingConfiguration` a template declares is the logging status the deployed
/// bucket carries — the destination it names, or the bucket itself where it names none, under
/// the prefix it states or none.
///
/// The rows differ along which halves of the configuration are declared, which is what the rule
/// generalises over.
#[tokio::test]
async fn the_declared_logging_configuration_is_the_status_the_bucket_carries() {
    let router = router();
    let stack = "bucket-logging";
    let bucket = "bucket-logging-store";
    let log_bucket = "bucket-logging-audit";

    let rows: &[LoggingRow] = &[
        (
            "logs delivered to the stack's own log bucket under a prefix",
            json!({
                "LoggingConfiguration": {
                    "DestinationBucketName": { "Ref": LOG_BUCKET_LOGICAL_ID },
                    "LogFilePrefix": "store/",
                }
            }),
            Some((log_bucket, "store/")),
        ),
        (
            "the prefix dropped, which delivers under none",
            json!({
                "LoggingConfiguration": {
                    "DestinationBucketName": { "Ref": LOG_BUCKET_LOGICAL_ID }
                }
            }),
            Some((log_bucket, "")),
        ),
        (
            "no destination declared, which logs the bucket to itself",
            json!({ "LoggingConfiguration": { "LogFilePrefix": "self/" } }),
            Some((bucket, "self/")),
        ),
    ];
    let mut first = true;
    for (case, declared, expected) in rows {
        let body = template(bucket, log_bucket, declared);
        let settled = if first {
            first = false;
            deployed(case, &router, stack, &body).await
        } else {
            updated(case, &router, stack, &body).await
        };
        let wanted = if settled == status::CREATE_COMPLETE {
            status::CREATE_COMPLETE
        } else {
            status::UPDATE_COMPLETE
        };
        assert_eq!(
            settled, wanted,
            "case {case:?}: the stack must settle complete, got {settled:?}"
        );
        let reported = logging_status(case, &router, bucket).await;
        let reported_pair = reported
            .as_ref()
            .map(|(target, prefix)| (target.as_str(), prefix.as_str()));
        assert_eq!(
            reported_pair, *expected,
            "case {case:?}: expected {expected:?}, got {reported_pair:?}"
        );
    }

    // ...and a revision that drops the property stops the delivery: the empty status is what
    // Amazon S3 is asked for, and it then reports no logging at all.
    let case = "the logging configuration dropped altogether";
    let settled = updated(
        case,
        &router,
        stack,
        &template(bucket, log_bucket, &json!({})),
    )
    .await;
    assert_eq!(
        settled,
        status::UPDATE_COMPLETE,
        "case {case:?}: expected the removal to be applied in place, got {settled:?}"
    );
    let reported = logging_status(case, &router, bucket).await;
    assert_eq!(
        reported, None,
        "case {case:?}: expected no logging status to be reported, got {reported:?}"
    );
}

/// The validation CloudFormation names for the check that holds a declaration's properties to
/// its type's schema. Source: `state::property_validation::PROPERTY_VALIDATION`.
const PROPERTY_VALIDATION: &str = "PROPERTY_VALIDATION";

/// The `EventType` a validation result is reported under, from the model's `EventType` enum
/// (`smithy_query(query="shape", shape="EventType")`).
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// The validation RESULTS `DescribeEvents` reports for `stack`: the resource, the reason and the
/// path of every event carrying a `ValidationName`, in the order the operation recorded them.
async fn validation_results(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<(String, String, String, String)> {
    let (code, body) = call(router, "DescribeEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the operation's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| xml_text(event, "EventType").as_deref() == Some(VALIDATION_ERROR))
        .map(|event| {
            (
                xml_text(event, "LogicalResourceId").unwrap_or_default(),
                xml_text(event, "ValidationName").unwrap_or_default(),
                xml_text(event, "ValidationStatusReason").unwrap_or_default(),
                xml_text(event, "ValidationPath").unwrap_or_default(),
            )
        })
        .collect()
}

/// RULE: a member a nested property structure of the type does not publish fails the OPERATION
/// at CloudFormation's own pre-deployment validation — one validation result naming the member
/// at its own pointer, nothing asked of Amazon S3 and the stack rolled back — and a declaration
/// naming only published members deploys.
///
/// The rows differ along which structure carries the member, and whether it is the owning API's
/// own spelling of a published one or a name the type publishes nothing for.
#[tokio::test]
async fn a_member_the_type_does_not_publish_is_refused_before_anything_is_deployed() {
    let rows: &[SchemaRow] = &[
        (
            "a logging configuration naming the owning API's spelling of the destination",
            "logging-api-spelling",
            json!({
                "LoggingConfiguration": { "TargetBucket": { "Ref": LOG_BUCKET_LOGICAL_ID } }
            }),
            Some(("LoggingConfiguration", "TargetBucket")),
        ),
        (
            "a logging configuration naming a member beside the published ones",
            "logging-extra-member",
            json!({
                "LoggingConfiguration": {
                    "DestinationBucketName": { "Ref": LOG_BUCKET_LOGICAL_ID },
                    "TargetGrants": [],
                }
            }),
            Some(("LoggingConfiguration", "TargetGrants")),
        ),
        (
            "an acceleration configuration naming the API's own member name",
            "acceleration-api-spelling",
            json!({ "AccelerateConfiguration": { "Status": "Enabled" } }),
            Some(("AccelerateConfiguration", "Status")),
        ),
        (
            "a control declaring only published members",
            "published-members-only",
            json!({
                "LoggingConfiguration": {
                    "DestinationBucketName": { "Ref": LOG_BUCKET_LOGICAL_ID },
                    "LogFilePrefix": "store/",
                },
                "AccelerateConfiguration": { "AccelerationStatus": "Enabled" },
            }),
            None,
        ),
    ];
    for (case, slug, declared, extraneous) in rows {
        let router = router();
        let stack = format!("bucket-schema-{slug}");
        let bucket = format!("{stack}-store");
        let log_bucket = format!("{stack}-logs");
        let settled = deployed(
            case,
            &router,
            &stack,
            &template(&bucket, &log_bucket, declared),
        )
        .await;
        let Some((property, member)) = extraneous else {
            assert_eq!(
                settled,
                status::CREATE_COMPLETE,
                "case {case:?}: the control must reach CREATE_COMPLETE, got {settled:?}"
            );
            assert_eq!(
                accelerate_status(case, &router, &bucket).await.as_deref(),
                Some("Enabled"),
                "case {case:?}: the control's acceleration state must read back"
            );
            let reported = logging_status(case, &router, &bucket).await;
            assert_eq!(
                reported,
                Some((log_bucket.clone(), "store/".to_string())),
                "case {case:?}: the control's logging status must read back, got {reported:?}"
            );
            assert!(
                validation_results(&router, case, &stack).await.is_empty(),
                "case {case:?}: the control must record no validation error"
            );
            continue;
        };
        assert_eq!(
            settled,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: expected the stack to roll back, it settled {settled:?}"
        );
        let results = validation_results(&router, case, &stack).await;
        let expected = vec![(
            BUCKET_LOGICAL_ID.to_string(),
            PROPERTY_VALIDATION.to_string(),
            format!("Unsupported property [{member}]"),
            format!("/Resources/{BUCKET_LOGICAL_ID}/Properties/{property}"),
        )];
        assert_eq!(
            results, expected,
            "case {case:?}: expected the validation result {expected:?}, got {results:?}"
        );
        // Nothing was asked of Amazon S3: a refusal at this stage deploys no resource of the
        // stack at all, so neither bucket the template declares is there.
        for named in [&bucket, &log_bucket] {
            let held = s3(&router, "HEAD", &format!("/{named}"), b"").await;
            assert_eq!(
                held.status, 404,
                "case {case:?}: no bucket must be created, HEAD {named} answered {}",
                held.status
            );
        }
    }
}

/// RULE: a value outside the set the type's schema states for the Transfer Acceleration status
/// fails the same pre-deployment validation — the operation deploys nothing, the stack rolls
/// back, and the validation result names the rejected value, the set the schema publishes and
/// the member's own pointer.
///
/// The rows differ along how the declared value misses the set: a word the set does not carry
/// at all, and a spelling that differs from one it carries only in case.
#[tokio::test]
async fn an_acceleration_status_outside_the_schemas_enum_is_refused_before_deployment() {
    let rows: &[(&str, &str, &str)] = &[
        ("a status the schema does not state at all", "disabled", "Disabled"),
        ("a status differing from one it states only in case", "lowercase", "enabled"),
    ];
    for (case, slug, declared) in rows {
        let router = router();
        let stack = format!("bucket-acceleration-{slug}");
        let bucket = format!("{stack}-store");
        let log_bucket = format!("{stack}-logs");
        let settled = deployed(
            case,
            &router,
            &stack,
            &template(
                &bucket,
                &log_bucket,
                &json!({ "AccelerateConfiguration": { "AccelerationStatus": declared } }),
            ),
        )
        .await;
        assert_eq!(
            settled,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: expected the stack to roll back, it settled {settled:?}"
        );
        let results = validation_results(&router, case, &stack).await;
        let expected = vec![(
            BUCKET_LOGICAL_ID.to_string(),
            PROPERTY_VALIDATION.to_string(),
            format!(
                "{declared} is not a valid enum value. Supported values: [{}]",
                S3_BUCKET_ACCELERATION_STATUS_VALUES.join(", ")
            ),
            format!(
                "/Resources/{BUCKET_LOGICAL_ID}/Properties/AccelerateConfiguration/\
                 AccelerationStatus"
            ),
        )];
        assert_eq!(
            results, expected,
            "case {case:?}: expected the validation result {expected:?}, got {results:?}"
        );
        let held = s3(&router, "HEAD", &format!("/{bucket}"), b"").await;
        assert_eq!(
            held.status, 404,
            "case {case:?}: no bucket must be created, HEAD answered {}",
            held.status
        );
    }
}
