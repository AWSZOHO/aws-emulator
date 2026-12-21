// SPDX-License-Identifier: CC0-1.0

//! Which half a constraint clause of AWS IoT states, and which NAME its refusal resolves the
//! error shape under.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `iot` signing name — so what is asserted is what an AWS SDK client
//! would see rather than an internal function's return value.
//!
//! Three rules are under test, each over a SET of inputs rather than one request:
//!
//! * which half of a `@length` clause a member is stated with is a fact about the MEMBER:
//!   the name a certificate provider is addressed by and the free-text reason a certificate
//!   transfer is refused with are stated with the bound ALONE — `Value at '<member>' failed to
//!   satisfy constraint: Member must have length less than or equal to <bound>` — on every
//!   operation that carries them and in whatever binding, while every other string member
//!   keeps the text the request submitted;
//! * which half an ENUMERATED clause is stated with is a fact about the member AND the
//!   enumerated TYPE it is bound to: the status a certificate REGISTRATION proposes
//!   (`CertificateStatus`) advertises its set alone, while every other enumerated member —
//!   the status a listing of command executions filters on, which carries the very same member
//!   name at `CommandExecutionStatus`, the status a listing of jobs filters on, and the status
//!   an update moves a certificate TO — is stated beside the value that was rejected;
//! * which error SHAPE a constraint refusal names is a fact about the ANSWERING operation:
//!   this service's classic surface refuses an invalid request with its legacy bad-request
//!   shape, named in `x-amzn-errortype` qualified with the service's published API doc
//!   namespace, while the operations that answer the generic validation shape
//!   (`src/service/modelled_refusal.rs`) name that one bare.
//!
//! The bounds, expressions and value sets each row names come from the model
//! (`smithy_query(query="shape",shape="CertificateProviderName,Message,CertificateStatus,CommandExecutionStatus")`:
//! `CertificateProviderName` is `length 1..128`, `Message` is `length 0..128`), and the last
//! test of each group is the other side of its rule — an input every constraint admits draws
//! no clause at all.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request in this suite is signed for. No refusal here is regional, so no
/// assertion depends on it.
const REGION: &str = "ap-south-1";

/// `InvalidRequestException` as the classic surface of AWS IoT names it in `x-amzn-errortype`:
/// the shape name, a `:`, and the service's published API doc namespace.
const QUALIFIED_INVALID_REQUEST: &str =
    "InvalidRequestException:http://iot.amazonaws.com/doc/2015-10-02/";

/// The same shape as the operations that answer the generic validation shape name it: declared
/// in this service's own namespace, so it travels bare.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A `certificateId` of the modelled form (`length 64..64`, every character a hexadecimal
/// digit), so a row about another member of the same request earns one clause only.
fn well_formed_certificate_id() -> String {
    "a".repeat(64)
}

/// A SigV4 `Authorization` header whose credential scope names the `iot` signing name: the
/// scope is how the router picks the claiming service. The signature itself is never checked
/// here — the harness turns request authentication off, exactly as an unauthenticated emulator
/// runs.
fn signed_for_iot() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTIOT/20260101/{REGION}/iot/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    /// The `x-amzn-errortype` header, verbatim — including any namespace the shape name is
    /// qualified with.
    error_type: Option<String>,
    body: Value,
}

impl Reply {
    /// The `message` the body carries, or `""` when it carries none.
    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// The emulator under test: ONE shared engine with the IoT service mounted on it, reached the
/// way the production router reaches it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let host = format!("iot.{REGION}.amazonaws.com");
        let payload = body.map_or_else(bytes::Bytes::new, |value| {
            bytes::Bytes::from(serde_json::to_vec(value).expect("a request body serializes"))
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", host)
            .header("authorization", signed_for_iot())
            .header("content-type", "application/json")
            .body(payload)
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_type,
            body,
        }
    }
}

