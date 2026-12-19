// SPDX-License-Identifier: CC0-1.0

//! WHO may reach AWS Config's operations, driven end to end over the real wire path (an
//! `awsJson1_1` request through the multi-service router into the mounted service), so what
//! is asserted is what a client holding those credentials sees.
//!
//! THE RULE UNDER TEST: every request to this service is authorized against the IAM
//! identity-based policies in force on the principal its credentials name BEFORE the
//! operation reads or writes anything. The action is `config:<OperationName>`, plus
//! `config:TagResource` when the request carries `Tags`, and it is judged against the
//! resource the request addresses — the ARN this account holds the Config rule it names
//! under, the `stored-query/<QueryName>/*` ARN of the stored query it names, the ARN a tag
//! call carries, or IAM's any-resource wildcard for a request that addresses none. An
//! explicit `Deny` covering the action wins over any `Allow`, and a request no readable
//! `Allow` covers falls to IAM's default deny; either way the answer is HTTP 400
//! `AccessDeniedException` naming the principal, the action and — when the request
//! addressed one — the resource Config reports for it, and nothing is created, deleted,
//! tagged or recorded. A request a matching `Allow` covers reaches the operation's own
//! answer, whatever that answer is.
//!
//! The role, its policies and the session live in the IAM and STS stores of the SAME shared
//! engine — the stores those services' own handlers write — so the documents under test are
//! the ones `iam:PutRolePolicy` stores and the principal a refusal blames is the one
//! `sts:GetCallerIdentity` answers for the key the request signed with.
//!
//! The tables span what the rule generalises over: the operation (a delete, a write, an
//! evaluation delivery, a reporting query, a stored-query read and a tag call), the
//! document in force (none at all, another action of this service, another service's
//! actions, the action in another case, the whole service, everything, and an explicit deny
//! beside an allow), the resource an allow is scoped to (every resource, exactly the
//! resource the request names, another resource of this service), the principal (an
//! assumed-role session, an IAM user's long-term key and the account's own published
//! credential), and whether the request carries tags.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::EmulatedService;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts;
use smithy_server_runtime::MultiServiceRouter;

/// This service's IAM action prefix: its `arnNamespace`, which is also its `sigv4Name`
/// (`smithy_query(query="service_info")`).
const ACTION_PREFIX: &str = "config";

/// The error shape an authorization refusal carries, and the status it carries it at.
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 400;

/// The Region every request of this suite is signed for.
const REGION: &str = "us-west-2";

/// The access key id of the assumed-role session the policy rows sign with, the role it is
/// assumed from, and the session's own name.
const SESSION_KEY_ID: &str = "ASIAEXAMPLECONFIGSES";
const ROLE: &str = "config-operator";
const SESSION: &str = "config-session";

/// The access key id of the IAM user one row signs with, and the user itself.
const USER_KEY_ID: &str = "AKIAEXAMPLECONFIGUSR";
const USER_NAME: &str = "config-reader";

/// An access key id neither store holds a record for: the account's own published
/// credential, which carries no IAM policies.
const ACCOUNT_KEY_ID: &str = "AKIDEXAMPLE";

/// The name of the inline policy the role and the user carry.
const POLICY_NAME: &str = "inline";

/// How long the seeded session lasts: an hour, STS's own default.
const SESSION_SECONDS: i32 = 3_600;

/// One answer off the wire.
struct Answer {
    status: u16,
    code: Option<String>,
    message: Option<String>,
    body: Value,
}

impl Answer {
    /// Whether this answer is the authorization refusal.
    fn refused(&self) -> bool {
        self.status == ACCESS_DENIED_STATUS && self.code.as_deref() == Some(ACCESS_DENIED)
    }
}

