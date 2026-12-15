// SPDX-License-Identifier: CC0-1.0

//! WHO may reach the Lex Models V2 control plane's operations, driven end to end over the
//! real wire path (a restJson1 request through the multi-service router into the mounted
//! service), so what is asserted is what a client holding those credentials sees.
//!
//! THE RULE UNDER TEST: every request to this service is authorized BEFORE the operation it
//! names reads or writes anything. The action is `lex:<OperationName>` and the resource is the
//! bot or bot alias ARN the request's own URI addresses, or IAM's any-resource wildcard for a
//! request that addresses neither. The request is allowed when a readable identity-based
//! policy in force on its principal allows that action on that resource, or when the
//! resource's OWN policy allows it to that principal; an explicit `Deny` in either wins over
//! any `Allow`; and a request nothing allows falls to IAM's default deny. A refused request is
//! answered `AccessDeniedException` naming the principal, the action and — when the request
//! addressed one — the resource, and nothing is created, changed or reported.
//!
//! The role, its policies and the session live in the IAM and STS stores of the SAME shared
//! engine — the stores those services' own handlers write — so the documents under test are
//! the ones `iam:PutRolePolicy` stores and the principal a refusal blames is the one
//! `sts:GetCallerIdentity` answers for the key the request signed with. The resource policies
//! are the ones this service's own `CreateResourcePolicyStatement` writes.
//!
//! The tables span what the rule generalises over: the OPERATION (a read of a bot, a read of
//! one of its sub-resources, a read of an alias, a listing that addresses no resource, and a
//! write), the document in force (none at all, another action of this service, exactly the
//! action, every action of the service, an allow scoped to one resource, an explicit deny
//! beside an allow), where the grant comes from (the identity's policies, the resource's own
//! policy) and the principal (an assumed-role session and the account's own published
//! credential).

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::EmulatedService;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{call, create_bot, create_body, error_code, member, text};

/// This service's IAM action prefix: its `arnNamespace`, which is also its `sigv4Name`
/// (`smithy_query(query="service_info")`).
const ACTION_PREFIX: &str = "lex";

/// The Region the suite's credential scopes name, and so the Region the ARNs it builds carry.
const REGION: &str = "us-east-1";

/// The error shape an authorization refusal carries, and the status this service carries it
/// at.
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 400;

/// The access key id the account's own published credential presents, which every other suite
/// signs with: a key neither store holds a record for.
const AMBIENT_KEY_ID: &str = "AKIDEXAMPLE";

/// The access key id of the assumed-role session the rows sign with, the role it is assumed
/// from and the session's own name.
const SESSION_KEY_ID: &str = "ASIAEXAMPLELEXSESS01";
const ROLE: &str = "lex-caller";
const SESSION: &str = "lex-session";

/// The name of the inline policy the role carries.
const POLICY_NAME: &str = "inline";

/// How long the seeded session lasts: an hour, STS's own default.
const SESSION_SECONDS: i32 = 3_600;

/// This service beside the IAM and STS services over ONE shared engine, so the policies and
/// the session a case seeds are the ones those services hold.
fn emulator_with_identity() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    (router, engine)
}

/// Dispatch one request signed with `access_key_id` — what names the principal the decision is
/// taken about — and return its status and parsed JSON body.
async fn call_as(
    router: &MultiServiceRouter,
    access_key_id: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |body| {
        Bytes::from(serde_json::to_vec(&body).expect("serialize the request body"))
    });
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "models-v2-lex.us-east-1.amazonaws.com")
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/\
                 {ACTION_PREFIX}/aws4_request, SignedHeaders=host, Signature=0000"
            ),
        )
        .body(payload)
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = String::from_utf8_lossy(response.body()).into_owned();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&raw).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The ARN of a bot.
fn bot_arn(bot_id: &str) -> String {
    format!(
        "arn:aws:lex:{REGION}:{}:bot/{bot_id}",
        ::emulator_server::emulator_account_id()
    )
}

/// The ARN of one alias of one bot.
fn bot_alias_arn(bot_id: &str, bot_alias_id: &str) -> String {
    format!(
        "arn:aws:lex:{REGION}:{}:bot-alias/{bot_id}/{bot_alias_id}",
        ::emulator_server::emulator_account_id()
    )
}

/// The ARN the account holds the role under — the identity whose policies an assumed-role
/// session's request is judged on, and the spelling a resource policy names the role by.
fn role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/{ROLE}",
        ::emulator_server::emulator_account_id()
    )
}

/// The principal ARN the seeded session speaks for — what its refusals must name.
fn session_arn() -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{ROLE}/{SESSION}",
        ::emulator_server::emulator_account_id()
    )
}