/// AWS's counted envelope over the one clause a request earned.
fn envelope(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// One refused request about a member past its `@length` maximum: how it is addressed, the
/// member its clause is about, the text it sent for that member and the bound that text broke.
struct LengthRow {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    member: &'static str,
    rejected: String,
    maximum: usize,
}

/// The rows about the two members this service states the bound ALONE for: the name a
/// certificate provider is addressed by, through every operation that addresses one and in the
/// URI label each binds it at, and the reason a certificate transfer is refused with, in the
/// body of the operation that carries it.
fn members_stated_without_their_text() -> Vec<LengthRow> {
    // One character past `CertificateProviderName`'s maximum, every character its expression
    // admits, so the only clause is the length one.
    let over_long_name = "p".repeat(129);
    // One character past `Message`'s maximum. Its expression admits every character, so this
    // free-text reason breaks the bound alone.
    let over_long_reason = "refused by the receiving fleet owner; ".repeat(4);
    assert!(
        over_long_reason.chars().count() > 128,
        "setup: the reject reason must break the bound, got {} characters",
        over_long_reason.chars().count()
    );

    let mut rows = Vec::new();
    for (case, method, body) in [
        (
            "CreateCertificateProvider with a provider name past its maximum",
            "POST",
            Some(json!({
                "lambdaFunctionArn": "arn:aws:lambda:ap-south-1:000000000000:function:cpp",
                "accountDefaultForOperations": ["CreateCertificateFromCsr"],
            })),
        ),
        (
            "UpdateCertificateProvider with a provider name past its maximum",
            "PUT",
            Some(json!({
                "lambdaFunctionArn": "arn:aws:lambda:ap-south-1:000000000000:function:cpp",
            })),
        ),
        (
            "DescribeCertificateProvider with a provider name past its maximum",
            "GET",
            None,
        ),
        (
            "DeleteCertificateProvider with a provider name past its maximum",
            "DELETE",
            None,
        ),
    ] {
        rows.push(LengthRow {
            case,
            method,
            path: format!("/certificate-providers/{over_long_name}"),
            body,
            member: "certificateProviderName",
            rejected: over_long_name.clone(),
            maximum: 128,
        });
    }
    rows.push(LengthRow {
        case: "RejectCertificateTransfer with a reject reason past its maximum",
        method: "PATCH",
        path: format!(
            "/reject-certificate-transfer/{}",
            well_formed_certificate_id()
        ),
        body: Some(json!({ "rejectReason": over_long_reason })),
        member: "rejectReason",
        rejected: over_long_reason.clone(),
        maximum: 128,
    });
    rows
}

/// RULE: the name a certificate provider is addressed by and the reason a certificate transfer
/// is refused with are stated with the bound ALONE when they break their `@length`, on every
/// operation that carries them and in whatever binding.
#[tokio::test]
async fn the_provider_name_and_the_reject_reason_are_stated_without_their_text() {
    for row in members_stated_without_their_text() {
        // A fresh emulator per row: a constraint refusal is decided by the REQUEST, so it must
        // not depend on what another row left behind.
        let emulator = Emulator::new();
        let reply = emulator.call(row.method, &row.path, row.body.as_ref()).await;
        assert_eq!(
            reply.status, 400,
            "case {:?}: expected status 400, got {} {:?}",
            row.case, reply.status, reply.body
        );
        let expected = envelope(&format!(
            "Value at '{}' failed to satisfy constraint: Member must have length less than or \
             equal to {}",
            row.member, row.maximum
        ));
        assert_eq!(
            reply.message(),
            expected,
            "case {:?}: expected message {expected:?}, got {:?}",
            row.case,
            reply.message()
        );
        assert!(
            !reply.message().contains(&format!("Value '{}'", row.rejected)),
            "case {:?}: expected the clause to state no value, got {:?}",
            row.case,
            reply.message()
        );
    }
}

/// The other side of that rule: a string member of the same class that is NOT one of those two
/// is still stated with the text the request submitted, so the rows above are about the member
/// and not about the constraint class or the operation.
#[tokio::test]
async fn another_member_past_the_same_bound_still_quotes_its_text() {
    let over_long_thing_name = "t".repeat(129);
    let over_long_template_id = "j".repeat(65);
    let rows = vec![
        LengthRow {
            case: "CreateThing with a thing name past its maximum",
            method: "POST",
            path: format!("/things/{over_long_thing_name}"),
            body: Some(json!({})),
            member: "thingName",
            rejected: over_long_thing_name.clone(),
            maximum: 128,
        },
        LengthRow {
            case: "DeleteJobTemplate with a job template id past its maximum",
            method: "DELETE",
            path: format!("/job-templates/{over_long_template_id}"),
            body: None,
            member: "jobTemplateId",
            rejected: over_long_template_id.clone(),
            maximum: 64,
        },
    ];

    for row in rows {
        let emulator = Emulator::new();
        let reply = emulator.call(row.method, &row.path, row.body.as_ref()).await;
        assert_eq!(
            reply.status, 400,
            "case {:?}: expected status 400, got {} {:?}",
            row.case, reply.status, reply.body
        );
        let expected = envelope(&format!(
            "Value '{}' at '{}' failed to satisfy constraint: Member must have length less than \
             or equal to {}",
            row.rejected, row.member, row.maximum
        ));
        assert_eq!(
            reply.message(),
            expected,
            "case {:?}: expected message {expected:?}, got {:?}",
            row.case,
            reply.message()
        );
    }
}

/// A value outside a member's enumerated set, and whether the clause quotes it.
struct EnumRow {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    member: &'static str,
    rejected: &'static str,
    /// Whether the clause states the value that was rejected beside the advertised set.
    quotes_the_value: bool,
}

/// The rows about the enumerated class: one member name at TWO enumerated types, one type at
/// two member names, and a third type on a third plane.
fn enumerated_members() -> Vec<EnumRow> {
    vec![
        EnumRow {
            // `CommandExecutionStatus`: the status a listing of command executions filters on.
            case: "ListCommandExecutions with a status outside its set",
            method: "POST",
            path: "/command-executions".to_string(),
            body: Some(json!({ "namespace": "AWS-IoT", "status": "CANCELED" })),
            member: "status",
            rejected: "CANCELED",
            quotes_the_value: true,
        },
        EnumRow {
            // `JobStatus` in a query parameter: the same member name again, at a third type.
            case: "ListJobs with a status outside its set",
            method: "GET",
            path: "/jobs?status=CANCELED_BY_OPERATOR".to_string(),
            body: None,
            member: "status",
            rejected: "CANCELED_BY_OPERATOR",
            quotes_the_value: true,
        },
        EnumRow {
            // `CertificateStatus` at `newStatus`: one type, two member names.
            case: "UpdateCertificate with a new status outside its set",
            method: "PUT",
            path: format!(
                "/certificates/{}?newStatus=SUSPENDED",
                well_formed_certificate_id()
            ),
            body: None,
            member: "newStatus",
            rejected: "SUSPENDED",
            quotes_the_value: true,
        },
        EnumRow {
            // The ONE member at the ONE type stated with no value: the status a registration
            // of a certificate proposes.
            case: "RegisterCertificateWithoutCA with a status outside its set",
            method: "POST",
            path: "/certificate/register-no-ca".to_string(),
            body: Some(json!({
                "certificatePem": "-----BEGIN CERTIFICATE-----\nnot-a-certificate\n-----END CERTIFICATE-----",
                "status": "SUSPENDED",
            })),
            member: "status",
            rejected: "SUSPENDED",
            quotes_the_value: false,
        },
    ]
}

/// RULE: a value outside an enumerated set is stated BESIDE the set it had to be in, and the
/// one member at the one enumerated type this service advertises the set alone for is the
/// exception — so the decision is about the member AND the type it is bound to, not about the
/// member name.
#[tokio::test]
async fn an_enumerated_clause_quotes_the_rejected_value_except_at_the_one_advertised_set() {
    for row in enumerated_members() {
        let emulator = Emulator::new();
        let reply = emulator.call(row.method, &row.path, row.body.as_ref()).await;
        assert_eq!(
            reply.status, 400,
            "case {:?}: expected status 400, got {} {:?}",
            row.case, reply.status, reply.body
        );
        let stated = if row.quotes_the_value {
            format!("Value '{}' at", row.rejected)
        } else {
            "Value at".to_string()
        };
        // The SET the requirement advertises is the member's own type and is pinned by the
        // suites about that rendering; what this row is about is the value half ahead of it.
        let expected = envelope(&format!(
            "{stated} '{}' failed to satisfy constraint: Member must satisfy enum value set: [",
            row.member
        ));
        assert!(
            reply.message().starts_with(&expected),
            "case {:?}: expected a message starting {expected:?}, got {:?}",
            row.case,
            reply.message()
        );
        assert_eq!(
            reply
                .message()
                .contains(&format!("Value '{}'", row.rejected)),
            row.quotes_the_value,
            "case {:?}: expected the clause to quote the rejected value: {}, got {:?}",
            row.case,
            row.quotes_the_value,
            reply.message()
        );
    }
}

/// The command plane's own recorded sentence, end to end: the status a listing of command
/// executions filters on is quoted beside the whole set that type advertises.
#[tokio::test]
async fn the_command_execution_status_clause_states_the_value_and_the_whole_set() {
    let emulator = Emulator::new();
    let reply = emulator
        .call(
            "POST",
            "/command-executions",
            Some(&json!({ "namespace": "AWS-IoT", "status": "CANCELED" })),
        )
        .await;
    assert_eq!(
        reply.status, 400,
        "expected status 400, got {} {:?}",
        reply.status, reply.body
    );
    let expected = envelope(
        "Value 'CANCELED' at 'status' failed to satisfy constraint: Member must satisfy enum \
         value set: [SUCCEEDED, TIMED_OUT, IN_PROGRESS, CREATED, FAILED, REJECTED]",
    );
    assert_eq!(
        reply.message(),
        expected,
        "expected message {expected:?}, got {:?}",
        reply.message()
    );
}

/// RULE: the error SHAPE a constraint refusal names is the answering operation's own — the
/// classic surface's legacy bad-request shape, named qualified with this service's API doc
/// namespace, and the generic validation shape, named bare, for the operations that answer it.
#[tokio::test]
async fn the_error_shape_is_named_as_the_answering_operation_names_it() {
    let over_long_task_id = "m".repeat(129);
    let unexpressible_task_id = "mitigation.task.1";
    let over_long_name = "p".repeat(129);
    // The rows differ along the operation that answered, the constraint the member broke, the
    // binding the member travelled in and the shape that operation answers.
    let rows: Vec<(&str, &str, String, Option<Value>, &str)> = vec![
        (
            "the mitigation-action task read, on a task id past its bound",
            "GET",
            format!("/audit/mitigationactions/tasks/{over_long_task_id}"),
            None,
            VALIDATION_EXCEPTION,
        ),
        (
            "the mitigation-action task read, on a task id outside its expression",
            "GET",
            format!("/audit/mitigationactions/tasks/{unexpressible_task_id}"),
            None,
            VALIDATION_EXCEPTION,
        ),
        (
            "the mitigation-action task cancellation, on a task id past its bound",
            "PUT",
            format!("/audit/mitigationactions/tasks/{over_long_task_id}/cancel"),
            None,
            QUALIFIED_INVALID_REQUEST,
        ),
        (
            "the audit task read, on a task id past its bound",
            "GET",
            format!("/audit/tasks/{over_long_task_id}"),
            None,
            QUALIFIED_INVALID_REQUEST,
        ),
        (
            "a certificate provider created under a name past its bound",
            "POST",
            format!("/certificate-providers/{over_long_name}"),
            Some(json!({
                "lambdaFunctionArn": "arn:aws:lambda:ap-south-1:000000000000:function:cpp",
                "accountDefaultForOperations": ["CreateCertificateFromCsr"],
            })),
            QUALIFIED_INVALID_REQUEST,
        ),
    ];

    for (case, method, path, body, named) in rows {
        let emulator = Emulator::new();
        let reply = emulator.call(method, &path, body.as_ref()).await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected status 400, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_type.as_deref(),
            Some(named),
            "case {case:?}: expected x-amzn-errortype {named:?}, got {:?}",
            reply.error_type
        );
        assert!(
            reply.message().starts_with("1 validation error detected: "),
            "case {case:?}: expected the refusal to carry its message, got {:?}",
            reply.body
        );
    }
}