/// This service beside the IAM and STS services over ONE shared engine, so the policies and
/// the session a case seeds are the ones those services hold.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    /// The three services on one engine, with the role, the session and the user seeded —
    /// no policy is attached, so a case says what is in force.
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        let emulator = Self { router, engine };
        emulator.given_session();
        emulator.given_user_key();
        emulator
    }

    /// Call `operation` as the credential `key_id` speaks for.
    async fn call(&self, key_id: &str, operation: &str, body: &Value) -> Answer {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("StarlingDoveService.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={key_id}/20260101/{REGION}/config/aws4_request, \
                     SignedHeaders=host;x-amz-date, Signature=deadbeef"
                ),
            )
            .body(bytes::Bytes::from(body.to_string()))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body: Value = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Answer {
            status,
            code: body
                .get("__type")
                .and_then(Value::as_str)
                .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string()),
            message: body
                .get("message")
                .or_else(|| body.get("Message"))
                .and_then(Value::as_str)
                .map(str::to_string),
            body,
        }
    }

    /// Call `operation` as the account's own credential — which carries no IAM policies, so
    /// it is how a case SEEDS the resources a later row addresses — and require a 200.
    async fn seeded(&self, operation: &str, body: &Value) -> Value {
        let answer = self.call(ACCOUNT_KEY_ID, operation, body).await;
        assert_eq!(
            answer.status, 200,
            "seeding {operation}: expected HTTP 200, got {} with {}",
            answer.status, answer.body
        );
        answer.body
    }

    /// Put the configuration recorder a Config RULE needs before it can be created ("You
    /// must create a configuration recorder before you can create or update a Config
    /// rule"), as the account's own credential.
    async fn given_recorder(&self) {
        self.seeded(
            "PutConfigurationRecorder",
            &json!({ "ConfigurationRecorder": { "roleARN": format!(
                "arn:aws:iam::{}:role/config-role",
                ::engine::emulator_account_id()
            ) } }),
        )
        .await;
    }

    /// Record the role and the assumed-role session [`SESSION_KEY_ID`] speaks for, as
    /// `iam:CreateRole` and `sts:AssumeRole` record them.
    fn given_session(&self) {
        let role_arn = role_arn();
        let iam_store = iam::service_state(&*self.engine).expect("the IAM store");
        iam_store.lock().roles.insert(
            iam::name_key(ROLE),
            ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role {
                path: "/".to_string(),
                role_name: ROLE.to_string(),
                role_id: "AROAEXAMPLECONFIGROLE".to_string(),
                arn: role_arn.clone(),
                create_date: ::aws_smithy_types::DateTime::from_secs(0),
                assume_role_policy_document: None,
                description: None,
                max_session_duration: None,
                max_signin_session_duration: None,
                permissions_boundary: None,
                tags: None,
                role_last_used: None,
                source_role_template: None,
            },
        );
        let vend = sts::NewSession {
            role_arn: Some(role_arn.clone()),
            ..sts::NewSession::new(
                sts::Identity {
                    user_id: sts::role_id(&role_arn),
                    account: ::engine::emulator_account_id().to_string(),
                    arn: session_arn(),
                },
                sts::SessionKind::AssumedRole,
                SESSION_SECONDS,
            )
        };
        let store = sts::service_state(&*self.engine).expect("the STS store");
        store
            .lock()
            .insert(vend.into_session(SESSION_KEY_ID, SystemTime::now()))
            .expect("the session is recorded");
    }

    /// Record the IAM user [`USER_KEY_ID`] belongs to, as `iam:CreateUser` and
    /// `iam:CreateAccessKey` record one. NO policy is attached.
    fn given_user_key(&self) {
        let store = iam::service_state(&*self.engine).expect("the IAM store");
        let mut store = store.lock();
        store.users.insert(
            iam::name_key(USER_NAME),
            ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::User {
                path: "/".to_string(),
                user_name: USER_NAME.to_string(),
                user_id: "AIDAEXAMPLECONFIGUSER".to_string(),
                arn: user_arn(),
                create_date: ::aws_smithy_types::DateTime::from_secs(0),
                password_last_used: None,
                permissions_boundary: None,
                tags: None,
            },
        );
        store.access_keys.insert(
            USER_KEY_ID.to_string(),
            iam::AccessKeyRecord {
                user_key: iam::name_key(USER_NAME),
                status: iam::ACCESS_KEY_ACTIVE_STATUS.to_string(),
                create_date: ::aws_smithy_types::DateTime::from_secs(0),
            },
        );
    }

    /// Put `document` in force on the role an assumed-role session is of, as
    /// `iam:PutRolePolicy` does; `None` takes every policy off it, as
    /// `iam:DeleteRolePolicy` does.
    fn given_role_policy(&self, document: Option<&Value>) {
        let store = iam::service_state(&*self.engine).expect("the IAM store");
        let mut store = store.lock();
        store.role_inline_policies.remove(&iam::name_key(ROLE));
        if let Some(document) = document {
            store
                .role_inline_policies
                .insert(iam::name_key(ROLE), inline(document));
        }
    }

    /// The same for the IAM user, as `iam:PutUserPolicy` does.
    fn given_user_policy(&self, document: Option<&Value>) {
        let store = iam::service_state(&*self.engine).expect("the IAM store");
        let mut store = store.lock();
        store.user_inline_policies.remove(&iam::name_key(USER_NAME));
        if let Some(document) = document {
            store
                .user_inline_policies
                .insert(iam::name_key(USER_NAME), inline(document));
        }
    }
}

