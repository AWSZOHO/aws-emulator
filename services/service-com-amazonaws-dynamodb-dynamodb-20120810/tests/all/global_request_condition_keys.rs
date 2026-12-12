// SPDX-License-Identifier: CC0-1.0

//! The GLOBAL condition keys a direct signed call carries about its own CONNECTION, on this
//! service's authorization gate.
//!
//! RULE: a request that reaches this emulator over SigV4 is a call the calling principal made
//! DIRECTLY, and its request context carries the three global keys that describe that call —
//! "`aws:SourceIp` — the requester's IP address", "`aws:SecureTransport` — whether the
//! request was sent using SSL" and "`aws:ViaAWSService` — whether an AWS service makes a
//! request to another service on your behalf" — while carrying NO value for
//! "`aws:CalledVia`", which "is not present when the principal makes the request directly"
//! (AWS General Reference, *Global condition context keys*). This gate therefore ANSWERS all
//! four: a clause over one of the first three is decided against the request's own value, a
//! clause asking whether one of them is PRESENT never holds, and the same clause over
//! `aws:CalledVia` holds, because this gate knows a direct call carries none. A key the gate
//! does not model is a different thing: the statement that names one stays undecided, and the
//! shared evaluator's fail-closed reading of an undecided `Deny` still refuses.
//!
//! The keys are published whether or not the request carries a value for each, so the rule is
//! about what the GATE answers rather than about any one operation: the rows are driven
//! through a SESSION POLICY, the document that can only take permissions away, so a row's
//! `Deny` is the only thing that can refuse a call the role's own policy allows — which is
//! what makes the decision about the clause and nothing else.
//!
//! The rows span what the rule generalises over: which key the clause names (each of the four
//! above, and one this gate does not model), the operator family (`Null`, the address
//! operators and their negations, `Bool`, a string comparison), whether the clause is
//! negated, and the value compared against (the one the request really carries, and another);
//! and each row is decided for a call that addresses ONE TABLE and for one that addresses the
//! account's table namespace, the two halves of this gate. The address the keys are filled
//! from is the CONNECTION's: the second test states a forwarded hop and the same clauses
//! decide against the address it states.
//!
//! Driven over the wire through one `MultiServiceRouter` serving DynamoDB beside IAM and STS
//! on ONE shared engine — the role lives in IAM's store and its scoped session credential is
//! minted by STS, exactly as `core/router` assembles the three.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dynamodb_dynamodb_20120810::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The account every generated emulator presents.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The long-term key every emulator publishes, which is the account's own credential.
const AMBIENT_KEY: &str = "AKIAIOSFODNN7EXAMPLE";

/// The session name every `AssumeRole` here asks for.
const SESSION: &str = "probe";

/// The policy-language version every document here states.
const POLICY_VERSION: &str = "2012-10-17";

/// The table every row reads.
const TABLE: &str = "ConditionKeys";

/// The address a request carries when nothing forwarded it: the loopback host every
/// connection to this emulator is made from, which is what `aws:SourceIp` then answers.
const LOOPBACK: &str = "127.0.0.1";

/// The header a proxy states the address it forwarded a request for in.
const FORWARDED_FOR: &str = "x-forwarded-for";

/// The address the forwarded-hop test states, and the network it sits in.
const FORWARDED_ADDRESS: &str = "198.51.100.7";
const FORWARDED_NETWORK: &str = "198.51.100.0/24";

/// The emulator the rows drive: DynamoDB, IAM and STS over ONE engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Unsigned requests: the `Authorization` header below still names the Region and the
    // access key id, which is what the service reads the caller's identity from.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name` and whose
/// credential is `access_key_id`.
fn authorization(access_key_id: &str, signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
    )
}