/// The other side of every rule above: an input each constraint ADMITS draws no constraint
/// clause at all, whatever the operation then answers about the resource it names.
#[tokio::test]
async fn an_admitted_input_draws_no_constraint_clause() {
    let rows: Vec<(&str, &str, String, Option<Value>)> = vec![
        (
            "a provider name ON its maximum",
            "GET",
            format!("/certificate-providers/{}", "p".repeat(128)),
            None,
        ),
        (
            "a reject reason ON its maximum",
            "PATCH",
            format!(
                "/reject-certificate-transfer/{}",
                well_formed_certificate_id()
            ),
            Some(json!({ "rejectReason": "r".repeat(128) })),
        ),
        (
            "a command execution status the set advertises",
            "POST",
            "/command-executions".to_string(),
            Some(json!({ "namespace": "AWS-IoT", "status": "SUCCEEDED" })),
        ),
        (
            "a mitigation-action task id its expression admits",
            "GET",
            "/audit/mitigationactions/tasks/mitigation-task-1".to_string(),
            None,
        ),
    ];

    for (case, method, path, body) in rows {
        let emulator = Emulator::new();
        let reply = emulator.call(method, &path, body.as_ref()).await;
        assert!(
            !reply.message().contains(" validation error"),
            "case {case:?}: expected no constraint clause, got {} {:?}",
            reply.status,
            reply.body
        );
    }
}
