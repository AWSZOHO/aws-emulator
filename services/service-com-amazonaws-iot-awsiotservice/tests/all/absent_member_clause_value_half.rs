// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of the VALUE half a constraint clause of this service states for a
//! member the request did not carry at all.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `iot` signing name — so what is asserted is what an AWS SDK client
//! would see, not an internal function's return value.
//!
//! The rule under test: a clause about a member the request did not carry states the member
//! path and the requirement inside AWS's counted envelope, with the `null` the validating walk
//! read for that member — `Value null at '<member path>' failed to satisfy constraint: Member
//! must not be null` — wherever the walk looked for it: inside a structure or a collection
//! element the request carried, where the absent member is a null OF the value it submitted,
//! and at the top level of the body, as a URI label or as a query parameter alike. The few
//! members whose own recorded refusals state NO value at all are the exception, held as
//! reference data about the member. Nothing about it is keyed to an operation.
//!
//! The table spans what the rule generalises over rather than one request: eight planes of
//! this service (policies, role aliases, custom authorizers, policy attachment, streams, bulk
//! thing registration, the logging configuration and topic rules), the HTTP methods they are
//! reached by, a member whose
//! own type is a string, one whose type is a list, one whose type is an enum, a request body
//! that is EMPTY and one that carries every other member the operation needs, and both sides of
//! the split: members at the level the request binds — four stating the walk's null and the one
//! member whose recordings state none — one nested in a structure the body
//! carries, one nested in the structure a payload member carries and one reached through a LIST
//! ELEMENT of that payload, two steps below it. The admitted side is asserted beside them: the
//! two creates whose only requirement is the absent member are served once it is carried, so a
//! refusal above is about that member and not about the operation.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request in this suite is signed for. No refusal here is regional, so no
/// assertion depends on it.
const REGION: &str = "eu-west-1";

/// `InvalidRequestException` as AWS IoT names it in `x-amzn-errortype`: the shape name, a `:`,
/// and the service's API doc namespace.
const QUALIFIED_INVALID_REQUEST: &str =
    "InvalidRequestException:http://iot.amazonaws.com/doc/2015-10-02/";

/// The requirement half of the clause a member the request did not carry earns. Written out
/// here, independently of the code that builds the message.
const MUST_NOT_BE_NULL: &str = "failed to satisfy constraint: Member must not be null";

/// A role ARN of more than the modelled minimum length (`RoleArn`, len 20..2048), for the rows
/// that carry one.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/iot-absent-member-probe";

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

    async fn call(&self, method: &str, path: &str, body: &Value) -> Reply {
        let payload = Bytes::from(serde_json::to_vec(body).expect("a request body serializes"));
        let host = format!("iot.{REGION}.amazonaws.com");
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

/// One request that leaves a required member out, and the member path the clause has to name.
struct AbsentMember {
    case: &'static str,
    method: &'static str,
    path: &'static str,
    /// The body that leaves the member out — every OTHER member the operation needs is there,
    /// so the request earns exactly one clause.
    refused_body: Value,
    /// The member path AWS's clause names, as the wire spells it.
    member: &'static str,
    /// What the clause states between `Value` and `at`, written out per row rather than
    /// derived: `""` for a member the request binds itself, `"null "` for one reached inside a
    /// shape the request carried.
    value_half: &'static str,
    /// The same body with the member carried, for the rows whose operation needs nothing else
    /// to serve the request; `None` where serving it would need another resource to exist,
    /// which is a different rule's question.
    served_body: Option<Value>,
}

/// An IoT policy document: the smallest one this service admits.
fn policy_document() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": ["iot:Connect"],
            "Resource": ["*"],
        }],
    })
    .to_string()
}

