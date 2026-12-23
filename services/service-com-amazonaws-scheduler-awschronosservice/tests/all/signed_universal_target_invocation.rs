// SPDX-License-Identifier: CC0-1.0

//! A schedule's UNIVERSAL target is invoked on an emulator that VERIFIES every request
//! signature — the way this emulator serves traffic — and not only on one that waves
//! signatures through.
//!
//! RULE: an occurrence's own call is made as a CALLER of the emulated service it names, so it
//! carries the signature that service's front door verifies: a schedule whose `Target.Arn` is
//! `arn:<partition>:scheduler:::aws-sdk:<service>:<operation>` invokes that operation with
//! `Target.Input` as its own request whether or not the emulator checks signatures, and the
//! effect the called service holds afterwards is the same either way. Every other invocation
//! suite in this crate drives a router that verifies nothing, so this is the one that holds the
//! occurrence's call to the front door a client's own call passes through.
//!
//! The rows span the class rather than one case: they differ along the service and the
//! operation the universal target names, hence along the protocol the call is put on the wire
//! with (one REST service, one RPC service), along where the request binds the resource it acts
//! on (a path-bound ARN, a member of the body) and along which reader the effect is read back
//! through.
//!
//! Nothing here waits for a fixed span: every row states its one occurrence [`LEAD`] seconds
//! ahead and each wait watches for the CONDITION it expects until a generous deadline.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The `at(...)` expression builder and the poll interval this crate's invocation suites share
// (`tests/all/schedule_invocation.rs`), and the account every emulated ARN carries.
use crate::schedule_invocation::{at_expression_body, seconds_from_now, POLL_INTERVAL};
use crate::wire_harness::{account_id, encode_label};

/// The Region every call below is signed for.
const REGION: &str = "eu-west-2";

/// How far ahead of the write that states it a row's one occurrence falls. Pinned immediately
/// before that write, so the row's further calls are made while the instant is still ahead
/// however loaded the host is.
const LEAD: u64 = 6;

/// How long a wait watches for the condition it expects: room for the invocation clock's tick
/// and the in-process call on a host running every suite at once, not a latency expectation.
const PATIENCE: Duration = Duration::from_secs(90);

/// The scheduler service principal a schedule's execution role must trust.
const SCHEDULER_PRINCIPAL: &str = "scheduler.amazonaws.com";

/// The tag key an occurrence's own request writes, and the value it carries.
const MARKER_KEY: &str = "scheduled-marker";
const MARKER_VALUE: &str = "fired";

/// The credential one call is signed with: the key pair this process publishes once request
/// authentication is on, which is the account's own.
struct Signer {
    access_key_id: String,
    secret_access_key: String,
}

impl Signer {
    fn published() -> Self {
        let minted = ::emulator_server::request_authentication::SigV4Authenticator::minted_credentials()
            .expect("turning request authentication on publishes this process's keys");
        Self {
            access_key_id: minted.access_key_id.clone(),
            secret_access_key: minted.secret_access_key.clone(),
        }
    }
}

/// The emulator every row runs against: EventBridge Scheduler, the services a row's universal
/// target names and IAM, on ONE engine — with request authentication ON, as the emulator serves
/// traffic.
fn authenticating_emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    router.register_service(
        service_com_amazonaws_scheduler_awschronosservice::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_mq_mq::EmulatedService::new(engine));
    router
}

/// One SIGNED call to `signing_name`, addressed and signed the way a client's own call is: the
/// shared in-process signer writes the `Authorization` the emulator's verifier re-signs over.
async fn signed(
    router: &MultiServiceRouter,
    signer: &Signer,
    signing_name: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> (u16, Vec<u8>) {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host.as_str());
    for (field, value) in headers {
        builder = builder.header(*field, *value);
    }
    let mut request = builder.body(body).expect("a well-formed test request");
    ::service_common::in_process_sigv4::sign_in_process_request_as(
        &mut request,
        signing_name,
        REGION,
        &signer.access_key_id,
        &signer.secret_access_key,
    )
    .await
    .expect("the request signs");
    let (parts, payload) = request.into_parts();
    let response = router
        .dispatch(::http::Request::from_parts(
            parts,
            ::bytes::Bytes::from(payload),
        ))
        .await;
    (response.status().as_u16(), response.body().to_vec())
}

/// One signed restJson1 call, answered as the document it is.
async fn rest_json(
    router: &MultiServiceRouter,
    signer: &Signer,
    signing_name: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let (headers, payload) = match body {
        Some(document) => (
            vec![("content-type", "application/json")],
            document.to_string().into_bytes(),
        ),
        None => (Vec::new(), Vec::new()),
    };
    let (status, answered) = signed(
        router,
        signer,
        signing_name,
        method,
        path,
        &headers,
        payload,
    )
    .await;
    (status, document_of(&answered))
}

