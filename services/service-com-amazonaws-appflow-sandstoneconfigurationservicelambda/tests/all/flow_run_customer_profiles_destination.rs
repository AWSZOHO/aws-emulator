// SPDX-License-Identifier: CC0-1.0

//! A flow whose destination is an Amazon Connect Customer Profiles domain, driven over the
//! wire.
//!
//! **The rule under test.** A run of such a flow DELIVERS the records it read to the service
//! that owns the domain — that service holds the profiles the records are keyed onto, the
//! object types they are read through and the dead-letter queue the ones it cannot key are
//! reported on — so a delivery that cannot be MADE at all is a transfer that did not happen,
//! and the run ends in the service's modelled failure state naming which delivery could not
//! be made. A record the destination refuses is the other case entirely: it is counted as a
//! put failure of a run that still succeeded, which is asserted where both services are
//! mounted (`core/router/tests/all/appflow_customer_profiles_flow_run_ingestion.rs`), since a
//! suite of this crate can only ever see the AppFlow side of it.
//!
//! The rows differ along what makes the delivery impossible: no Customer Profiles answering
//! the call at all, a destination that names no profile object type to read the records
//! through, and a destination whose domain name is not a value that service addresses a
//! domain by. Every row records a RUN — the run is performed rather than reported as not
//! performed, which is what a destination this emulator does reach means — and moves nothing.
//! A second table takes both sides of the ceiling on how many records one run delivers.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::flow_lifecycle::{
    appflow_bucket_policy, appflow_with_engine, call, filter_task, on_demand_trigger,
    settled_runs, EVERY_RUN_ACTION, FIXTURE_ACCESS_KEY_ID, REGION,
};

/// The bucket these cases read their records out of, and the prefix they sit under.
const SOURCE_BUCKET: &str = "profiles-destination-source";
const SOURCE_PREFIX: &str = "inbound";

/// The one record every row's source file holds.
const SOURCE_RECORD: &str = r#"{"owner":"owner-a","ticket":"T-1"}"#;

/// The sentences a delivery that could not be made at all reports, one per class.
const PROFILES_UNREACHABLE: &str =
    "Amazon Connect Customer Profiles is not reachable from this emulator so the flow run was not performed.";
const NO_PROFILE_OBJECT_TYPE: &str =
    "The destination names no profile object type for the records this flow run transfers.";
const NO_PROFILES_DOMAIN: &str =
    "The Amazon Connect Customer Profiles domain the destination names does not exist.";

/// AppFlow and Amazon S3 on ONE engine — and NO Customer Profiles, which is the assembly
/// every row here runs in: the destination service answers nothing.
async fn emulator(case: &str) -> MultiServiceRouter {
    let (mut router, engine) = appflow_with_engine();
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    stand_up_bucket(case, &router, SOURCE_BUCKET).await;
    put_object(
        case,
        &router,
        SOURCE_BUCKET,
        &format!("{SOURCE_PREFIX}/tickets.json"),
        SOURCE_RECORD,
    )
    .await;
    router
}

/// One request addressed to the object store, path-style, answering its status and body.
async fn s3_request(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: &[u8],
) -> (u16, String) {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://s3.{REGION}.amazonaws.com{path}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={FIXTURE_ACCESS_KEY_ID}/20260101/{REGION}/s3/\
                 aws4_request, SignedHeaders=host, Signature=unverified"
            ),
        )
        .body(bytes::Bytes::copy_from_slice(body))
        .expect("the request builds");
    let (parts, answered) = router.dispatch(request).await.into_parts();
    (
        parts.status.as_u16(),
        String::from_utf8_lossy(&answered).to_string(),
    )
}