/// Record the role and the assumed-role session [`SESSION_KEY_ID`] speaks for, as
/// `iam:CreateRole` and `sts:AssumeRole` record them. NO policy is attached.
fn given_session(engine: &Arc<engine::InMemoryEngine>) {
    let role_arn = role_arn();
    let iam_store = iam::service_state(&**engine).expect("the IAM store");
    iam_store.lock().roles.insert(
        iam::name_key(ROLE),
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role {
            path: "/".to_string(),
            role_name: ROLE.to_string(),
            role_id: "AROAEXAMPLELEXROLE1".to_string(),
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
                account: ::emulator_server::emulator_account_id().to_string(),
                arn: session_arn(),
            },
            sts::SessionKind::AssumedRole,
            SESSION_SECONDS,
        )
    };
    let store = sts::service_state(&**engine).expect("the STS store");
    store
        .lock()
        .insert(vend.into_session(SESSION_KEY_ID, std::time::SystemTime::now()))
        .expect("the session is recorded");
}

/// Put `document` in force on the role, replacing whatever it carried; `None` takes every
/// policy off it, as `iam:DeleteRolePolicy` does.
fn given_role_policy(engine: &Arc<engine::InMemoryEngine>, document: Option<&Value>) {
    let store = iam::service_state(&**engine).expect("the IAM store");
    let mut store = store.lock();
    store.role_inline_policies.remove(&iam::name_key(ROLE));
    if let Some(document) = document {
        store.role_inline_policies.insert(
            iam::name_key(ROLE),
            BTreeMap::from([(
                iam::name_key(POLICY_NAME),
                iam::InlinePolicy {
                    policy_name: POLICY_NAME.to_string(),
                    policy_document: document.to_string(),
                },
            )]),
        );
    }
}

/// One operation under the gate: its name, the request that addresses it, and the resource of
/// this service that request addresses (`None` for a request that addresses none).
struct Guarded {
    operation: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    resource: Option<String>,
}

/// A spanning set of this service's operations, each with a request the modelled constraints
/// admit — so a refused row is refused by the gate rather than by the request layer, and an
/// allowed row reaches the operation's own answer.
fn guarded(bot_id: &str) -> Vec<Guarded> {
    vec![
        Guarded {
            operation: "DescribeBot",
            method: "GET",
            uri: format!("/bots/{bot_id}"),
            body: None,
            resource: Some(bot_arn(bot_id)),
        },
        Guarded {
            operation: "ListBotLocales",
            method: "POST",
            uri: format!("/bots/{bot_id}/botversions/DRAFT/botlocales"),
            body: Some(json!({})),
            resource: Some(bot_arn(bot_id)),
        },
        Guarded {
            operation: "DescribeBotAlias",
            method: "GET",
            uri: format!(
                "/bots/{bot_id}/botaliases/{alias}",
                alias = state::TEST_BOT_ALIAS_ID
            ),
            body: None,
            resource: Some(bot_alias_arn(bot_id, state::TEST_BOT_ALIAS_ID)),
        },
        Guarded {
            operation: "ListBots",
            method: "POST",
            uri: "/bots".to_string(),
            body: Some(json!({})),
            resource: None,
        },
    ]
}

/// The sentence IAM refuses a request with: who, which action, the resource the request
/// addressed when it addressed one, and which of its rules refused.
fn not_authorized(action: &str, resource: Option<&str>, reason: &str) -> String {
    let clause = resource.map_or_else(String::new, |resource| format!(" on resource: {resource}"));
    format!(
        "User: {} is not authorized to perform: {action}{clause} {reason}",
        session_arn()
    )
}

/// The clause IAM closes the refusal of a request no readable identity-based document allows
/// with.
fn default_deny(action: &str) -> String {
    format!("because no identity-based policy allows the {action} action")
}

/// Assert the answer to `guarded` under `case` is the authorization refusal, carrying the
/// reason clause `reason`.
fn assert_refused(case: &str, under: &Guarded, answer: &(u16, Value), reason: &str) {
    let (status, body) = answer;
    assert_eq!(
        (*status, error_code(body)),
        (ACCESS_DENIED_STATUS, ACCESS_DENIED),
        "case {case:?}/{}: expected HTTP {ACCESS_DENIED_STATUS} {ACCESS_DENIED}, got {status} \
         {body:?}",
        under.operation
    );
    let action = format!("{ACTION_PREFIX}:{}", under.operation);
    assert_eq!(
        text(body, "message"),
        not_authorized(&action, under.resource.as_deref(), reason),
        "case {case:?}/{}: expected IAM's wording, got {body:?}",
        under.operation
    );
}

/// Assert the answer is NOT the authorization refusal: whatever the operation itself answers
/// for the request, it reached the operation.
fn assert_not_refused(case: &str, under: &Guarded, answer: &(u16, Value)) {
    let (status, body) = answer;
    assert_ne!(
        (*status, error_code(body)),
        (ACCESS_DENIED_STATUS, ACCESS_DENIED),
        "case {case:?}/{}: an allowed request must reach the operation, got {status} {body:?}",
        under.operation
    );
}