/// One inline policy holding `document`, as `iam:PutRolePolicy` stores one.
fn inline(document: &Value) -> BTreeMap<String, iam::InlinePolicy> {
    BTreeMap::from([(
        iam::name_key(POLICY_NAME),
        iam::InlinePolicy {
            policy_name: POLICY_NAME.to_string(),
            policy_document: document.to_string(),
        },
    )])
}

/// The ARN the account holds the role under — the identity whose policies an assumed-role
/// session's request is judged on.
fn role_arn() -> String {
    format!("arn:aws:iam::{}:role/{ROLE}", ::engine::emulator_account_id())
}

/// The principal ARN the seeded session speaks for — what its refusals must name.
fn session_arn() -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{ROLE}/{SESSION}",
        ::engine::emulator_account_id()
    )
}

/// The IAM user's ARN, as IAM holds it and `sts:GetCallerIdentity` reports it.
fn user_arn() -> String {
    format!(
        "arn:aws:iam::{}:user/{USER_NAME}",
        ::engine::emulator_account_id()
    )
}

/// The ARN of the stored query `name` as a policy and a refusal name it: the query's ARN
/// with the `*` any id matches in the resource-id segment, because the id is Config's and no
/// request names one. Built through the same ARN builder every ARN this service mints comes
/// from.
fn stored_query_resource(name: &str) -> String {
    ::emulator_server::emulator_arn(ACTION_PREFIX, REGION, &format!("stored-query/{name}/*"))
}

/// A policy allowing `actions` on every resource.
fn allow(actions: Value) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": "*" }],
    })
}

/// A policy allowing `actions` on exactly `resources`.
fn allow_on(actions: Value, resources: Value) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": resources }],
    })
}

/// A policy allowing every action of this service beside a `Deny` of `action`.
fn allow_all_but(action: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            { "Effect": "Allow", "Action": format!("{ACTION_PREFIX}:*"), "Resource": "*" },
            { "Effect": "Deny", "Action": action, "Resource": "*" },
        ],
    })
}

/// Which of IAM's two refusals a row expects.
#[derive(Debug, Clone, Copy)]
enum Refusal {
    /// The default deny of a request no statement allows.
    DefaultDeny,
    /// The explicit deny of a request a `Deny` statement covers.
    ExplicitDeny,
}

impl Refusal {
    /// The clause IAM closes the refusal with.
    fn reason(self, action: &str) -> String {
        match self {
            Self::DefaultDeny => {
                format!("because no identity-based policy allows the {action} action")
            }
            Self::ExplicitDeny => "with an explicit deny in an identity-based policy".to_string(),
        }
    }
}

/// The sentence IAM refuses a request with: who, which action, the resource Config reports
/// for the request when it addressed one, and which of its rules refused.
fn not_authorized(
    principal: &str,
    action: &str,
    resource: Option<&str>,
    refusal: Refusal,
) -> String {
    let clause = resource.map_or_else(String::new, |resource| format!(" on resource: {resource}"));
    format!(
        "User: {principal} is not authorized to perform: {action}{clause} {}",
        refusal.reason(action)
    )
}

