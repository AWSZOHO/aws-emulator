// SPDX-License-Identifier: CC0-1.0

//! The TAG condition keys and the capacity-report key this service's authorization gate
//! answers for, and what a statement conditioned on one of them decides.
//!
//! RULE: every request this gate decides publishes the condition keys its own PARAMETERS and
//! the resource it ADDRESSES answer for, carrying the values the request really has and NO
//! value where it has none — the tags the call passes as `aws:RequestTag/<key>` and
//! `aws:TagKeys`, the tags the addressed table holds as `aws:ResourceTag/<key>`, and the
//! capacity report a call asked for as `dynamodb:ReturnConsumedCapacity`. A clause over such
//! a key is therefore decided on the request: a conditioned `Allow` admits exactly the calls
//! whose values satisfy it, and a conditioned `Deny` refuses exactly those and nothing else —
//! a request carrying no value for the key the clause names satisfies no comparison over it,
//! so such a `Deny` refuses it not at all, while a `Null` clause asking whether the key is
//! present is decided from that same absence.
//!
//! The rows span what the rule generalises over: which key the clause names (each of the
//! four), the effect the conditioned statement states (`Allow`, `Deny`), the operator family
//! (equality, its set-qualified spelling, existence), the value compared against (the one the
//! request carries, another, and none), how many values the request carries for the key (none,
//! one, several), and the operation the clause decides (`CreateTable`, `TagResource`,
//! `PutItem`, `GetItem`, `DescribeTable`), which covers the gate's identity-only, control-plane
//! and data-plane halves.
//!
//! Driven over the wire through one `MultiServiceRouter` serving DynamoDB beside IAM and STS
//! on ONE shared engine — the role lives in IAM's store and its session credential is minted
//! by STS, exactly as `core/router` assembles the three.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dynamodb_dynamodb_20120810::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The account every generated emulator presents.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The long-term key every emulator publishes, which is the account's own credential: it owns
/// the account's tables, so the setup calls below are served whatever the roles allow.
const AMBIENT_KEY: &str = "AKIAIOSFODNN7EXAMPLE";

/// The session name every `AssumeRole` here asks for.
const SESSION: &str = "probe";

/// The policy-language version every document here states.
const POLICY_VERSION: &str = "2012-10-17";

/// The wire code every refusal of this gate carries.
const ACCESS_DENIED: &str = "AccessDeniedException";

/// How long the polls below keep looking for the state the clock owes: generous, because what
/// is asserted is that the state ARRIVES and not how fast the host runs.
const READY_DEADLINE: Duration = Duration::from_secs(60);

/// How long one poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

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

/// Send one DynamoDB operation as `access_key_id`.
async fn ddb(
    router: &MultiServiceRouter,
    access_key_id: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("DynamoDB_20120810.{operation}"))
        .header("authorization", authorization(access_key_id, "dynamodb"))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// Send one DynamoDB operation as the account's own credential, which must be served.
async fn served(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, parsed) = ddb(router, AMBIENT_KEY, operation, body).await;
    assert_eq!(
        status, 200,
        "setup {operation} {body}: expected HTTP 200, got {status} with {parsed}"
    );
    parsed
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