/// A policy allowing `actions` on `resource`.
fn allow(actions: Value, resource: Value) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": resource }],
    })
}

#[tokio::test]
async fn a_request_is_served_only_where_a_policy_allows_the_action_on_the_resource() {
    let (router, engine) = emulator_with_identity();
    given_session(&engine);
    // The bot is created by the account's own published credential, which the gate does not
    // bound — the position AWS account root credentials are in.
    let bot_id = create_bot(&router, &create_body("AuthorizedBot", 300, json!({}))).await;
    let bot = bot_arn(&bot_id);
    let alias = bot_alias_arn(&bot_id, state::TEST_BOT_ALIAS_ID);
    let under = guarded(&bot_id);

    // (case, the document in force on the role, which operations it allows)
    let rows: Vec<(&str, Option<Value>, Vec<&str>)> = vec![
        ("no policy at all", None, vec![]),
        (
            "an allow of another action of this service",
            Some(allow(json!("lex:DeleteBot"), json!("*"))),
            vec![],
        ),
        (
            "an allow of another service's actions",
            Some(allow(json!("s3:*"), json!("*"))),
            vec![],
        ),
        (
            "an allow of exactly one action on every resource",
            Some(allow(json!("lex:DescribeBot"), json!("*"))),
            vec!["DescribeBot"],
        ),
        (
            "an allow of every action of this service",
            Some(allow(json!("lex:*"), json!("*"))),
            vec!["DescribeBot", "ListBotLocales", "DescribeBotAlias", "ListBots"],
        ),
        (
            // Scoped to the BOT, so the call that addresses the ALIAS is outside it; the
            // listing addresses no resource, so what decides it is that the document allows
            // the action at all.
            "an allow of every action scoped to the bot",
            Some(allow(json!("lex:*"), json!(bot.clone()))),
            vec!["DescribeBot", "ListBotLocales", "ListBots"],
        ),
        (
            "an allow of every action scoped to the alias",
            Some(allow(json!("lex:*"), json!(alias.clone()))),
            vec!["DescribeBotAlias", "ListBots"],
        ),
    ];

    for (case, document, allowed) in &rows {
        given_role_policy(&engine, document.as_ref());
        for guarded in &under {
            let answer = call_as(
                &router,
                SESSION_KEY_ID,
                guarded.method,
                &guarded.uri,
                guarded.body.clone(),
            )
            .await;
            if allowed.contains(&guarded.operation) {
                assert_not_refused(case, guarded, &answer);
            } else {
                let action = format!("{ACTION_PREFIX}:{}", guarded.operation);
                assert_refused(case, guarded, &answer, &default_deny(&action));
            }
            // The account's own published credential reaches every operation whatever the
            // role's documents say: it is not a principal the IAM store holds policies for.
            let ambient = call_as(
                &router,
                AMBIENT_KEY_ID,
                guarded.method,
                &guarded.uri,
                guarded.body.clone(),
            )
            .await;
            assert_not_refused("the account's own credential", guarded, &ambient);
        }
    }

    // An explicit `Deny` wins over an `Allow` of everything, and names the document it is in.
    given_role_policy(
        &engine,
        Some(&json!({
            "Version": "2012-10-17",
            "Statement": [
                { "Effect": "Allow", "Action": "lex:*", "Resource": "*" },
                { "Effect": "Deny", "Action": "lex:DescribeBot", "Resource": bot },
            ],
        })),
    );
    for guarded in &under {
        let answer = call_as(
            &router,
            SESSION_KEY_ID,
            guarded.method,
            &guarded.uri,
            guarded.body.clone(),
        )
        .await;
        if guarded.operation == "DescribeBot" {
            assert_refused(
                "an explicit deny beside an allow of everything",
                guarded,
                &answer,
                "with an explicit deny in an identity-based policy",
            );
        } else {
            assert_not_refused("an explicit deny of another action", guarded, &answer);
        }
    }
}