/// Assert `answer` is the authorization refusal, carrying `message`.
fn assert_refused(case: &str, answer: &Answer, message: &str) {
    assert!(
        answer.refused(),
        "case {case:?}: expected HTTP {ACCESS_DENIED_STATUS} {ACCESS_DENIED}, got {} {:?} with {}",
        answer.status,
        answer.code,
        answer.body
    );
    assert_eq!(
        answer.message.as_deref(),
        Some(message),
        "case {case:?}: expected IAM's wording, got {:?}",
        answer.message
    );
}

/// Assert `answer` is NOT the authorization refusal: whatever the operation itself answers
/// for the request, it reached the operation.
fn assert_not_refused(case: &str, answer: &Answer) {
    assert!(
        !answer.refused(),
        "case {case:?}: an allowed request must reach the operation, got {} with {}",
        answer.status,
        answer.body
    );
}

/// A minimal managed Config rule named `name`, as `PutConfigRule` takes one.
fn managed_rule(name: &str) -> Value {
    json!({
        "ConfigRule": {
            "ConfigRuleName": name,
            "Source": { "Owner": "AWS", "SourceIdentifier": "S3_BUCKET_VERSIONING_ENABLED" },
        }
    })
}

/// A `PutStoredQuery` body for `name`, carrying `tags` only when a row asks for them.
fn stored_query(name: &str, tags: Option<Value>) -> Value {
    let mut body = json!({
        "StoredQuery": {
            "QueryName": name,
            "Expression": "SELECT resourceId WHERE resourceType = 'AWS::S3::Bucket'",
        }
    });
    if let Some(tags) = tags {
        body["Tags"] = tags;
    }
    body
}

/// Whether `rule` is reported ACTIVE by `DescribeConfigRules` — what a refused delete must
/// leave behind.
async fn is_active(emulator: &Emulator, rule: &str) -> bool {
    let reported = emulator
        .call(
            ACCOUNT_KEY_ID,
            "DescribeConfigRules",
            &json!({ "ConfigRuleNames": [rule] }),
        )
        .await;
    reported.body["ConfigRules"]
        .as_array()
        .is_some_and(|rules| {
            rules.iter().any(|held| {
                held["ConfigRuleName"] == json!(rule) && held["ConfigRuleState"] == json!("ACTIVE")
            })
        })
}

/// One operation under the gate: the action it asks for, a request the operation would
/// otherwise answer, and the resource Config reports for that request (`None` for a request
/// that addresses none).
struct Guarded {
    operation: &'static str,
    body: Value,
    resource: Option<String>,
}

/// A spanning set of this service's operations, each with a request the modelled constraints
/// admit — so a refused row is refused by the gate rather than by the request layer, and an
/// allowed row reaches the operation's own answer.
fn guarded(rule: &str, query: &str, tagged: &str) -> Vec<Guarded> {
    vec![
        Guarded {
            operation: "DeleteConfigRule",
            body: json!({ "ConfigRuleName": rule }),
            resource: Some(rule.to_string()),
        },
        Guarded {
            operation: "PutConfigRule",
            body: managed_rule(rule),
            resource: Some(rule.to_string()),
        },
        Guarded {
            operation: "DescribeConfigRules",
            body: json!({}),
            resource: None,
        },
        Guarded {
            operation: "PutEvaluations",
            body: json!({
                "ResultToken": "a token this service did not mint",
                "TestMode": true,
                "Evaluations": [{
                    "ComplianceResourceType": "AWS::S3::Bucket",
                    "ComplianceResourceId": "a-bucket",
                    "ComplianceType": "COMPLIANT",
                    "OrderingTimestamp": 1_700_000_000u64,
                }],
            }),
            resource: None,
        },
        Guarded {
            operation: "GetStoredQuery",
            body: json!({ "QueryName": query }),
            resource: Some(stored_query_resource(query)),
        },
        Guarded {
            operation: "PutStoredQuery",
            body: stored_query(tagged, None),
            resource: Some(stored_query_resource(tagged)),
        },
        Guarded {
            operation: "ListTagsForResource",
            body: json!({ "ResourceArn": ::emulator_server::emulator_arn(
                ACTION_PREFIX,
                REGION,
                "config-rule/config-rule-0123456789ab",
            ) }),
            resource: Some(::emulator_server::emulator_arn(
                ACTION_PREFIX,
                REGION,
                "config-rule/config-rule-0123456789ab",
            )),
        },
    ]
}