/// Create one role whose identity policy is `statements`, assume it, and answer the access key
/// id of the session STS minted — the credential the row's probes are signed with.
async fn role_session(
    router: &MultiServiceRouter,
    case: &str,
    role: &str,
    statements: &Value,
) -> String {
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
    let role_arn = element(case, &body, "Arn");
    let document = json!({"Version": POLICY_VERSION, "Statement": statements}).to_string();
    let (status, body) = query(
        router,
        "iam",
        format!(
            "Action=PutRolePolicy&Version=2010-05-08&RoleName={}&PolicyName=granted&PolicyDocument={}",
            form_encode(role),
            form_encode(&document)
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRolePolicy({role}) must answer 200, got {status} with {body}"
    );
    let (status, body) = query(
        router,
        "sts",
        format!("Action=AssumeRole&Version=2011-06-15&RoleArn={}&RoleSessionName={SESSION}",
            form_encode(&role_arn)),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: AssumeRole({role_arn}) must answer 200, got {status} with {body}"
    );
    element(case, &body, "AccessKeyId")
}

/// The ARN this service mints for one of the account's tables in the Region above.
fn table_arn(name: &str) -> String {
    format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/{name}")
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

/// The `Tags` list a request carries for `tags`.
fn tag_list(tags: &[(&str, &str)]) -> Value {
    Value::Array(
        tags.iter()
            .map(|(key, value)| json!({"Key": key, "Value": value}))
            .collect(),
    )
}

/// Create a table carrying `tags` and WAIT for what the clock owes it: the `CREATING` ->
/// `ACTIVE` transition, and the propagation that makes its tags readable.
///
/// Both are polled for rather than slept out, so the test waits for the state and not for a
/// span of the host's clock.
async fn tagged_active_table(router: &MultiServiceRouter, name: &str, tags: &[(&str, &str)]) {
    served(
        router,
        "CreateTable",
        &json!({
            "TableName": name,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
            "Tags": tag_list(tags),
        }),
    )
    .await;
    let deadline = Instant::now() + READY_DEADLINE;
    loop {
        let described = served(router, "DescribeTable", &json!({"TableName": name})).await;
        let active = described["Table"]["TableStatus"] == json!("ACTIVE");
        let reported = served(
            router,
            "ListTagsOfResource",
            &json!({"ResourceArn": table_arn(name)}),
        )
        .await;
        let held: Vec<(String, String)> = reported["Tags"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|tag| {
                (
                    tag["Key"].as_str().unwrap_or_default().to_string(),
                    tag["Value"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        let tagged = tags.iter().all(|(key, value)| {
            held.iter()
                .any(|(held_key, held_value)| held_key == key && held_value == value)
        });
        if active && tagged {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {name:?}: the table must become ACTIVE carrying {tags:?}, last seen \
             {described} with {reported}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One probe against the policy in force: the call, and whether the conditioned statement
/// refuses it.
struct Probe {
    case: &'static str,
    operation: &'static str,
    body: Value,
    denied: bool,
}

/// One policy row: the statements the role's identity policy holds, and the probes taken
/// against them.
struct PolicyCase {
    case: &'static str,
    statements: Value,
    probes: Vec<Probe>,
}

/// Take every probe of `cases`, each under a role of its own carrying that row's statements.
async fn drive(router: &MultiServiceRouter, prefix: &str, cases: Vec<PolicyCase>) {
    for (index, case) in cases.into_iter().enumerate() {
        let key = role_session(
            router,
            case.case,
            &format!("{prefix}-{index}"),
            &case.statements,
        )
        .await;
        for probe in case.probes {
            let (status, body) = ddb(router, &key, probe.operation, &probe.body).await;
            if probe.denied {
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (400, ACCESS_DENIED),
                    "case {} / {}: expected the clause to refuse {}, got {status} with {body}",
                    case.case,
                    probe.case,
                    probe.operation
                );
            } else {
                assert_eq!(
                    status, 200,
                    "case {} / {}: expected the clause to admit {}, got {status} with {body}",
                    case.case, probe.case, probe.operation
                );
            }
        }
    }
}

/// The body a `CreateTable` of `name` carrying `tags` sends. A create that passes no tag
/// carries no `Tags` member at all, which is the request this rule's absence half is about.
fn create_body(name: &str, tags: &[(&str, &str)]) -> Value {
    let mut body = json!({
        "TableName": name,
        "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
        "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
        "BillingMode": "PAY_PER_REQUEST",
    });
    if !tags.is_empty() {
        body["Tags"] = tag_list(tags);
    }
    body
}

/// RULE: a create publishes the tags it passes as `aws:RequestTag/<key>` and `aws:TagKeys`, so
/// a statement conditioned on them is decided on the request — tag-on-create governance admits
/// exactly the creates carrying the required tag, and a `Deny` scoped to one tag VALUE refuses
/// only the creates carrying that value.
#[tokio::test]
async fn a_create_is_decided_on_the_tags_it_passes() {
    let allow_tagged = json!([{
        "Effect": "Allow",
        "Action": "dynamodb:CreateTable",
        "Resource": "*",
        "Condition": {"StringEquals": {"aws:RequestTag/stage": "open"}},
    }]);
    let deny_value = json!([
        {"Effect": "Allow", "Action": "dynamodb:*", "Resource": "*"},
        {
            "Effect": "Deny",
            "Action": "dynamodb:CreateTable",
            "Resource": "*",
            "Condition": {"StringEquals": {"aws:RequestTag/stage": "closed"}},
        },
    ]);
    let deny_untagged = json!([
        {"Effect": "Allow", "Action": "dynamodb:*", "Resource": "*"},
        {
            "Effect": "Deny",
            "Action": "dynamodb:CreateTable",
            "Resource": "*",
            "Condition": {"Null": {"aws:RequestTag/stage": "true"}},
        },
    ]);
    let allow_tag_key_set = json!([{
        "Effect": "Allow",
        "Action": "dynamodb:CreateTable",
        "Resource": "*",
        "Condition": {"ForAllValues:StringEquals": {"aws:TagKeys": ["stage", "owner"]}},
    }]);
    let cases = vec![
        PolicyCase {
            case: "an Allow conditioned on one request tag",
            statements: allow_tagged,
            probes: vec![
                Probe {
                    case: "the create carrying that tag",
                    operation: "CreateTable",
                    body: create_body("allow-carrying", &[("stage", "open")]),
                    denied: false,
                },
                Probe {
                    case: "the create carrying that tag beside another",
                    operation: "CreateTable",
                    body: create_body(
                        "allow-carrying-two",
                        &[("stage", "open"), ("owner", "search")],
                    ),
                    denied: false,
                },
                Probe {
                    case: "the create carrying another value for it",
                    operation: "CreateTable",
                    body: create_body("allow-other-value", &[("stage", "closed")]),
                    denied: true,
                },
                Probe {
                    case: "the create carrying no tag at all",
                    operation: "CreateTable",
                    body: create_body("allow-untagged", &[]),
                    denied: true,
                },
            ],
        },
        PolicyCase {
            case: "a Deny scoped to one request-tag value",
            statements: deny_value,
            probes: vec![
                Probe {
                    case: "the create carrying the denied value",
                    operation: "CreateTable",
                    body: create_body("deny-value-hit", &[("stage", "closed")]),
                    denied: true,
                },
                Probe {
                    case: "the create carrying another value",
                    operation: "CreateTable",
                    body: create_body("deny-value-miss", &[("stage", "open")]),
                    denied: false,
                },
                Probe {
                    case: "the create carrying no value for the key the clause names",
                    operation: "CreateTable",
                    body: create_body("deny-value-absent", &[]),
                    denied: false,
                },
            ],
        },
        PolicyCase {
            case: "a Deny of the creates that pass the key no value at all",
            statements: deny_untagged,
            probes: vec![
                Probe {
                    case: "the untagged create",
                    operation: "CreateTable",
                    body: create_body("deny-null-untagged", &[]),
                    denied: true,
                },
                Probe {
                    case: "the create carrying the tag",
                    operation: "CreateTable",
                    body: create_body("deny-null-tagged", &[("stage", "open")]),
                    denied: false,
                },
            ],
        },
        PolicyCase {
            case: "an Allow bounding WHICH tag keys a create may pass",
            statements: allow_tag_key_set,
            probes: vec![
                Probe {
                    case: "a create passing keys of the admitted set",
                    operation: "CreateTable",
                    body: create_body(
                        "allow-keys-inside",
                        &[("stage", "open"), ("owner", "search")],
                    ),
                    denied: false,
                },
                Probe {
                    case: "a create passing a key outside it",
                    operation: "CreateTable",
                    body: create_body("allow-keys-outside", &[("stage", "open"), ("team", "ops")]),
                    denied: true,
                },
            ],
        },
    ];
    let router = emulator();
    drive(&router, "ddb-request-tag", cases).await;
}

/// RULE: a call on a table publishes the tags that table HOLDS as `aws:ResourceTag/<key>`, so a
/// statement conditioned on them admits the calls on the tables carrying the named value and
/// refuses the calls on every other table — on the data plane and on the control plane alike.
#[tokio::test]
async fn a_call_is_decided_on_the_tags_the_addressed_table_holds() {
    let router = emulator();
    // Two tables tagged differently, so one clause decides a call on each: the first also
    // carries a second tag, which is what lets a clause over a key only IT holds be decided.
    tagged_active_table(&router, "gold", &[("tier", "gold"), ("team", "search")]).await;
    tagged_active_table(&router, "silver", &[("tier", "silver")]).await;
    let item = |table: &str| {
        json!({
            "TableName": table,
            "Item": {"pk": {"S": "a"}, "v": {"S": "1"}},
        })
    };
    let read = |table: &str| json!({"TableName": table, "Key": {"pk": {"S": "a"}}});
    let cases = vec![
        PolicyCase {
            case: "an Allow conditioned on the tag value the first table carries",
            statements: json!([{
                "Effect": "Allow",
                "Action": "dynamodb:*",
                "Resource": "*",
                "Condition": {"StringEquals": {"aws:ResourceTag/tier": "gold"}},
            }]),
            probes: vec![
                Probe {
                    case: "a write to the table carrying it",
                    operation: "PutItem",
                    body: item("gold"),
                    denied: false,
                },
                Probe {
                    case: "a read of the table carrying it",
                    operation: "GetItem",
                    body: read("gold"),
                    denied: false,
                },
                Probe {
                    case: "a control-plane read of the table carrying it",
                    operation: "DescribeTable",
                    body: json!({"TableName": "gold"}),
                    denied: false,
                },
                Probe {
                    case: "a write to the table tagged otherwise",
                    operation: "PutItem",
                    body: item("silver"),
                    denied: true,
                },
                Probe {
                    case: "a control-plane read of the table tagged otherwise",
                    operation: "DescribeTable",
                    body: json!({"TableName": "silver"}),
                    denied: true,
                },
            ],
        },
        PolicyCase {
            case: "a Deny scoped to the tag value the second table carries",
            statements: json!([
                {"Effect": "Allow", "Action": "dynamodb:*", "Resource": "*"},
                {
                    "Effect": "Deny",
                    "Action": "dynamodb:*",
                    "Resource": "*",
                    "Condition": {"StringEquals": {"aws:ResourceTag/tier": "silver"}},
                },
            ]),
            probes: vec![
                Probe {
                    case: "a write to the table it names",
                    operation: "PutItem",
                    body: item("silver"),
                    denied: true,
                },
                Probe {
                    case: "a write to the table it does not",
                    operation: "PutItem",
                    body: item("gold"),
                    denied: false,
                },
            ],
        },
        PolicyCase {
            case: "an Allow conditioned on a tag key one table does not hold",
            statements: json!([{
                "Effect": "Allow",
                "Action": "dynamodb:*",
                "Resource": "*",
                "Condition": {"Null": {"aws:ResourceTag/team": "false"}},
            }]),
            probes: vec![
                Probe {
                    case: "the table holding that key",
                    operation: "PutItem",
                    body: item("gold"),
                    denied: false,
                },
                Probe {
                    case: "the table holding no tag under it",
                    operation: "PutItem",
                    body: item("silver"),
                    denied: true,
                },
            ],
        },
        PolicyCase {
            case: "an Allow of a tagging call conditioned on the tag it writes",
            statements: json!([{
                "Effect": "Allow",
                "Action": "dynamodb:TagResource",
                "Resource": "*",
                "Condition": {"StringEquals": {"aws:RequestTag/owner": "search"}},
            }]),
            probes: vec![
                Probe {
                    case: "the tagging call writing that value",
                    operation: "TagResource",
                    body: json!({
                        "ResourceArn": table_arn("gold"),
                        "Tags": tag_list(&[("owner", "search")]),
                    }),
                    denied: false,
                },
                Probe {
                    case: "the tagging call writing another value",
                    operation: "TagResource",
                    body: json!({
                        "ResourceArn": table_arn("gold"),
                        "Tags": tag_list(&[("owner", "orders")]),
                    }),
                    denied: true,
                },
            ],
        },
    ];
    drive(&router, "ddb-resource-tag", cases).await;
}

/// RULE: a call of an operation carrying a `ReturnConsumedCapacity` member publishes
/// `dynamodb:ReturnConsumedCapacity` with the report the request asked for and with NO value
/// where it asked for none, so a clause over the key selects the requests that really ask for
/// that report — and a request providing no value for the key is refused by none of them.
#[tokio::test]
async fn the_capacity_report_key_carries_what_the_request_asked_for() {
    let router = emulator();
    tagged_active_table(&router, "capacity", &[("tier", "gold")]).await;
    // The write and the read a row's clause decides, each with the capacity report the
    // request asks for — and without the member at all, which is the request that provides
    // the key no value.
    let write = |report: Option<&str>| {
        let mut body = json!({
            "TableName": "capacity",
            "Item": {"pk": {"S": "a"}, "v": {"S": "1"}},
        });
        if let Some(report) = report {
            body["ReturnConsumedCapacity"] = json!(report);
        }
        body
    };
    let read = |report: Option<&str>| {
        let mut body = json!({"TableName": "capacity", "Key": {"pk": {"S": "a"}}});
        if let Some(report) = report {
            body["ReturnConsumedCapacity"] = json!(report);
        }
        body
    };
    // The reports the member takes, from `ReturnConsumedCapacity`'s own value set
    // (smithy_query shape="ReturnConsumedCapacity": INDEXES, TOTAL, NONE).
    let cases = vec![
        PolicyCase {
            case: "a Deny of the calls asking for the total report",
            statements: json!([
                {"Effect": "Allow", "Action": "dynamodb:*", "Resource": "*"},
                {
                    "Effect": "Deny",
                    "Action": "dynamodb:*",
                    "Resource": "*",
                    "Condition": {
                        "StringEquals": {"dynamodb:ReturnConsumedCapacity": "TOTAL"},
                    },
                },
            ]),
            probes: vec![
                Probe {
                    case: "a write asking for that report",
                    operation: "PutItem",
                    body: write(Some("TOTAL")),
                    denied: true,
                },
                Probe {
                    case: "a read asking for that report",
                    operation: "GetItem",
                    body: read(Some("TOTAL")),
                    denied: true,
                },
                Probe {
                    case: "a write asking for another report",
                    operation: "PutItem",
                    body: write(Some("INDEXES")),
                    denied: false,
                },
                Probe {
                    case: "a write asking for no report",
                    operation: "PutItem",
                    body: write(Some("NONE")),
                    denied: false,
                },
                Probe {
                    case: "a write that provides the key no value at all",
                    operation: "PutItem",
                    body: write(None),
                    denied: false,
                },
                Probe {
                    case: "a read that provides the key no value at all",
                    operation: "GetItem",
                    body: read(None),
                    denied: false,
                },
            ],
        },
        PolicyCase {
            case: "an Allow conditioned on the total report",
            statements: json!([{
                "Effect": "Allow",
                "Action": "dynamodb:*",
                "Resource": "*",
                "Condition": {"StringEquals": {"dynamodb:ReturnConsumedCapacity": "TOTAL"}},
            }]),
            probes: vec![
                Probe {
                    case: "a write asking for that report",
                    operation: "PutItem",
                    body: write(Some("TOTAL")),
                    denied: false,
                },
                Probe {
                    case: "a write asking for another one",
                    operation: "PutItem",
                    body: write(Some("INDEXES")),
                    denied: true,
                },
                Probe {
                    case: "a write that provides the key no value",
                    operation: "PutItem",
                    body: write(None),
                    denied: true,
                },
            ],
        },
        PolicyCase {
            case: "a Deny of the calls that provide the key no value",
            statements: json!([
                {"Effect": "Allow", "Action": "dynamodb:*", "Resource": "*"},
                {
                    "Effect": "Deny",
                    "Action": "dynamodb:*",
                    "Resource": "*",
                    "Condition": {"Null": {"dynamodb:ReturnConsumedCapacity": "true"}},
                },
            ]),
            probes: vec![
                Probe {
                    case: "a write carrying no such member",
                    operation: "PutItem",
                    body: write(None),
                    denied: true,
                },
                Probe {
                    case: "a write naming a report",
                    operation: "PutItem",
                    body: write(Some("TOTAL")),
                    denied: false,
                },
            ],
        },
    ];
    drive(&router, "ddb-capacity-report", cases).await;
}

/// Every operation of this service whose authorization resolves NO resource of its own, with
/// the IAM action it performs: a listing of the account's table resources, a report of the
/// account's quotas, and the listing of an action that supports no resource-level permission.
///
/// The names and their actions are this service's own operation names
/// (`smithy_query(query="list_operations")`); each acts on the account's table namespace
/// rather than on one table, so no resource's tags are part of its request.
const NO_RESOURCE_OPERATIONS: &[(&str, &str)] = &[
    ("ListTables", "dynamodb:ListTables"),
    ("DescribeLimits", "dynamodb:DescribeLimits"),
    ("ListBackups", "dynamodb:ListBackups"),
    ("ListContributorInsights", "dynamodb:ListContributorInsights"),
];

/// One clause written over a resource-tag key, and whether a request that resolves no resource
/// SATISFIES it — which is what decides whether the `Deny` carrying it applies to such a call.
struct TagClause {
    case: &'static str,
    /// The `Condition` element of the deny, or `None` for a deny carrying none.
    condition: Option<Value>,
    /// Whether the clause holds for a request carrying no value for the key, so the deny
    /// applies and the call is refused by an EXPLICIT deny.
    applies: bool,
}

/// RULE: a call that resolves NO resource carries no value for any key of the resource-tag
/// family and ANSWERS that it carries none, so a clause over one of those keys is decided from
/// that absence — IAM's own reading of a key with no value: a plain comparison does not hold
/// (so a `Deny` carrying it refuses nothing), while a negated comparison, an `IfExists`
/// spelling, `ForAllValues:` over the empty set and a `Null` clause asking for absence all hold
/// (so a `Deny` carrying one of those still refuses).
///
/// The rows span the operator families that reading distinguishes, and each is taken against
/// every operation of the class.
#[tokio::test]
async fn a_call_that_resolves_no_resource_carries_no_resource_tag() {
    let router = emulator();
    let key = "aws:ResourceTag/locked";
    let clauses = [
        TagClause {
            case: "an equality comparison, which no absent value satisfies",
            condition: Some(json!({"StringEquals": {key: "on"}})),
            applies: false,
        },
        TagClause {
            case: "a pattern comparison, likewise",
            condition: Some(json!({"StringLike": {key: "o*"}})),
            applies: false,
        },
        TagClause {
            case: "a set qualifier asking for ANY value, which the empty set fails",
            condition: Some(json!({"ForAnyValue:StringEquals": {key: "on"}})),
            applies: false,
        },
        TagClause {
            case: "a presence test asking whether the key is present",
            condition: Some(json!({"Null": {key: "false"}})),
            applies: false,
        },
        TagClause {
            case: "a negated comparison, which an absent value satisfies",
            condition: Some(json!({"StringNotEquals": {key: "on"}})),
            applies: true,
        },
        TagClause {
            case: "the IfExists spelling, which skips the comparison",
            condition: Some(json!({"StringEqualsIfExists": {key: "on"}})),
            applies: true,
        },
        TagClause {
            case: "a set qualifier asking for ALL values, which the empty set satisfies",
            condition: Some(json!({"ForAllValues:StringEquals": {key: "on"}})),
            applies: true,
        },
        TagClause {
            case: "a presence test asking whether the key is absent",
            condition: Some(json!({"Null": {key: "true"}})),
            applies: true,
        },
        TagClause {
            case: "a deny carrying no condition at all",
            condition: None,
            applies: true,
        },
    ];

    for (index, clause) in clauses.iter().enumerate() {
        let mut deny = json!({"Effect": "Deny", "Action": "dynamodb:*", "Resource": "*"});
        if let Some(condition) = &clause.condition {
            deny["Condition"] = condition.clone();
        }
        let statements = json!([
            {"Effect": "Allow", "Action": "dynamodb:*", "Resource": "*"},
            deny,
        ]);
        let role = format!("ddb-no-resource-tag-{index}");
        let session = role_session(&router, clause.case, &role, &statements).await;
        for (operation, action) in NO_RESOURCE_OPERATIONS {
            let (status, body) = ddb(&router, &session, operation, &json!({})).await;
            if !clause.applies {
                assert_eq!(
                    status, 200,
                    "case {} / {operation}: the clause is not satisfied by a request carrying no \
                     value for {key}, so the deny does not apply and the call is served, got \
                     {status} with {body}",
                    clause.case
                );
                continue;
            }
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, ACCESS_DENIED),
                "case {} / {operation}: expected the deny of {action} to apply, got {status} with \
                 {body}",
                clause.case
            );
            let expected = format!(
                "User: arn:aws:sts::{ACCOUNT}:assumed-role/{role}/{SESSION} is not authorized to \
                 perform: {action} on resource: {} with an explicit deny in an identity-based \
                 policy",
                table_arn("*")
            );
            let reported = body
                .get("message")
                .or_else(|| body.get("Message"))
                .and_then(Value::as_str)
                .unwrap_or("<no message>");
            assert_eq!(
                reported, expected,
                "case {} / {operation}: expected the refusal {expected:?}, got {reported:?}",
                clause.case
            );
        }
    }
}

/// RULE: the same document decides a call that DOES resolve a resource from that resource's own
/// tags, so one tag-conditioned `Deny` refuses the calls on the tagged table and leaves both the
/// calls on an untagged one and the account-level listings served — which is what makes the
/// absence above a property of the REQUEST rather than of the key.
#[tokio::test]
async fn a_tag_conditioned_deny_refuses_the_tagged_table_and_not_the_listing() {
    let router = emulator();
    tagged_active_table(&router, "locked-table", &[("locked", "on")]).await;
    tagged_active_table(&router, "open-table", &[("locked", "off")]).await;
    let statements = json!([
        {"Effect": "Allow", "Action": "dynamodb:*", "Resource": "*"},
        {
            "Effect": "Deny",
            "Action": "dynamodb:*",
            "Resource": "*",
            "Condition": {"StringEquals": {"aws:ResourceTag/locked": "on"}},
        },
    ]);
    let case = "a tag-conditioned deny beside a wildcard allow";
    let session = role_session(&router, case, "ddb-tag-deny-split", &statements).await;

    let probes = [
        ("a read of the table carrying the tag value", "GetItem",
         json!({"TableName": "locked-table", "Key": {"pk": {"S": "a"}}}), true),
        ("a control-plane read of that table", "DescribeTable",
         json!({"TableName": "locked-table"}), true),
        ("a read of the table tagged otherwise", "GetItem",
         json!({"TableName": "open-table", "Key": {"pk": {"S": "a"}}}), false),
        ("the listing of the account's tables", "ListTables", json!({}), false),
        ("the report of the account's quotas", "DescribeLimits", json!({}), false),
    ];
    for (probe, operation, body, denied) in probes {
        let (status, answered) = ddb(&router, &session, operation, &body).await;
        if denied {
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, ACCESS_DENIED),
                "case {case:?} / {probe}: expected {operation} to be refused, got {status} with \
                 {answered}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?} / {probe}: expected {operation} to be served, got {status} with \
                 {answered}"
            );
        }
    }

    // Both tables are listed, which is what the caller came for: the listing is served and
    // reports the account's tables rather than an empty page.
    let listed = ddb(&router, &session, "ListTables", &json!({})).await.1;
    let names: Vec<String> = listed["TableNames"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|name| name.as_str().map(str::to_string))
        .collect();
    for table in ["locked-table", "open-table"] {
        assert!(
            names.contains(&table.to_string()),
            "case {case:?}: the served listing must report {table:?}, got {names:?}"
        );
    }
}
