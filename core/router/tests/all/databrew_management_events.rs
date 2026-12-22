// SPDX-License-Identifier: CC0-1.0

//! AWS Glue DataBrew control-plane calls in CloudTrail event history, across two services on
//! one engine.
//!
//! RULE: a service that serves a control-plane API call records it as a management event of
//! that service, so `cloudtrail:LookupEvents` reports the call under its own `eventName` with
//! the serving service's `eventSource` — the members the request carried as
//! `requestParameters`, what a mutating call answered as `responseElements`, and, for a call
//! the handler refused, the fault shape's name as `errorCode` beside the sentence the caller
//! was answered with.
//!
//! Only a cross-service suite can pin this: the record is written by the service that SERVES
//! the call (DataBrew, restJson1) and read back through CloudTrail (awsJson1_1) — two services
//! over ONE engine, as `core/router/src/lib.rs` mounts them.
//!
//! Every call goes over the wire, on a router with request authentication off as every suite
//! in this crate runs it. Assembling the whole router costs stack (see `boot_serve.rs`), so it
//! is built — and the requests driven — on a sized thread.

use std::sync::Arc;

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// Keep this at or above `boot_serve.rs`'s stack: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region every call below is signed for, and so the Region the records live in.
const REGION: &str = "us-west-2";

/// The access key id every call carries.
const ACCESS_KEY_ID: &str = "AKIDTEST";

/// The `eventSource` CloudTrail stamps on an AWS Glue DataBrew management event.
const DATABREW_EVENT_SOURCE: &str = "databrew.amazonaws.com";

/// The role a profile job runs as.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/brew";

/// What one call answered.
struct Answer {
    status: u16,
    body: bytes::Bytes,
}

impl Answer {
    fn json(&self) -> Value {
        if self.body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&self.body).unwrap_or(Value::Null)
        }
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

/// Dispatch one request signed for `signing_name`.
fn dispatch(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    signing_name: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: bytes::Bytes,
) -> Answer {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host.clone())
        .header(
            // The signature is never checked: this router runs with authentication off.
            // What the scope carries is the key id and the Region a handler reads.
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential={ACCESS_KEY_ID}/20260101/{REGION}/{signing_name}/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        );
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder.body(body).expect("a well-formed request");
    let response = runtime.block_on(router.dispatch(request));
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        body,
    }
}

/// One restJson1 call to DataBrew: the modelled method and URI, with the members in the body.
fn databrew(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    method: &str,
    path: &str,
    body: &Value,
) -> Answer {
    dispatch(
        router,
        runtime,
        "databrew",
        method,
        path,
        &[("content-type", "application/json")],
        bytes::Bytes::from(body.to_string()),
    )
}

/// `cloudtrail:LookupEvents` filtered on one attribute, answering each event's
/// `CloudTrailEvent` document.
fn lookup(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    attribute_key: &str,
    attribute_value: &str,
) -> Vec<Value> {
    let answered = dispatch(
        router,
        runtime,
        "cloudtrail",
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("x-amz-target", "CloudTrail_20131101.LookupEvents"),
        ],
        bytes::Bytes::from(
            json!({
                "LookupAttributes": [{
                    "AttributeKey": attribute_key,
                    "AttributeValue": attribute_value,
                }],
            })
            .to_string(),
        ),
    );
    assert_eq!(
        answered.status,
        200,
        "LookupEvents({attribute_key}={attribute_value}) must succeed, got {} with {:?}",
        answered.status,
        answered.text()
    );
    answered.json()["Events"]
        .as_array()
        .unwrap_or_else(|| panic!("LookupEvents reports an Events list, got {}", answered.text()))
        .iter()
        .map(|event| {
            let document = event["CloudTrailEvent"]
                .as_str()
                .unwrap_or_else(|| panic!("an event carries its CloudTrailEvent: {event}"));
            serde_json::from_str(document)
                .unwrap_or_else(|error| panic!("CloudTrailEvent is JSON ({error}): {document}"))
        })
        .collect()
}

/// The one record among `events` whose `requestParameters.Name` is `job`.
fn record_of<'a>(case: &str, events: &'a [Value], job: &str) -> &'a Value {
    let found: Vec<&Value> = events
        .iter()
        .filter(|event| event.pointer("/requestParameters/Name") == Some(&json!(job)))
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one record naming the job {job:?}, got {events:?}"
    );
    found[0]
}