/// `PUT /<bucket>` and the policy AppFlow asks a caller to place on a bucket it reads.
async fn stand_up_bucket(case: &str, router: &MultiServiceRouter, bucket: &str) {
    let (status, body) = s3_request(router, "PUT", &format!("/{bucket}"), b"").await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateBucket of {bucket} to succeed, got {status} {body:?}"
    );
    let policy = appflow_bucket_policy(bucket, &EVERY_RUN_ACTION).to_string();
    let (status, body) = s3_request(router, "PUT", &format!("/{bucket}?policy"), policy.as_bytes())
        .await;
    assert_eq!(
        status, 204,
        "case {case:?}: expected PutBucketPolicy on {bucket} to succeed, got {status} {body:?}"
    );
}

/// `PUT /<bucket>/<key>` — Amazon S3's `PutObject`, as a client sends it.
async fn put_object(case: &str, router: &MultiServiceRouter, bucket: &str, key: &str, body: &str) {
    let (status, answered) =
        s3_request(router, "PUT", &format!("/{bucket}/{key}"), body.as_bytes()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {bucket}/{key} to be stored, got {status} {answered:?}"
    );
}

/// The Amazon S3 source every row reads.
fn s3_source() -> Value {
    json!({
        "connectorType": "S3",
        "sourceConnectorProperties": {
            "S3": { "bucketName": SOURCE_BUCKET, "bucketPrefix": SOURCE_PREFIX }
        }
    })
}

/// A Customer Profiles destination naming `domain_name`, and `object_type_name` where the row
/// names one.
fn customer_profiles_destination(domain_name: &str, object_type_name: Option<&str>) -> Value {
    let mut properties = json!({ "domainName": domain_name });
    if let Some(object_type_name) = object_type_name {
        properties["objectTypeName"] = json!(object_type_name);
    }
    json!({
        "connectorType": "CustomerProfiles",
        "destinationConnectorProperties": { "CustomerProfiles": properties }
    })
}

/// One row: the destination the flow names, and the sentence the run reports.
struct DeliveryRow {
    case: &'static str,
    domain_name: &'static str,
    object_type_name: Option<&'static str>,
    reason: &'static str,
}

fn rows() -> [DeliveryRow; 3] {
    [
        DeliveryRow {
            case: "a domain and an object type no Customer Profiles answers for",
            domain_name: "tickets-domain",
            object_type_name: Some("SupportTicket"),
            reason: PROFILES_UNREACHABLE,
        },
        DeliveryRow {
            case: "a destination naming no profile object type",
            domain_name: "tickets-domain",
            object_type_name: None,
            reason: NO_PROFILE_OBJECT_TYPE,
        },
        DeliveryRow {
            case: "a domain name outside the grammar that service addresses a domain by",
            domain_name: "tickets/other",
            object_type_name: Some("SupportTicket"),
            reason: NO_PROFILES_DOMAIN,
        },
    ]
}

/// RULE: a run whose destination is a Customer Profiles domain delivers its records to the
/// service that owns the domain, and a delivery that could not be made at all ends the run in
/// the service's modelled failure state naming which delivery could not be made.
#[tokio::test]
async fn a_delivery_that_cannot_be_made_ends_the_run_in_the_services_failure_state() {
    for row in rows() {
        let case = row.case;
        let router = emulator(case).await;
        let flow_name = "profiles-destination-flow";
        let created = call(
            &router,
            "/create-flow",
            &json!({
                "flowName": flow_name,
                "triggerConfig": on_demand_trigger(),
                "sourceFlowConfig": s3_source(),
                "destinationFlowConfigList": [customer_profiles_destination(
                    row.domain_name, row.object_type_name)],
                "tasks": [filter_task(&["owner", "ticket"])],
            }),
        )
        .await;
        assert!(
            created.is_ok(),
            "case {case:?}: expected CreateFlow to succeed, got {} {:?}",
            created.status,
            created.body
        );

        let started = call(&router, "/start-flow", &json!({ "flowName": flow_name })).await;
        assert!(
            started.is_ok(),
            "case {case:?}: expected StartFlow to succeed, got {} {:?}",
            started.status,
            started.body
        );
        let execution_id = started.string("executionId").to_string();
        assert!(
            !execution_id.is_empty(),
            "case {case:?}: expected an on-demand flow to record a run, got {:?}",
            started.body
        );

        let runs = settled_runs(&router, flow_name).await;
        let run = runs
            .iter()
            .find(|run| run.get("executionId").and_then(Value::as_str) == Some(&execution_id))
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            run.get("executionStatus").and_then(Value::as_str),
            Some("Error"),
            "case {case:?}: expected the run to end in the modelled failure state, got {run:?}"
        );
        assert_eq!(
            run.pointer("/executionResult/errorInfo/executionMessage")
                .and_then(Value::as_str),
            Some(row.reason),
            "case {case:?}: expected the run to report {:?}, got {run:?}",
            row.reason
        );
        assert_eq!(
            run.pointer("/executionResult/recordsProcessed")
                .and_then(Value::as_i64),
            Some(0),
            "case {case:?}: expected a run that delivered nothing to report no record moved, \
             got {run:?}"
        );
    }
}

