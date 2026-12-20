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
//!
//! An operation whose own work performs a SECOND action of this service is authorized for both
//! of them, and either one withheld refuses the call before anything is mutated: deleting a bot
//! or an alias of one removes the resource policy attached to it, so such a delete asks for
//! `lex:DeleteResourcePolicy` beside its own action.

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::EmulatedService;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_aliases::create_alias;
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

/// Which resource of a bot a row attaches the policy to — the two kinds a Lex V2 resource
/// policy can be attached to (`crate::state::PolicyResource`).
#[derive(Clone, Copy, Debug)]
enum PolicyOn {
    Bot,
    Alias,
}

/// Which delete a row releases the policy with: the delete of the resource it is attached
/// to, or the delete of the BOT that resource hangs off.
#[derive(Clone, Copy, Debug)]
enum ReleasedBy {
    TheBotsDelete,
    TheAliasesDelete,
}

/// RULE: a resource-based policy is attached to ONE resource, so the delete of that resource
/// releases it — a grant it carried decides nothing about a later request addressing the same
/// identifier, and the record is not left for a delete of the policy that can no longer be
/// addressed.
#[tokio::test]
async fn a_resource_policy_does_not_outlive_the_resource_it_is_attached_to() {
    // The rows span which resource carries the policy and which delete releases it: the
    // resource's own, and (for an alias) the delete of the bot the alias hangs off.
    let rows = [
        (
            "the bot's own policy, released by the bot's delete",
            PolicyOn::Bot,
            ReleasedBy::TheBotsDelete,
        ),
        (
            "an alias's policy, released by the alias's delete",
            PolicyOn::Alias,
            ReleasedBy::TheAliasesDelete,
        ),
        (
            "an alias's policy, released by its bot's delete",
            PolicyOn::Alias,
            ReleasedBy::TheBotsDelete,
        ),
    ];

    let (router, engine) = emulator_with_identity();
    given_session(&engine);
    for (index, (case, policy_on, released_by)) in rows.into_iter().enumerate() {
        // One bot per row, each with an alias of its own: a bot name is unique in the
        // account, so each row names its own.
        let bot_id = create_bot(
            &router,
            &create_body(&format!("PolicyReleaseBot{index}"), 300, json!({})),
        )
        .await;
        let (status, created) = crate::bot_aliases::create_alias(
            &router,
            &bot_id,
            json!({ "botAliasName": "Prod" }),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {case:?}: the alias must be created, got {status} {created:?}"
        );
        let bot_alias_id = text(&created, "botAliasId");

        // The read the row's grant is about, addressed at the resource the policy is
        // attached to.
        let under = match policy_on {
            PolicyOn::Bot => Guarded {
                operation: "DescribeBot",
                method: "GET",
                uri: format!("/bots/{bot_id}"),
                body: None,
                resource: Some(bot_arn(&bot_id)),
            },
            PolicyOn::Alias => Guarded {
                operation: "DescribeBotAlias",
                method: "GET",
                uri: format!("/bots/{bot_id}/botaliases/{bot_alias_id}"),
                body: None,
                resource: Some(bot_alias_arn(&bot_id, &bot_alias_id)),
            },
        };
        let resource = under
            .resource
            .clone()
            .expect("every row addresses a resource of this service");
        let action = format!("{ACTION_PREFIX}:{}", under.operation);

        // The resource's own policy, written by this service's own operation, grants the
        // session the one action the row reads with.
        let statements_uri = format!(
            "/policy/{}/statements",
            ::percent_encoding::utf8_percent_encode(
                &resource,
                ::percent_encoding::NON_ALPHANUMERIC
            )
        );
        let (status, body) = call(
            &router,
            "POST",
            &statements_uri,
            Some(json!({
                "statementId": "readTheResource",
                "effect": "Allow",
                "principal": [{ "arn": role_arn() }],
                "action": [action.clone()],
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the grant must be recorded, got {status} {body:?}"
        );
        let granted = call_as(&router, SESSION_KEY_ID, under.method, &under.uri, None).await;
        assert_not_refused(case, &under, &granted);

        // The delete that releases the policy: the resource it is attached to goes.
        let (status, body) = match released_by {
            ReleasedBy::TheBotsDelete => {
                call(&router, "DELETE", &format!("/bots/{bot_id}"), None).await
            }
            ReleasedBy::TheAliasesDelete => {
                call(
                    &router,
                    "DELETE",
                    &format!("/bots/{bot_id}/botaliases/{bot_alias_id}"),
                    None,
                )
                .await
            }
        };
        assert!(
            (200..300).contains(&status),
            "case {case:?}: the delete must be served, got {status} {body:?}"
        );

        // The grant went with the resource: the session is back to IAM's default deny for
        // the same request, rather than being carried by a policy nothing holds a resource
        // for any more.
        let after = call_as(&router, SESSION_KEY_ID, under.method, &under.uri, None).await;
        assert_refused(case, &under, &after, &default_deny(&action));
    }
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

// ---------------------------------------------------------------------------
// The SECOND action an operation's own work performs
// ---------------------------------------------------------------------------

/// The action a delete of a resource that can carry a resource policy asks for BESIDE its own:
/// removing that policy is the work `lex:DeleteResourcePolicy` is the permission for.
const DELETE_RESOURCE_POLICY_ACTION: &str = "lex:DeleteResourcePolicy";

/// Which of the actions a delete asks for a refusal names.
#[derive(Debug, Clone, Copy)]
enum Asked {
    /// The operation's own action, `lex:<OperationName>`.
    Own,
    /// The action of the resource-policy removal the delete also performs.
    ResourcePolicy,
}

/// What the gate answers one delete under the document a row puts in force.
#[derive(Debug, Clone, Copy)]
enum Expected {
    /// Every action the call asks for is allowed, so it reaches the operation.
    Served,
    /// It is refused, naming `asked` with IAM's explicit-deny clause where `explicit_deny`
    /// says so and its default-deny clause otherwise.
    Refused { asked: Asked, explicit_deny: bool },
}

/// One row of the second-action table: the case, the document in force on the role as a
/// function of the delete's own action, and what the gate answers.
type SecondActionRow = (&'static str, fn(&str) -> Option<Value>, Expected);

/// One delete of a resource that can carry a resource policy, as the gate sees it.
struct Deletion {
    /// The operation the request names, and so the operation's own action.
    operation: &'static str,
    /// The request that performs the delete, and the read that says whether the resource is
    /// still there — one URI under two methods.
    uri: String,
    /// The ARN the request addresses, which a refusal names.
    resource: String,
    /// That resource as the store holds its policy under.
    policy_resource: state::PolicyResource,
}

/// The URI one resource's policy is addressed at: `/policy/{resourceArn}`, whose label IS the
/// ARN of the bot or alias the policy is attached to.
fn policy_uri(resource_arn: &str) -> String {
    format!(
        "/policy/{}",
        ::percent_encoding::utf8_percent_encode(resource_arn, ::percent_encoding::NON_ALPHANUMERIC)
    )
}

/// Create the resource a row deletes — a bot, or an alias of a fresh bot — attach a resource
/// policy to it, and answer the delete that addresses it.
///
/// The document attached grants a SERVICE principal a runtime action, so it decides nothing
/// about the session the rows sign as; what it is there for is that the delete has a policy to
/// remove.
async fn given_deletion(router: &MultiServiceRouter, bot_name: &str, of_alias: bool) -> Deletion {
    let bot_id = create_bot(router, &create_body(bot_name, 300, json!({}))).await;
    let deletion = if of_alias {
        let (status, alias) =
            create_alias(router, &bot_id, json!({ "botAliasName": "Prod" })).await;
        assert_eq!(
            status, 202,
            "the alias to delete must be created, got {status} {alias:?}"
        );
        let bot_alias_id = text(&alias, "botAliasId");
        Deletion {
            operation: "DeleteBotAlias",
            uri: format!("/bots/{bot_id}/botaliases/{bot_alias_id}"),
            resource: bot_alias_arn(&bot_id, &bot_alias_id),
            policy_resource: state::PolicyResource::BotAlias {
                bot_id: bot_id.clone(),
                bot_alias_id,
            },
        }
    } else {
        Deletion {
            operation: "DeleteBot",
            uri: format!("/bots/{bot_id}"),
            resource: bot_arn(&bot_id),
            policy_resource: state::PolicyResource::Bot {
                bot_id: bot_id.clone(),
            },
        }
    };
    let (status, attached) = call(
        router,
        "POST",
        &policy_uri(&deletion.resource),
        Some(json!({
            "policy": json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Sid": "RuntimeAccess",
                    "Effect": "Allow",
                    "Principal": { "Service": "lambda.amazonaws.com" },
                    "Action": "lex:RecognizeText",
                }],
            })
            .to_string(),
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "the policy the delete removes must be attached, got {status} {attached:?}"
    );
    deletion
}

/// Whether the store still holds a resource policy for `resource`: what tells a policy the
/// delete removed from one it left standing.
fn holds_policy(engine: &Arc<engine::InMemoryEngine>, resource: &state::PolicyResource) -> bool {
    let store = state::service_state(&**engine).expect("the Lex Models V2 store");
    let held = store.lock().resource_policy(resource).is_some();
    held
}

/// RULE: an operation whose own work performs a SECOND action of this service is authorized for
/// both, and either one withheld refuses the call before anything is mutated — deleting a bot
/// or an alias of one removes the resource policy attached to it, which is the work
/// `lex:DeleteResourcePolicy` is the permission for.
///
/// The rows span the document in force (none, the delete's own action alone, the
/// resource-policy action alone, both, every action of this service, and both beside an
/// explicit deny of the second) and the resource deleted (a bot and an alias of one, the two
/// resources of this service a resource policy attaches to). A served delete removes the
/// policy with the resource; a refused one leaves both exactly as they were.
#[tokio::test]
async fn a_delete_is_authorized_for_the_resource_policy_action_its_own_work_performs() {
    let (router, engine) = emulator_with_identity();
    given_session(&engine);

    // (case, the document in force on the role as a function of the delete's own action, what
    // the gate answers)
    let rows: Vec<SecondActionRow> = vec![
        (
            "no policy at all",
            |_| None,
            Expected::Refused {
                asked: Asked::Own,
                explicit_deny: false,
            },
        ),
        (
            "the delete's own action alone",
            |own| Some(allow(json!([own]), json!("*"))),
            Expected::Refused {
                asked: Asked::ResourcePolicy,
                explicit_deny: false,
            },
        ),
        (
            "the resource-policy action alone",
            |_| Some(allow(json!([DELETE_RESOURCE_POLICY_ACTION]), json!("*"))),
            Expected::Refused {
                asked: Asked::Own,
                explicit_deny: false,
            },
        ),
        (
            "both actions",
            |own| Some(allow(json!([own, DELETE_RESOURCE_POLICY_ACTION]), json!("*"))),
            Expected::Served,
        ),
        (
            "every action of this service",
            |_| Some(allow(json!("lex:*"), json!("*"))),
            Expected::Served,
        ),
        (
            "both actions beside an explicit deny of the resource-policy one",
            |own| {
                Some(json!({
                    "Version": "2012-10-17",
                    "Statement": [
                        {
                            "Effect": "Allow",
                            "Action": [own, DELETE_RESOURCE_POLICY_ACTION],
                            "Resource": "*",
                        },
                        {
                            "Effect": "Deny",
                            "Action": DELETE_RESOURCE_POLICY_ACTION,
                            "Resource": "*",
                        },
                    ],
                }))
            },
            Expected::Refused {
                asked: Asked::ResourcePolicy,
                explicit_deny: true,
            },
        ),
    ];

    for (index, (case, document, expected)) in rows.iter().enumerate() {
        for of_alias in [false, true] {
            let kind = if of_alias { "Alias" } else { "Bot" };
            let deletion =
                given_deletion(&router, &format!("GateDelete{index}{kind}"), of_alias).await;
            let own = format!("{ACTION_PREFIX}:{}", deletion.operation);
            given_role_policy(&engine, document(&own).as_ref());

            let (status, answered) =
                call_as(&router, SESSION_KEY_ID, "DELETE", &deletion.uri, None).await;
            let (read_status, read) = call(&router, "GET", &deletion.uri, None).await;
            let held = holds_policy(&engine, &deletion.policy_resource);
            match expected {
                Expected::Served => {
                    assert_eq!(
                        status, 202,
                        "case {case:?}/{}: a delete allowed both its actions must be served, \
                         got {status} {answered:?}",
                        deletion.operation
                    );
                    assert_ne!(
                        read_status, 200,
                        "case {case:?}/{}: the deleted resource must be gone, got {read_status} \
                         {read:?}",
                        deletion.operation
                    );
                    assert!(
                        !held,
                        "case {case:?}/{}: the policy attached to {} must go with it",
                        deletion.operation, deletion.resource
                    );
                }
                Expected::Refused {
                    asked,
                    explicit_deny,
                } => {
                    let action = match asked {
                        Asked::Own => own.clone(),
                        Asked::ResourcePolicy => DELETE_RESOURCE_POLICY_ACTION.to_string(),
                    };
                    let reason = if *explicit_deny {
                        "with an explicit deny in an identity-based policy".to_string()
                    } else {
                        default_deny(&action)
                    };
                    assert_eq!(
                        (status, error_code(&answered)),
                        (ACCESS_DENIED_STATUS, ACCESS_DENIED),
                        "case {case:?}/{}: expected HTTP {ACCESS_DENIED_STATUS} \
                         {ACCESS_DENIED}, got {status} {answered:?}",
                        deletion.operation
                    );
                    assert_eq!(
                        text(&answered, "message"),
                        not_authorized(&action, Some(&deletion.resource), &reason),
                        "case {case:?}/{}: expected the refusal to name {action}, got \
                         {answered:?}",
                        deletion.operation
                    );
                    assert_eq!(
                        read_status, 200,
                        "case {case:?}/{}: a refused delete must leave the resource standing, \
                         got {read_status} {read:?}",
                        deletion.operation
                    );
                    assert!(
                        held,
                        "case {case:?}/{}: a refused delete must leave the policy attached to \
                         {} standing",
                        deletion.operation, deletion.resource
                    );
                }
            }
        }
    }
}

/// The actions the automated chatbot designer asks for BESIDE `lex:StartBotRecommendation`: it
/// proposes the intents, slots and slot types of the locale it is started for and writes them
/// into that locale, which is the create and the delete of each of those three resources.
const DESIGNER_ACTIONS: &[&str] = &[
    "lex:CreateIntent",
    "lex:DeleteIntent",
    "lex:CreateSlot",
    "lex:DeleteSlot",
    "lex:CreateSlotType",
    "lex:DeleteSlotType",
];

/// RULE (the same one, over an operation whose further work is not a delete): starting a bot
/// recommendation asks for every action the designer performs beside
/// `lex:StartBotRecommendation` itself, and ANY one of them withheld refuses the call naming
/// that action.
///
/// The rows span which action is withheld — each of the designer's six in turn — beside the
/// grant of all of them, which reaches the operation and is answered by the operation itself.
#[tokio::test]
async fn starting_a_recommendation_needs_every_action_the_designer_performs() {
    let (router, engine) = emulator_with_identity();
    given_session(&engine);
    // A bot holding no locale: a grant of every action reaches the operation, which refuses the
    // request on its own locale precondition rather than on authorization — which is what tells
    // "the gate let it through" from "the gate refused it".
    let bot_id = create_bot(&router, &create_body("DesignerGateBot", 300, json!({}))).await;
    let bot = bot_arn(&bot_id);
    let start = format!(
        "/bots/{bot_id}/botversions/DRAFT/botlocales/{}/botrecommendations",
        state::BOT_RECOMMENDATION_LOCALE_IDS[0]
    );
    let body = json!({
        "transcriptSourceSetting": {
            "s3BucketTranscriptSource": {
                "s3BucketName": "designer-gate-transcripts",
                "transcriptFormat": state::TRANSCRIPT_FORMATS[0],
            },
        },
    });
    let own = format!("{ACTION_PREFIX}:StartBotRecommendation");
    let granted: Vec<Value> = std::iter::once(json!(own))
        .chain(DESIGNER_ACTIONS.iter().map(|action| json!(action)))
        .collect();

    // Every action the designer asks for, withheld one at a time.
    for withheld in DESIGNER_ACTIONS {
        let allowed: Vec<Value> = granted
            .iter()
            .filter(|action| action.as_str() != Some(*withheld))
            .cloned()
            .collect();
        given_role_policy(&engine, Some(&allow(Value::Array(allowed), json!(bot))));
        let (status, refused) =
            call_as(&router, SESSION_KEY_ID, "PUT", &start, Some(body.clone())).await;
        assert_eq!(
            (status, error_code(&refused)),
            (ACCESS_DENIED_STATUS, ACCESS_DENIED),
            "case {withheld:?} withheld: expected HTTP {ACCESS_DENIED_STATUS} {ACCESS_DENIED}, \
             got {status} {refused:?}"
        );
        assert_eq!(
            text(&refused, "message"),
            not_authorized(withheld, Some(&bot), &default_deny(withheld)),
            "case {withheld:?} withheld: expected the refusal to name it, got {refused:?}"
        );
    }

    // With every one of them granted the call reaches the operation, which answers the locale
    // precondition a bot holding no locale fails.
    given_role_policy(
        &engine,
        Some(&allow(Value::Array(granted.clone()), json!(bot))),
    );
    let (status, answered) =
        call_as(&router, SESSION_KEY_ID, "PUT", &start, Some(body.clone())).await;
    assert_ne!(
        (status, error_code(&answered)),
        (ACCESS_DENIED_STATUS, ACCESS_DENIED),
        "a session granted every action the call asks for must reach the operation, got \
         {status} {answered:?}"
    );
}