/// The rows: one per plane, spanning the member types and bindings the rule covers.
fn rows() -> Vec<AbsentMember> {
    vec![
        AbsentMember {
            // The one member of this service whose recorded refusal states NO value: a string
            // member of an EMPTY body, on the policy plane.
            case: "CreatePolicy without its policy document",
            method: "POST",
            path: "/policies/absent-member-probe",
            refused_body: json!({}),
            member: "policyDocument",
            value_half: "",
            served_body: Some(json!({ "policyDocument": policy_document() })),
        },
        AbsentMember {
            // A string member whose own type is `@length`-bound, on the role-alias plane.
            case: "CreateRoleAlias without its role ARN",
            method: "POST",
            path: "/role-aliases/absent-member-probe",
            refused_body: json!({}),
            member: "roleArn",
            value_half: "null ",
            served_body: Some(json!({ "roleArn": ROLE_ARN })),
        },
        AbsentMember {
            // A bulk thing registration started without the template body it provisions from.
            case: "StartThingRegistrationTask without its template body",
            method: "POST",
            path: "/thing-registration-tasks",
            refused_body: json!({
                "inputFileBucket": "iot-absent-member-probe",
                "inputFileKey": "things/registration.json",
                "roleArn": ROLE_ARN,
            }),
            member: "templateBody",
            value_half: "null ",
            served_body: None,
        },
        AbsentMember {
            // A member of the custom-authorizer plane, with another member of the body carried
            // beside the absent one.
            case: "CreateAuthorizer without its function ARN",
            method: "POST",
            path: "/authorizer/absent-member-probe",
            refused_body: json!({ "status": "ACTIVE" }),
            member: "authorizerFunctionArn",
            value_half: "null ",
            served_body: None,
        },
        AbsentMember {
            // A PUT rather than a POST, on the attachment plane.
            case: "AttachPolicy without its target",
            method: "PUT",
            path: "/target-policies/absent-member-probe",
            refused_body: json!({}),
            member: "target",
            value_half: "null ",
            served_body: None,
        },
        AbsentMember {
            // A body that carries the operation's LIST member and leaves the string one out.
            case: "CreateStream without its role ARN",
            method: "POST",
            path: "/streams/absent-member-probe",
            refused_body: json!({ "files": [{ "fileId": 0 }] }),
            member: "roleArn",
            value_half: "null ",
            served_body: None,
        },
        AbsentMember {
            // A member NESTED in a structure the body carries: the path the clause names is
            // the one the request built, the member's own type is an enum, and the clause
            // states the null the walk read inside that structure.
            case: "SetV2LoggingLevel without the target type of its log target",
            method: "POST",
            path: "/v2LoggingLevel",
            refused_body: json!({ "logLevel": "INFO", "logTarget": { "targetName": "probe" } }),
            member: "logTarget.targetType",
            value_half: "null ",
            served_body: None,
        },
        AbsentMember {
            // A member of the STRUCTURE a payload member carries: the body IS
            // `topicRulePayload` (`@httpPayload`), so the path opens with that member's name.
            case: "CreateTopicRule without the payload's SQL statement",
            method: "POST",
            path: "/rules/absent_member_probe",
            refused_body: json!({ "actions": [] }),
            member: "topicRulePayload.sql",
            value_half: "null ",
            served_body: None,
        },
        AbsentMember {
            // The deepest row: a member of a structure reached through a LIST ELEMENT of the
            // payload, whose path carries the element's 1-based position and the `member`
            // step the walk writes for a collection.
            case: "CreateTopicRule with a DynamoDB action that omits its role",
            method: "POST",
            path: "/rules/absent_member_action_probe",
            refused_body: json!({
                "sql": "SELECT * FROM 'absent/member'",
                "actions": [{ "dynamoDBv2": { "putItem": { "tableName": "AbsentMemberTable" } } }],
            }),
            member: "topicRulePayload.actions.1.member.dynamoDBv2.roleArn",
            value_half: "null ",
            served_body: None,
        },
    ]
}

/// RULE: a clause about a member the request did not carry names the member path and the
/// requirement inside AWS's counted envelope, stating the `null` the walk read for it wherever
/// the walk looked — inside a shape the request carried and at the level the request binds
/// itself alike — and no value at all at the members whose own recorded refusals state none,
/// whichever operation, method, member type or binding the absent member belongs to.
#[tokio::test]
async fn an_absent_required_member_states_a_value_half_read_off_its_path() {
    for row in rows() {
        // A fresh emulator per row: a validation refusal is decided by the REQUEST, so it must
        // not depend on what another row left behind.
        let emulator = Emulator::new();
        let reply = emulator.call(row.method, row.path, &row.refused_body).await;
        let expected = format!(
            "1 validation error detected: Value {}at '{}' {MUST_NOT_BE_NULL}",
            row.value_half, row.member
        );
        assert_eq!(
            (reply.status, reply.message()),
            (400, expected.clone()),
            "case {:?}: expected 400 {expected:?}, got {} {:?}",
            row.case,
            reply.status,
            reply.body
        );
        assert_eq!(
            reply.error_type.as_deref(),
            Some(QUALIFIED_INVALID_REQUEST),
            "case {:?}: expected x-amzn-errortype {QUALIFIED_INVALID_REQUEST:?}, got {:?}",
            row.case,
            reply.error_type
        );
        // Neither side of the split quotes a value of the caller's: a member nothing was
        // carried for is never reported with one.
        let message = reply.message();
        assert!(
            !message.contains("Value '"),
            "case {:?}: expected the clause to quote no value, got {message:?}",
            row.case
        );
    }
}

/// The other side of the same rule: a request WITH the absent member carried is served, so the
/// clause above is about the member the request left out and not about the operation.
#[tokio::test]
async fn the_same_request_carrying_the_member_is_served() {
    for row in rows() {
        let Some(served_body) = row.served_body else {
            continue;
        };
        let emulator = Emulator::new();
        let reply = emulator.call(row.method, row.path, &served_body).await;
        assert_eq!(
            reply.status, 200,
            "case {:?}: expected the request carrying {:?} to be served, got {} {:?}",
            row.case, row.member, reply.status, reply.body
        );
    }
}