/// RULE: a request is served only when the identity-based policies in force on the principal
/// its credential names allow `config:<OperationName>` on the resource it addresses; every
/// other request is refused `AccessDeniedException` naming the principal, the action and
/// that resource, and performs nothing.
#[tokio::test]
async fn an_action_no_identity_based_policy_allows_is_refused() {
    const RULE: &str = "authorization-rule";
    const QUERY: &str = "authorization-query";
    const TAGGED: &str = "authorization-write";
    let emulator = Emulator::new();
    emulator.given_recorder().await;

    for guarded in guarded(RULE, QUERY, TAGGED) {
        let action = format!("{ACTION_PREFIX}:{}", guarded.operation);
        // (case, the document in force, whether the request reaches the operation, and —
        //  when it does not — which of IAM's rules refused it)
        let documents: Vec<(&str, Option<Value>, Option<Refusal>)> = vec![
            ("no policy at all", None, Some(Refusal::DefaultDeny)),
            (
                "another action of this service",
                Some(allow(json!(format!("{ACTION_PREFIX}:DescribeDeliveryChannels")))),
                Some(Refusal::DefaultDeny),
            ),
            (
                "another service's actions",
                Some(allow(json!("s3:*"))),
                Some(Refusal::DefaultDeny),
            ),
            (
                "an explicit deny beside an allow of the whole service",
                Some(allow_all_but(&action)),
                Some(Refusal::ExplicitDeny),
            ),
            ("exactly the action", Some(allow(json!(action))), None),
            (
                "the action in another case, which IAM compares case-insensitively",
                Some(allow(json!(action.to_uppercase()))),
                None,
            ),
            (
                "every action of this service",
                Some(allow(json!(format!("{ACTION_PREFIX}:*")))),
                None,
            ),
            ("every action there is", Some(allow(json!("*"))), None),
        ];
        for (document_case, document, refusal) in documents {
            let case = format!("{} under {document_case}", guarded.operation);
            // The resources every row addresses, re-seeded so a row that deletes or
            // overwrites one does not decide the next row's answer — and the query a write
            // row would create taken away again, so "nothing was created" means this row.
            emulator.seeded("PutConfigRule", &managed_rule(RULE)).await;
            emulator
                .seeded("PutStoredQuery", &stored_query(QUERY, None))
                .await;
            emulator
                .call(
                    ACCOUNT_KEY_ID,
                    "DeleteStoredQuery",
                    &json!({ "QueryName": TAGGED }),
                )
                .await;
            emulator.given_role_policy(document.as_ref());

            let answer = emulator
                .call(SESSION_KEY_ID, guarded.operation, &guarded.body)
                .await;
            match refusal {
                Some(refusal) => {
                    assert_refused(
                        &case,
                        &answer,
                        &not_authorized(
                            &session_arn(),
                            &action,
                            guarded.resource.as_deref(),
                            refusal,
                        ),
                    );
                    // A refused call performs nothing: the rule a refused delete named is
                    // still there, and a refused write created no query.
                    assert!(
                        is_active(&emulator, RULE).await,
                        "case {case:?}: a refused call must leave the rule it named behind"
                    );
                    let saved = emulator
                        .call(ACCOUNT_KEY_ID, "GetStoredQuery", &json!({"QueryName": TAGGED}))
                        .await;
                    assert_eq!(
                        saved.status, 400,
                        "case {case:?}: a refused write must create no stored query, got {}",
                        saved.body
                    );
                }
                None => assert_not_refused(&case, &answer),
            }
        }
    }
}