/// One signed awsJson1_0 call against Amazon SQS, answered as the document it is.
async fn sqs(
    router: &MultiServiceRouter,
    signer: &Signer,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let target = format!("AmazonSQS.{operation}");
    let (status, answered) = signed(
        router,
        signer,
        "sqs",
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.0"),
            ("x-amz-target", target.as_str()),
        ],
        body.to_string().into_bytes(),
    )
    .await;
    (status, document_of(&answered))
}

/// One signed awsQuery call against IAM, answered as the XML text it is.
async fn iam(
    router: &MultiServiceRouter,
    signer: &Signer,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-08");
    for (name, value) in params {
        body.push('&');
        body.push_str(&encode_label(name));
        body.push('=');
        body.push_str(&encode_label(value));
    }
    let (status, answered) = signed(
        router,
        signer,
        "iam",
        "POST",
        "/",
        &[("content-type", "application/x-www-form-urlencoded")],
        body.into_bytes(),
    )
    .await;
    (status, String::from_utf8_lossy(&answered).to_string())
}

/// An answer's body as the document it is; an empty body is no document at all.
fn document_of(answered: &[u8]) -> Value {
    if answered.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(answered).unwrap_or(Value::Null)
    }
}

/// A role EventBridge Scheduler may assume, granted each `(action, resource)` pair — the pair
/// AWS documents for an execution role: a trust policy for the scheduler service principal and
/// the permission the schedule's own call needs.
async fn given_execution_role(
    router: &MultiServiceRouter,
    signer: &Signer,
    case: &str,
    name: &str,
    grants: &[(&str, &str)],
) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": SCHEDULER_PRINCIPAL },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let (status, created) = iam(
        router,
        signer,
        "CreateRole",
        &[("RoleName", name), ("AssumeRolePolicyDocument", &trust)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole answered {status}: {created}"
    );
    let statements: Vec<Value> = grants
        .iter()
        .map(|(action, resource)| {
            json!({ "Effect": "Allow", "Action": action, "Resource": resource })
        })
        .collect();
    let policy = json!({ "Version": "2012-10-17", "Statement": statements }).to_string();
    let (status, written) = iam(
        router,
        signer,
        "PutRolePolicy",
        &[
            ("RoleName", name),
            ("PolicyName", "invoke-the-target"),
            ("PolicyDocument", &policy),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRolePolicy answered {status}: {written}"
    );
    // The ARN IAM holds a role under is the total function of the account and the name a role
    // ARN is, so it is stated rather than read out of the answer.
    format!("arn:aws:iam::{}:role/{name}", account_id())
}

/// WHICH service's tag write a row's universal target names.
#[derive(Debug, Clone, Copy)]
enum Called {
    /// The managed message-broker service's `mq:createTags`, a REST call binding the resource
    /// its request names to the PATH.
    Broker,
    /// The queue service's `sqs:tagQueue`, an RPC call naming the resource in its body.
    Queue,
}

impl Called {
    /// The universal target ARN naming that call, in the lowerCamelCase the AWS SDK family
    /// names an operation in.
    fn target(self) -> &'static str {
        match self {
            Self::Broker => "arn:aws:scheduler:::aws-sdk:mq:createTags",
            Self::Queue => "arn:aws:scheduler:::aws-sdk:sqs:tagQueue",
        }
    }

    /// The IAM action that operation publishes, which is the one a universal target naming it
    /// is subject to (each service's own entry in the IAM Service Authorization Reference).
    fn action(self) -> &'static str {
        match self {
            Self::Broker => "mq:CreateTags",
            Self::Queue => "sqs:TagQueue",
        }
    }
}

/// One row of the table.
struct Row {
    case: &'static str,
    called: Called,
}

const ROWS: &[Row] = &[
    Row {
        case: "a REST service's tag write, whose request names the resource by ARN",
        called: Called::Broker,
    },
    Row {
        case: "an RPC service's tag write, whose request names the resource by url",
        called: Called::Queue,
    },
];

/// What one prepared row carries into the assertion on its occurrence.
struct Prepared {
    case: &'static str,
    called: Called,
    /// The ARN of the resource the row's request acts on, which is what its grant is scoped to.
    resource: String,
    /// The address that resource's own reader is asked about it by: its ARN, or the url the
    /// service that addresses a resource by url serves for it.
    address: String,
}