/// Send one DynamoDB operation as `access_key_id`, stating `forwarded` as the hop a proxy
/// forwarded the request for when one is given.
async fn ddb(
    router: &MultiServiceRouter,
    access_key_id: &str,
    operation: &str,
    body: Value,
    forwarded: Option<&str>,
) -> (u16, Value) {
    let mut request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("DynamoDB_20120810.{operation}"))
        .header("authorization", authorization(access_key_id, "dynamodb"));
    if let Some(forwarded) = forwarded {
        request = request.header(FORWARDED_FOR, forwarded);
    }
    let request = request
        .body(Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// Post one awsQuery form body to `signing_name` as the account's own credential.
async fn query(router: &MultiServiceRouter, signing_name: &str, body: String) -> (u16, String) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(AMBIENT_KEY, signing_name))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Percent-encode one `application/x-www-form-urlencoded` component through the maintained
/// encoder rather than by hand.
fn form_encode(value: &str) -> String {
    percent_encoding::utf8_percent_encode(value, percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// The text of the first `<name>…</name>` element of an XML body.
fn element(case: &str, body: &str, name: &str) -> String {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let (_, rest) = body
        .split_once(&open)
        .unwrap_or_else(|| panic!("case {case:?}: the answer must carry <{name}>, got {body}"));
    let (text, _) = rest
        .split_once(&close)
        .unwrap_or_else(|| panic!("case {case:?}: <{name}> must be closed, got {body}"));
    text.to_string()
}

/// A trust policy letting the account assume the role.
fn trust_policy() -> String {
    json!({
        "Version": POLICY_VERSION,
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{ACCOUNT}:root")},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// Create one role allowed every action of this service, and answer its ARN.
async fn create_role(router: &MultiServiceRouter, case: &str, role: &str) -> String {
    let (status, body) = query(
        router,
        "iam",
        format!(
            "Action=CreateRole&Version=2010-05-08&RoleName={}&AssumeRolePolicyDocument={}",
            form_encode(role),
            form_encode(&trust_policy())
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole({role}) must answer 200, got {status} with {body}"
    );
    let arn = element(case, &body, "Arn");
    let granted = json!({
        "Version": POLICY_VERSION,
        "Statement": [{"Effect": "Allow", "Action": "dynamodb:*", "Resource": "*"}],
    })
    .to_string();
    let (status, body) = query(
        router,
        "iam",
        format!(
            "Action=PutRolePolicy&Version=2010-05-08&RoleName={}&PolicyName=granted&PolicyDocument={}",
            form_encode(role),
            form_encode(&granted)
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRolePolicy({role}) must answer 200, got {status} with {body}"
    );
    arn
}

/// Assume `role_arn` with `session_policy` as the scope the credential is minted with, and
/// answer the access key id of the session STS minted.
async fn assume_role(
    router: &MultiServiceRouter,
    case: &str,
    role_arn: &str,
    session_policy: &str,
) -> String {
    let (status, body) = query(
        router,
        "sts",
        format!(
            "Action=AssumeRole&Version=2011-06-15&RoleArn={}&RoleSessionName={SESSION}&Policy={}",
            form_encode(role_arn),
            form_encode(session_policy)
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: AssumeRole({role_arn}) must answer 200, got {status} with {body}"
    );
    element(case, &body, "AccessKeyId")
}

/// The session policy every row is minted with: an `Allow` of everything, so only the row's
/// own conditioned `Deny` can refuse the call, and that `Deny` over `condition`.
fn session_policy(condition: &Value) -> String {
    json!({
        "Version": POLICY_VERSION,
        "Statement": [
            {"Effect": "Allow", "Action": "*", "Resource": "*"},
            {
                "Effect": "Deny",
                "Action": "*",
                "Resource": "*",
                "Condition": condition,
            },
        ],
    })
    .to_string()
}

/// Create the table every row reads, with the account's own credential.
async fn create_table(router: &MultiServiceRouter) {
    let (status, body) = ddb(
        router,
        AMBIENT_KEY,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "the table every row reads must be created, got {status} with {body}"
    );
}

/// The wire error code of a refusal: the shape name its `__type` carries.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit(['#', '/'])
        .next()
        .unwrap_or("<no __type>")
        .to_string()
}

/// One row: the `Condition` the session policy's `Deny` carries, and whether the call it
/// decides is refused by it.
struct Row {
    case: &'static str,
    condition: Value,
    denied: bool,
}

/// The two halves of this gate, as one row drives both: an operation that addresses ONE
/// TABLE, and one that addresses the account's table namespace.
const OPERATIONS: [(&str, &str); 2] = [("DescribeTable", "dynamodb:DescribeTable"), ("ListTables", "dynamodb:ListTables")];

/// The request body each of those operations takes.
fn operation_body(operation: &str) -> Value {
    match operation {
        "DescribeTable" => json!({"TableName": TABLE}),
        _ => json!({}),
    }
}

/// RULE: the gate answers the three connection keys with the request's own values and
/// answers `aws:CalledVia` with none, so a clause over any of them is DECIDED; a clause over
/// a key the gate does not model leaves its `Deny` undecided, which still refuses.
#[tokio::test]
async fn the_gate_answers_the_global_keys_a_direct_call_carries() {
    let rows = [
        Row {
            case: "Null over the address key, asking whether the request carries one",
            condition: json!({"Null": {"aws:SourceIp": "true"}}),
            denied: false,
        },
        Row {
            case: "Null over the transport key",
            condition: json!({"Null": {"aws:SecureTransport": "true"}}),
            denied: false,
        },
        Row {
            case: "Null over the via-service key",
            condition: json!({"Null": {"aws:ViaAWSService": "true"}}),
            denied: false,
        },
        Row {
            case: "Null asking whether the request carries one of those keys, negated",
            condition: json!({"Null": {"aws:SourceIp": "false"}}),
            denied: true,
        },
        Row {
            case: "Null over the called-via key, which a direct call carries none of",
            condition: json!({"Null": {"aws:CalledVia": "true"}}),
            denied: true,
        },
        Row {
            case: "a plain comparison over the called-via key matches nothing",
            condition: json!({"ForAnyValue:StringEquals": {"aws:CalledVia": "dynamodb.amazonaws.com"}}),
            denied: false,
        },
        Row {
            case: "the address the connection was made from",
            condition: json!({"IpAddress": {"aws:SourceIp": format!("{LOOPBACK}/32")}}),
            denied: true,
        },
        Row {
            case: "another network than the one the connection was made from",
            condition: json!({"IpAddress": {"aws:SourceIp": FORWARDED_NETWORK}}),
            denied: false,
        },
        Row {
            case: "the address the connection was made from, negated",
            condition: json!({"NotIpAddress": {"aws:SourceIp": format!("{LOOPBACK}/32")}}),
            denied: false,
        },
        Row {
            case: "the transport the request really arrived over",
            condition: json!({"Bool": {"aws:SecureTransport": "true"}}),
            denied: true,
        },
        Row {
            case: "the transport it did not arrive over",
            condition: json!({"Bool": {"aws:SecureTransport": "false"}}),
            denied: false,
        },
        Row {
            case: "no service made the call on the principal's behalf",
            condition: json!({"Bool": {"aws:ViaAWSService": "false"}}),
            denied: true,
        },
        Row {
            case: "a service did make it, which is not what this request is",
            condition: json!({"Bool": {"aws:ViaAWSService": "true"}}),
            denied: false,
        },
        Row {
            case: "a key this gate does not model leaves the deny undecided, which refuses",
            condition: json!({"Bool": {"aws:MultiFactorAuthPresent": "true"}}),
            denied: true,
        },
    ];
    let router = emulator();
    create_table(&router).await;
    for (index, row) in rows.iter().enumerate() {
        let role = format!("ddb-condition-key-{index}");
        let role_arn = create_role(&router, row.case, &role).await;
        let key = assume_role(
            &router,
            row.case,
            &role_arn,
            &session_policy(&row.condition),
        )
        .await;
        for (operation, _action) in OPERATIONS {
            let (status, body) = ddb(
                &router,
                &key,
                operation,
                operation_body(operation),
                None,
            )
            .await;
            let refused = status != 200;
            assert_eq!(
                refused, row.denied,
                "case {:?} ({operation}): expected denied={}, got {status} with {body}",
                row.case, row.denied
            );
            if row.denied {
                let code = error_code(&body);
                assert_eq!(
                    code, "AccessDeniedException",
                    "case {:?} ({operation}): expected the authorization refusal, got {code:?} \
                     with {body}",
                    row.case
                );
            }
        }
    }
}

/// RULE: the address the keys are filled from is the CONNECTION's — the hop a proxy states it
/// forwarded the request for — and not anything the request's own parameters say.
#[tokio::test]
async fn the_address_key_carries_the_hop_the_request_was_forwarded_for() {
    // The rows differ along what the rule generalises over: the network the clause names (the
    // forwarded one and the loopback one the request did NOT come from), and whether the
    // clause is negated.
    let rows = [
        Row {
            case: "the forwarded hop's own network",
            condition: json!({"IpAddress": {"aws:SourceIp": FORWARDED_NETWORK}}),
            denied: true,
        },
        Row {
            case: "the loopback address the forwarded request did not come from",
            condition: json!({"IpAddress": {"aws:SourceIp": format!("{LOOPBACK}/32")}}),
            denied: false,
        },
        Row {
            case: "the forwarded hop's network, negated",
            condition: json!({"NotIpAddress": {"aws:SourceIp": FORWARDED_NETWORK}}),
            denied: false,
        },
    ];

    let router = emulator();
    create_table(&router).await;
    for (index, row) in rows.iter().enumerate() {
        let role = format!("ddb-forwarded-{index}");
        let role_arn = create_role(&router, row.case, &role).await;
        let key = assume_role(
            &router,
            row.case,
            &role_arn,
            &session_policy(&row.condition),
        )
        .await;
        let (status, body) = ddb(
            &router,
            &key,
            "DescribeTable",
            json!({"TableName": TABLE}),
            Some(FORWARDED_ADDRESS),
        )
        .await;
        let refused = status != 200;
        assert_eq!(
            refused, row.denied,
            "case {:?}: expected denied={}, got {status} with {body}",
            row.case, row.denied
        );
    }
}