/// RULE: the resource half of the decision is the resource the request addresses — a Config
/// rule is judged against the ARN this account holds it under, so a grant scoped to one
/// rule's ARN serves a call about that rule and refuses one about another, naming the rule
/// the request asked about, and widening the grant lets the same call through.
#[tokio::test]
async fn a_resource_scoped_grant_confines_a_call_to_the_resource_it_names() {
    const GRANTED: &str = "granted-rule";
    const OTHER: &str = "other-rule";
    let emulator = Emulator::new();
    let action = format!("{ACTION_PREFIX}:DeleteConfigRule");
    emulator.given_recorder().await;

    emulator.seeded("PutConfigRule", &managed_rule(GRANTED)).await;
    emulator.seeded("PutConfigRule", &managed_rule(OTHER)).await;
    let arn_of = |rule: &str| -> String {
        let state = ::service_com_amazonaws_configservice_starlingdoveservice::state::service_state(
            &*emulator.engine,
        )
        .expect("the Config store");
        let arn = state
            .lock()
            .config_rules
            .get(rule)
            .map(|held| held.arn.clone());
        arn.unwrap_or_else(|| panic!("the rule {rule:?} was created, so this account holds it"))
    };
    let granted_arn = arn_of(GRANTED);
    let other_arn = arn_of(OTHER);

    // Scoped to ONE rule's ARN: the call about that rule is served.
    emulator.given_role_policy(Some(&allow_on(json!(action), json!(granted_arn))));
    let answer = emulator
        .call(
            SESSION_KEY_ID,
            "DeleteConfigRule",
            &json!({ "ConfigRuleName": GRANTED }),
        )
        .await;
    assert_not_refused("the granted rule", &answer);
    assert!(
        !is_active(&emulator, GRANTED).await,
        "case \"the granted rule\": the delete the policy allows must take the rule away"
    );

    // The same action on a rule the policy's `Resource` does not name is refused, and that
    // rule stays.
    let answer = emulator
        .call(
            SESSION_KEY_ID,
            "DeleteConfigRule",
            &json!({ "ConfigRuleName": OTHER }),
        )
        .await;
    assert_refused(
        "a rule outside the policy's resources",
        &answer,
        &not_authorized(
            &session_arn(),
            &action,
            Some(OTHER),
            Refusal::DefaultDeny,
        ),
    );
    assert!(
        is_active(&emulator, OTHER).await,
        "case \"a rule outside the policy's resources\": a refused delete leaves the rule ACTIVE"
    );

    // Widened to that rule's ARN as well, the same call is served.
    emulator.given_role_policy(Some(&allow_on(
        json!(action),
        json!([granted_arn, other_arn]),
    )));
    let answer = emulator
        .call(
            SESSION_KEY_ID,
            "DeleteConfigRule",
            &json!({ "ConfigRuleName": OTHER }),
        )
        .await;
    assert_not_refused("the rule once its ARN is granted", &answer);
    assert!(
        !is_active(&emulator, OTHER).await,
        "case \"the rule once its ARN is granted\": the delete must take the rule away"
    );
}