#[test]
fn databrew_profile_job_calls_are_in_cloudtrail_event_history() {
    std::thread::Builder::new()
        .name("databrew-management-events".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            router.set_request_authentication(false);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a current-thread runtime");

            // The dataset the accepted job profiles.
            let dataset = databrew(
                &router,
                &runtime,
                "POST",
                "/datasets",
                &json!({
                    "Name": "trail-orders",
                    "Format": "CSV",
                    "Input": {
                        "S3InputDefinition": {"Bucket": "brew-trail", "Key": "input/rows.csv"},
                    },
                }),
            );
            assert_eq!(
                dataset.status,
                200,
                "the dataset must be created, got {} with {:?}",
                dataset.status,
                dataset.text()
            );

            // The two calls this suite is about: one the handler serves, one it refuses for a
            // dataset the account holds nothing under.
            let accepted = databrew(
                &router,
                &runtime,
                "POST",
                "/profileJobs",
                &json!({
                    "Name": "trail-profile",
                    "DatasetName": "trail-orders",
                    "RoleArn": ROLE_ARN,
                    "OutputLocation": {"Bucket": "brew-trail", "Key": "profiles/"},
                }),
            );
            assert_eq!(
                accepted.status,
                200,
                "the profile job must be created, got {} with {:?}",
                accepted.status,
                accepted.text()
            );
            let refused = databrew(
                &router,
                &runtime,
                "POST",
                "/profileJobs",
                &json!({
                    "Name": "trail-orphan",
                    "DatasetName": "never-created",
                    "RoleArn": ROLE_ARN,
                    "OutputLocation": {"Bucket": "brew-trail", "Key": "profiles/"},
                }),
            );
            assert_eq!(
                refused.status,
                404,
                "a profile job over an absent dataset is a 404, got {} with {:?}",
                refused.status,
                refused.text()
            );
            let refused_body = refused.json();
            let refusal_message = refused_body
                .get("Message")
                .or_else(|| refused_body.get("message"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();

            // Both calls are in event history, found the way a client audits them: a lookup
            // by the operation's name.
            let by_name = lookup(&router, &runtime, "EventName", "CreateProfileJob");
            assert_eq!(
                by_name.len(),
                2,
                "both CreateProfileJob calls are recorded, got {by_name:?}"
            );

            // The accepted call's record: the parameters it carried, the name it answered,
            // and no error code at all.
            let created = record_of("the accepted call", &by_name, "trail-profile");
            assert_eq!(
                (
                    created.get("eventSource"),
                    created.get("awsRegion"),
                    created.get("readOnly"),
                    created.get("errorCode"),
                    created.pointer("/requestParameters/DatasetName"),
                    created.pointer("/requestParameters/RoleArn"),
                    created.pointer("/requestParameters/OutputLocation/Bucket"),
                    created.pointer("/requestParameters/OutputLocation/Key"),
                    created.pointer("/responseElements/Name"),
                ),
                (
                    Some(&json!(DATABREW_EVENT_SOURCE)),
                    Some(&json!(REGION)),
                    Some(&json!(false)),
                    None,
                    Some(&json!("trail-orders")),
                    Some(&json!(ROLE_ARN)),
                    Some(&json!("brew-trail")),
                    Some(&json!("profiles/")),
                    Some(&json!("trail-profile")),
                ),
                "case \"the accepted call\": the record must echo the request and the name it \
                 answered, got {created}"
            );

            // The refused call's record: the same event source, the fault shape's name, the
            // dataset nothing holds, and no response at all.
            let orphan = record_of("the refused call", &by_name, "trail-orphan");
            assert_eq!(
                (
                    orphan.get("eventSource"),
                    orphan.get("errorCode").and_then(Value::as_str),
                    orphan.get("errorMessage").and_then(Value::as_str),
                    orphan.pointer("/requestParameters/DatasetName"),
                    orphan.get("responseElements"),
                ),
                (
                    Some(&json!(DATABREW_EVENT_SOURCE)),
                    Some("ResourceNotFoundException"),
                    Some(refusal_message.as_str()),
                    Some(&json!("never-created")),
                    // A refused call answered nothing, so the record reports no response.
                    Some(&Value::Null),
                ),
                "case \"the refused call\": the record must carry the refusal the caller saw, \
                 got {orphan}"
            );

            // The same records are reachable by the other attribute a client audits a whole
            // service with: its event source.
            let by_source = lookup(&router, &runtime, "EventSource", DATABREW_EVENT_SOURCE);
            let names: Vec<&str> = by_source
                .iter()
                .filter_map(|event| event.get("eventName").and_then(Value::as_str))
                .collect();
            assert!(
                names.iter().filter(|name| **name == "CreateProfileJob").count() == 2
                    && names.contains(&"CreateDataset"),
                "a lookup by event source reports every DataBrew call, got {names:?}"
            );
        })
        .expect("spawn the DataBrew management-event thread")
        .join()
        .expect("DataBrew control-plane calls must be in CloudTrail event history");
}