#[tokio::test]
async fn the_resources_own_policy_grants_the_principal_it_names_and_nothing_else() {
    let (router, engine) = emulator_with_identity();
    given_session(&engine);
    let bot_id = create_bot(&router, &create_body("PolicyGrantedBot", 300, json!({}))).await;
    let bot = bot_arn(&bot_id);
    let under = guarded(&bot_id);
    let describe_bot = under
        .iter()
        .find(|guarded| guarded.operation == "DescribeBot")
        .expect("the read of a bot is one of the guarded operations");
    let list_locales = under
        .iter()
        .find(|guarded| guarded.operation == "ListBotLocales")
        .expect("the read of a bot's locales is one of them too");

    // With no policy anywhere the session is denied.
    let refused = call_as(&router, SESSION_KEY_ID, describe_bot.method, &describe_bot.uri, None)
        .await;
    assert_refused(
        "a fresh bot carrying no policy",
        describe_bot,
        &refused,
        &default_deny(&format!("{ACTION_PREFIX}:DescribeBot")),
    );

    // A statement of the BOT's own policy, written by this service's own operation, granting
    // the role one action: that action is served and every other one is still denied.
    let statement = |statement_id: &str, action: &str| {
        json!({
            "statementId": statement_id,
            "effect": "Allow",
            "principal": [{ "arn": role_arn() }],
            "action": [action],
        })
    };
    let statements_uri = format!(
        "/policy/{}/statements",
        ::percent_encoding::utf8_percent_encode(&bot, ::percent_encoding::NON_ALPHANUMERIC)
    );
    for (statement_id, action) in [
        ("readBot", "lex:DescribeBot"),
        ("readLocales", "lex:ListBotLocales"),
    ] {
        let (status, body) = call(
            &router,
            "POST",
            &statements_uri,
            Some(statement(statement_id, action)),
        )
        .await;
        assert_eq!(
            status, 200,
            "the grant of {action} must be recorded, got {status} {body:?}"
        );
    }
    for guarded in &under {
        let answer = call_as(
            &router,
            SESSION_KEY_ID,
            guarded.method,
            &guarded.uri,
            guarded.body.clone(),
        )
        .await;
        if guarded.operation == "DescribeBot" || guarded.operation == "ListBotLocales" {
            assert_not_refused("a resource policy granting the role", guarded, &answer);
        } else {
            let action = format!("{ACTION_PREFIX}:{}", guarded.operation);
            assert_refused(
                "an action the resource policy does not grant",
                guarded,
                &answer,
                &default_deny(&action),
            );
        }
    }

    // Deleting one statement denies ONLY the grant it carried.
    let (status, body) = call(
        &router,
        "DELETE",
        &format!("{statements_uri}/readBot"),
        None,
    )
    .await;
    assert_eq!(
        status, 204,
        "the grant must be removable, got {status} {body:?}"
    );
    let after = call_as(&router, SESSION_KEY_ID, describe_bot.method, &describe_bot.uri, None).await;
    assert_refused(
        "the removed grant",
        describe_bot,
        &after,
        &default_deny(&format!("{ACTION_PREFIX}:DescribeBot")),
    );
    let kept = call_as(
        &router,
        SESSION_KEY_ID,
        list_locales.method,
        &list_locales.uri,
        list_locales.body.clone(),
    )
    .await;
    assert_not_refused("the grant that was not removed", list_locales, &kept);

    // An explicit `Deny` in the resource's own policy wins over the grant beside it.
    let (status, body) = call(
        &router,
        "POST",
        &statements_uri,
        Some(json!({
            "statementId": "denyLocales",
            "effect": "Deny",
            "principal": [{ "arn": role_arn() }],
            "action": ["lex:ListBotLocales"],
        })),
    )
    .await;
    assert_eq!(status, 200, "the deny must be recorded, got {status} {body:?}");
    let denied = call_as(
        &router,
        SESSION_KEY_ID,
        list_locales.method,
        &list_locales.uri,
        list_locales.body.clone(),
    )
    .await;
    assert_refused(
        "an explicit deny in the resource's own policy",
        list_locales,
        &denied,
        "with an explicit deny in a resource-based policy",
    );
}

#[tokio::test]
async fn a_refused_write_changes_nothing() {
    let (router, engine) = emulator_with_identity();
    given_session(&engine);
    let bot_id = create_bot(
        &router,
        &create_body(
            "RefusedWriteBot",
            300,
            json!({ "botTags": { "env": "test" } }),
        ),
    )
    .await;
    let bot = bot_arn(&bot_id);
    let tags_uri = format!(
        "/tags/{}",
        ::percent_encoding::utf8_percent_encode(&bot, ::percent_encoding::NON_ALPHANUMERIC)
    );

    // The session holds no grant, so the write is refused before the handler runs.
    let (status, body) = call_as(
        &router,
        SESSION_KEY_ID,
        "POST",
        &tags_uri,
        Some(json!({ "tags": { "env": "prod", "owner": "intruder" } })),
    )
    .await;
    assert_eq!(
        (status, error_code(&body)),
        (ACCESS_DENIED_STATUS, ACCESS_DENIED),
        "the unauthorized write must be refused, got {status} {body:?}"
    );

    // And nothing it carried was recorded: the tags are the ones the create supplied.
    let (status, read) = call(&router, "GET", &tags_uri, None).await;
    assert_eq!(
        (status, member(&read, "tags")),
        (200, json!({ "env": "test" })),
        "a refused write must leave the resource as it was, got {status} {read:?}"
    );
}