/// RULE: the authorization decision precedes everything the handler would read, so an
/// evaluation delivery no policy allows is refused whatever its `ResultToken` says and
/// whichever `TestMode` it asks for; granted the action, the same token reaches the
/// operation's own answer.
#[tokio::test]
async fn a_delivery_is_judged_before_its_result_token_is_read() {
    let emulator = Emulator::new();
    let action = format!("{ACTION_PREFIX}:PutEvaluations");
    let delivery = |test_mode: bool| {
        json!({
            "ResultToken": "a token this service did not mint",
            "TestMode": test_mode,
            "Evaluations": [{
                "ComplianceResourceType": "AWS::S3::Bucket",
                "ComplianceResourceId": "a-bucket",
                "ComplianceType": "COMPLIANT",
                "OrderingTimestamp": 1_700_000_000u64,
            }],
        })
    };

    // A policy granting only a reporting query of this service.
    emulator.given_role_policy(Some(&allow(json!(format!(
        "{ACTION_PREFIX}:DescribeConfigRules"
    )))));
    for test_mode in [true, false] {
        let answer = emulator
            .call(SESSION_KEY_ID, "PutEvaluations", &delivery(test_mode))
            .await;
        assert_refused(
            &format!("an ungranted delivery with TestMode {test_mode}"),
            &answer,
            // No resource clause: the delivery addresses no resource of its own.
            &not_authorized(&session_arn(), &action, None, Refusal::DefaultDeny),
        );
    }

    // Granted the action, the same token reaches the operation, which judges it itself: a
    // token this service did not mint is its own refusal, and a test run writes nothing and
    // reports no failed evaluation.
    emulator.given_role_policy(Some(&allow(json!(action))));
    let answered = emulator
        .call(SESSION_KEY_ID, "PutEvaluations", &delivery(false))
        .await;
    assert_eq!(
        (answered.status, answered.code.as_deref()),
        (400, Some("InvalidResultTokenException")),
        "case \"a granted delivery carrying a token this service did not mint\": expected the \
         operation's own refusal, got {} with {}",
        answered.status,
        answered.body
    );
    let answered = emulator
        .call(SESSION_KEY_ID, "PutEvaluations", &delivery(true))
        .await;
    assert_eq!(
        answered.body["FailedEvaluations"].as_array().map(Vec::len),
        Some(0),
        "case \"a granted test run\": expected the operation's own answer, got {}",
        answered.body
    );
}

/// RULE: a request that carries `Tags` asks for `config:TagResource` as well as the
/// operation's own action, judged against the resource the write would tag — so a policy
/// without it serves the untagged write and refuses the tagged one, creating nothing, and
/// granting it lets the tagged write through. It holds for every tag-carrying write of this
/// model, not only the one a recording covers.
#[tokio::test]
async fn a_write_that_carries_tags_also_needs_the_tagging_permission() {
    const QUERY: &str = "tagged-query";
    const RULE: &str = "tagged-rule";
    let emulator = Emulator::new();
    let tag_action = format!("{ACTION_PREFIX}:{}", "TagResource");
    let tags = json!([{ "Key": "team", "Value": "beta" }]);
    emulator.given_recorder().await;

    // The stored-query and rule writes, granted on every resource — and NOT the tagging
    // permission.
    emulator.given_role_policy(Some(&allow(json!([
        format!("{ACTION_PREFIX}:PutStoredQuery"),
        format!("{ACTION_PREFIX}:GetStoredQuery"),
        format!("{ACTION_PREFIX}:PutConfigRule"),
        format!("{ACTION_PREFIX}:DescribeConfigRules"),
    ]))));

    // (case, the operation, the untagged body, the tagged body, the resource the tagging
    //  action is judged against)
    let rows: Vec<(&str, &str, Value, Value, String)> = vec![
        (
            "a stored-query write",
            "PutStoredQuery",
            stored_query(QUERY, None),
            stored_query(QUERY, Some(tags.clone())),
            stored_query_resource(QUERY),
        ),
        (
            "a Config rule write",
            "PutConfigRule",
            managed_rule(RULE),
            {
                let mut tagged = managed_rule(RULE);
                tagged["Tags"] = tags.clone();
                tagged
            },
            RULE.to_string(),
        ),
    ];
    for (case, operation, untagged, tagged, resource) in rows {
        // The identical write WITHOUT tags is served under the same policy.
        let answer = emulator.call(SESSION_KEY_ID, operation, &untagged).await;
        assert_not_refused(&format!("{case} without tags"), &answer);

        let answer = emulator.call(SESSION_KEY_ID, operation, &tagged).await;
        assert_refused(
            &format!("{case} with tags"),
            &answer,
            &not_authorized(
                &session_arn(),
                &tag_action,
                Some(&resource),
                Refusal::DefaultDeny,
            ),
        );
    }

    // Nothing the refused writes asked for was created beyond what the untagged ones saved:
    // a tagged write of a NAME nobody saved leaves that name unsaved.
    const UNSAVED: &str = "never-saved-query";
    let answer = emulator
        .call(
            SESSION_KEY_ID,
            "PutStoredQuery",
            &stored_query(UNSAVED, Some(tags.clone())),
        )
        .await;
    assert_refused(
        "a tagged write of a query nobody saved",
        &answer,
        &not_authorized(
            &session_arn(),
            &tag_action,
            Some(&stored_query_resource(UNSAVED)),
            Refusal::DefaultDeny,
        ),
    );
    let read = emulator
        .call(
            ACCOUNT_KEY_ID,
            "GetStoredQuery",
            &json!({ "QueryName": UNSAVED }),
        )
        .await;
    assert_eq!(
        (read.status, read.code.as_deref()),
        (400, Some("ResourceNotFoundException")),
        "case \"a tagged write of a query nobody saved\": the refused write created nothing, so \
         the read answers its not-found error, got {} with {}",
        read.status,
        read.body
    );

    // Granted the tagging permission, the same tagged write is served.
    emulator.given_role_policy(Some(&allow(json!([
        format!("{ACTION_PREFIX}:PutStoredQuery"),
        tag_action.clone(),
    ]))));
    let answer = emulator
        .call(
            SESSION_KEY_ID,
            "PutStoredQuery",
            &stored_query(UNSAVED, Some(tags)),
        )
        .await;
    assert_not_refused("a tagged write once the tagging permission is granted", &answer);
    let read = emulator
        .call(
            ACCOUNT_KEY_ID,
            "GetStoredQuery",
            &json!({ "QueryName": UNSAVED }),
        )
        .await;
    assert_eq!(
        read.body["StoredQuery"]["QueryName"],
        json!(UNSAVED),
        "case \"a tagged write once the tagging permission is granted\": the write must have \
         saved the query, got {}",
        read.body
    );
}