/// RULE: one run delivers at most [`MAX_INGESTED_RECORDS_PER_RUN`] records to a destination
/// that takes records one by one, and a source holding more ends the run in the modelled
/// failure state naming the ceiling rather than delivering the part that fitted.
///
/// Both sides of the ceiling, so the allowance is spent where the records are rendered rather
/// than counted afterwards: the run at the ceiling gets as far as the DELIVERY (which this
/// assembly, holding no Customer Profiles, cannot complete), and the one past it never does.
#[tokio::test]
async fn a_source_past_the_delivery_ceiling_is_refused_before_anything_is_delivered() {
    let ceiling = service_com_amazonaws_appflow_sandstoneconfigurationservicelambda::state::
        MAX_INGESTED_RECORDS_PER_RUN;
    for (case, records, reason) in [
        ("as many records as one run delivers", ceiling, PROFILES_UNREACHABLE),
        (
            "one record too many",
            ceiling + 1,
            "The source location holds more records than one run of this emulator delivers to this destination.",
        ),
    ] {
        let (mut router, engine) = appflow_with_engine();
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        stand_up_bucket(case, &router, SOURCE_BUCKET).await;
        // One CSV file: a header row, then `records` rows under it.
        let mut body = String::from("owner,ticket\n");
        for index in 0..records {
            body.push_str(&format!("owner-{index},T-{index}\n"));
        }
        put_object(
            case,
            &router,
            SOURCE_BUCKET,
            &format!("{SOURCE_PREFIX}/many.csv"),
            &body,
        )
        .await;

        let flow_name = "delivery-ceiling-flow";
        let created = call(
            &router,
            "/create-flow",
            &json!({
                "flowName": flow_name,
                "triggerConfig": on_demand_trigger(),
                "sourceFlowConfig": s3_source(),
                "destinationFlowConfigList": [customer_profiles_destination(
                    "tickets-domain", Some("SupportTicket"))],
                "tasks": [filter_task(&["owner", "ticket"])],
            }),
        )
        .await;
        assert!(
            created.is_ok(),
            "case {case:?}: expected CreateFlow to succeed, got {} {:?}",
            created.status,
            created.body
        );
        let started = call(&router, "/start-flow", &json!({ "flowName": flow_name })).await;
        assert!(
            started.is_ok(),
            "case {case:?}: expected StartFlow to succeed, got {} {:?}",
            started.status,
            started.body
        );

        let runs = settled_runs(&router, flow_name).await;
        let run = runs.first().cloned().unwrap_or(Value::Null);
        assert_eq!(
            run.pointer("/executionResult/errorInfo/executionMessage")
                .and_then(Value::as_str),
            Some(reason),
            "case {case:?}: expected the run of {records} records to report {reason:?}, got \
             {run:?}"
        );
    }
}