/// RULE: the occurrence's call is made as a signed caller of the service it names, so a
/// universal target is invoked on an emulator that verifies signatures exactly as on one that
/// does not — and the called service holds the invoked operation's own effect afterwards.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_universal_target_is_invoked_on_an_authenticating_emulator() {
    let emulator = authenticating_emulator();
    let signer = Signer::published();
    let mut prepared = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        prepared.push(armed(&emulator, &signer, index, row).await);
    }
    for state in &prepared {
        let case = state.case;
        let deadline = Instant::now() + PATIENCE;
        loop {
            let tags = tags_of(&emulator, &signer, state).await;
            if tags[MARKER_KEY].as_str() == Some(MARKER_VALUE) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the occurrence to make the {} call the universal target \
                 names, tagging {} with {MARKER_VALUE:?}, got {tags:?}",
                state.called.target(),
                state.resource
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// Create the row's resource and its execution role, and arm the schedule whose one occurrence
/// makes the row's own call.
async fn armed(
    emulator: &MultiServiceRouter,
    signer: &Signer,
    index: usize,
    row: &'static Row,
) -> Prepared {
    let case = row.case;
    let (resource, address) = given_resource(emulator, signer, case, index, row.called).await;
    let role = given_execution_role(
        emulator,
        signer,
        case,
        &format!("signed-universal-role-{index}"),
        &[(row.called.action(), resource.as_str())],
    )
    .await;
    // The request document's own spelling of the invoked operation's members, which is the one
    // a write of such a target is served for; the builder maps it onto that model's wire names.
    let input = match row.called {
        Called::Broker => json!({ "ResourceArn": resource, "Tags": { MARKER_KEY: MARKER_VALUE } }),
        Called::Queue => json!({ "QueueUrl": address, "Tags": { MARKER_KEY: MARKER_VALUE } }),
    }
    .to_string();
    let name = format!("signed-universal-{index}");
    let (status, created) = rest_json(
        emulator,
        signer,
        "scheduler",
        "POST",
        &format!("/schedules/{name}"),
        Some(json!({
            "ScheduleExpression": format!("at({})", at_expression_body(seconds_from_now(LEAD))),
            "ScheduleExpressionTimezone": "UTC",
            "FlexibleTimeWindow": { "Mode": "OFF" },
            "State": "ENABLED",
            "Target": {
                "Arn": row.called.target(),
                "RoleArn": role,
                "Input": input,
            },
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateSchedule answered {status} {created}"
    );
    Prepared {
        case,
        called: row.called,
        resource,
        address,
    }
}

/// The resource a row's call acts on: its ARN, and the address its own service is asked about
/// it by.
async fn given_resource(
    router: &MultiServiceRouter,
    signer: &Signer,
    case: &str,
    index: usize,
    called: Called,
) -> (String, String) {
    match called {
        Called::Broker => {
            let (status, created) = rest_json(
                router,
                signer,
                "mq",
                "POST",
                "/v1/configurations",
                Some(json!({
                    "engineType": "ACTIVEMQ",
                    "name": format!("cfg-signed-{index}"),
                })),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: CreateConfiguration answered {status} {created}"
            );
            let arn = created["arn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no arn in {created}"))
                .to_string();
            (arn.clone(), arn)
        }
        Called::Queue => {
            let (status, created) = sqs(
                router,
                signer,
                "CreateQueue",
                &json!({ "QueueName": format!("queue-signed-{index}") }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: CreateQueue answered {status} {created}"
            );
            let url = created["QueueUrl"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl in {created}"))
                .to_string();
            let (status, attributes) = sqs(
                router,
                signer,
                "GetQueueAttributes",
                &json!({ "QueueUrl": url, "AttributeNames": ["QueueArn"] }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: GetQueueAttributes answered {status} {attributes}"
            );
            let arn = attributes["Attributes"]["QueueArn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no QueueArn in {attributes}"))
                .to_string();
            (arn, url)
        }
    }
}

/// The tags the called service's OWN reader reports for the row's resource.
async fn tags_of(router: &MultiServiceRouter, signer: &Signer, state: &Prepared) -> Value {
    let case = state.case;
    match state.called {
        Called::Broker => {
            let (status, read) = rest_json(
                router,
                signer,
                "mq",
                "GET",
                &format!("/v1/tags/{}", encode_label(&state.address)),
                None,
            )
            .await;
            assert_eq!(status, 200, "case {case:?}: ListTags answered {status} {read}");
            read["tags"].clone()
        }
        Called::Queue => {
            let (status, read) = sqs(
                router,
                signer,
                "ListQueueTags",
                &json!({ "QueueUrl": state.address }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: ListQueueTags answered {status} {read}"
            );
            read["Tags"].clone()
        }
    }
}