/// RULE: which principal the decision is made about is the one the request's credential
/// speaks for — an assumed-role session is judged on its ROLE's policies, an IAM user's
/// long-term key on the user's own, and the account's own published credential carries no
/// IAM policies and is not bounded by them.
#[tokio::test]
async fn the_decision_is_made_about_the_principal_the_credential_speaks_for() {
    let emulator = Emulator::new();
    let action = format!("{ACTION_PREFIX}:DescribeConfigRules");
    // Neither principal carries a policy yet.
    emulator.given_role_policy(None);
    emulator.given_user_policy(None);

    // (case, the key id, the principal a refusal names, whether the gate bounds it)
    let principals: Vec<(&str, &str, String, bool)> = vec![
        (
            "an assumed-role session",
            SESSION_KEY_ID,
            session_arn(),
            true,
        ),
        ("an IAM user's long-term key", USER_KEY_ID, user_arn(), true),
        (
            "the account's own published credential",
            ACCOUNT_KEY_ID,
            String::new(),
            false,
        ),
    ];
    for (case, key_id, principal, bounded) in &principals {
        let answer = emulator
            .call(key_id, "DescribeConfigRules", &json!({}))
            .await;
        if *bounded {
            assert_refused(
                case,
                &answer,
                &not_authorized(principal, &action, None, Refusal::DefaultDeny),
            );
        } else {
            assert_not_refused(case, &answer);
        }
    }

    // Each bounded principal is judged on ITS OWN documents: granting the role does not
    // serve the user, and granting the user does not serve the role.
    emulator.given_role_policy(Some(&allow(json!(action))));
    assert_not_refused(
        "an assumed-role session once its role is granted",
        &emulator
            .call(SESSION_KEY_ID, "DescribeConfigRules", &json!({}))
            .await,
    );
    assert_refused(
        "an IAM user while only the role is granted",
        &emulator
            .call(USER_KEY_ID, "DescribeConfigRules", &json!({}))
            .await,
        &not_authorized(&user_arn(), &action, None, Refusal::DefaultDeny),
    );
    emulator.given_user_policy(Some(&allow(json!(action))));
    assert_not_refused(
        "an IAM user once its own policy grants the action",
        &emulator
            .call(USER_KEY_ID, "DescribeConfigRules", &json!({}))
            .await,
    );
}
