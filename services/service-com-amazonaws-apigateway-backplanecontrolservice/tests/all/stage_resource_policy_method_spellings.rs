// SPDX-License-Identifier: CC0-1.0

//! How the api's own `policy` names the method it decides, when a Lambda `REQUEST` authorizer
//! decides the same call.
//!
//! THE RULE UNDER TEST: **a statement of the api's resource policy decides a request by the
//! METHOD it names, whichever way that statement SPELLS the method — a full
//! `arn:aws:execute-api:{region}:{account}:{api-id}/{stage}/{verb}/{path}`, the same ARN with
//! IAM's `*` standing for a field of it, or the `execute-api:/{stage}/{verb}/{path}` shorthand —
//! and that decision is taken together with the method's `Authorizer`: an explicit `Deny`
//! matching the invoked method refuses the call with the resource-based sentence naming that
//! method, ahead of the authorizer's own verdict, while a document that allows the method or
//! says nothing about it leaves the call to the authorizer's returned policy. With
//! `authorizerResultTtlInSeconds` of 0 nothing is held, so each call is decided by its own
//! invocation and a cell answers the same way every time it is called.**
//!
//! `RestApi$policy` is "a stringified JSON policy document that applies to this RestApi
//! regardless of the caller and Method configuration"; API Gateway's own resource-policy
//! examples write a statement's `Resource` both as a method ARN with `*` in it and in the
//! `execute-api:/{stage}/{verb}/{path}` shorthand, so WHICH methods a statement covers is a
//! question about the spelling and not about any one document.
//!
//! The rows span that spelling — an ARN whose stage field is `*`, the shorthand, and a method
//! the document names in neither — crossed with what the authorizer's returned policy says about
//! the caller, and each refusal's own SENTENCE, which is what says WHICH gate refused. The
//! neighbouring `stage_resource_policy_with_a_lambda_authorizer` suite spans the same matrix with
//! every statement written as a full method ARN; this one varies how the method is named.
//!
//! Why it matters: a document that covers a method only through a wildcard or the shorthand must
//! still decide it — otherwise a `Deny` written the way AWS's own examples write it refuses
//! nothing, and an `Allow` written that way is not the grant its author wrote.

use bytes::Bytes;
use serde_json::{json, Value};

use crate::proxy_event_call_facts::{
    apigw, created_function, emulator, grant, invocation_uri, invoke, member, resource,
    root_resource, Answered, ECHO_HANDLER, REGION, STAGE,
};

/// The function the authorizer names.
const FUNCTION: &str = "spelled-policy-authorizer";

/// The header the authorizer declares as its identity source, and the two values the rows
/// present in it: the function returns an `Allow` for the first and a `Deny` for the second.
const IDENTITY_HEADER: &str = "x-verdict";
const ALLOWING_TOKEN: &str = "allow";
const DENYING_TOKEN: &str = "deny";

/// The paths the document decides, each named by a statement written a different way: the first
/// two by a method ARN whose STAGE field is `*`, the next two by the `execute-api:` shorthand,
/// and the last by no statement at all.
const WILDCARD_ALLOWED_PATH: &str = "listed";
const WILDCARD_DENIED_PATH: &str = "barred";
const SHORTHAND_ALLOWED_PATH: &str = "shortlisted";
const SHORTHAND_DENIED_PATH: &str = "shortbarred";
const UNLISTED_PATH: &str = "unlisted";

/// Every path the api serves, which is what the setup builds a `CUSTOM` method for.
const PATHS: &[&str] = &[
    WILDCARD_ALLOWED_PATH,
    WILDCARD_DENIED_PATH,
    SHORTHAND_ALLOWED_PATH,
    SHORTHAND_DENIED_PATH,
    UNLISTED_PATH,
];

/// The body the `MOCK` integration behind each method answers an admitted call with, so what
/// proves a call reached the integration is the integration's own rendered body.
const ADMITTED_BODY: &str = r#"{"cell":"served"}"#;

/// The status API Gateway refuses a call neither gate admits at.
const REFUSED_STATUS: u16 = 403;

/// The sentence a call the AUTHORIZER's returned policy denies is refused with: the fixed text
/// of an explicit deny in a policy of the identity-based class that document belongs to, with
/// nothing of the request in it.
const AUTHORIZER_DENY: &str = "User is not authorized to access this resource with an explicit \
                               deny in an identity-based policy";

/// What a refusal the DOCUMENT decided states, up to the action: the principal a method that
/// authenticates nobody speaks for, and the action a resource policy is written about. The
/// method's own ARN and the clause naming the class of document follow it.
const DOCUMENT_DENY_PREFIX: &str =
    "User: anonymous is not authorized to perform: execute-api:Invoke on resource: ";

/// The clause such a refusal closes with, which is what tells it from the authorizer's.
const DOCUMENT_DENY_CLAUSE: &str = "with an explicit deny in a resource-based policy";

/// The authorizer's function: it returns an `Allow` or a `Deny` for the method the event names,
/// chosen by the identity source it was handed, so one function serves every cell and the
/// resource it names is the event's own `methodArn`. The identity is read without case, as an
/// HTTP field name compares.
const AUTHORIZER_SOURCE: &str = r#"
def lambda_handler(event, context):
    presented = ""
    for name, value in (event.get("headers") or {}).items():
        if name.lower() == "x-verdict" and value:
            presented = value
    effect = "Allow" if presented == "allow" else "Deny"
    return {
        "principalId": "cell-caller",
        "policyDocument": {
            "Version": "2012-10-17",
            "Statement": [
                {
                    "Action": "execute-api:Invoke",
                    "Effect": effect,
                    "Resource": event["methodArn"],
                }
            ],
        },
    }
"#;

/// Which gate decided a cell, which is what its answer says.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Decided {
    /// Both gates admitted the call, so the method's integration answered it.
    Integration,
    /// The document's explicit deny refused it, naming the action and the method.
    Document,
    /// The authorizer's returned policy refused it.
    Authorizer,
}

/// One cell: the path the client calls (which is what the document's statements decide, and how
/// they spell it) and the identity it presents (which is what the authorizer decides).
struct Cell {
    case: &'static str,
    path: &'static str,
    token: &'static str,
    status: u16,
    decided: Decided,
}

const CELLS: &[Cell] = &[
    Cell {
        case: "a wildcard-stage ARN allows the method and the authorizer allows the caller",
        path: WILDCARD_ALLOWED_PATH,
        token: ALLOWING_TOKEN,
        status: 200,
        decided: Decided::Integration,
    },
    Cell {
        case: "a wildcard-stage ARN allows the method and the authorizer denies the caller",
        path: WILDCARD_ALLOWED_PATH,
        token: DENYING_TOKEN,
        status: REFUSED_STATUS,
        decided: Decided::Authorizer,
    },
    Cell {
        case: "a wildcard-stage ARN denies the method and the authorizer allows the caller",
        path: WILDCARD_DENIED_PATH,
        token: ALLOWING_TOKEN,
        status: REFUSED_STATUS,
        decided: Decided::Document,
    },
    Cell {
        case: "a wildcard-stage ARN denies the method and the authorizer denies the caller too",
        path: WILDCARD_DENIED_PATH,
        token: DENYING_TOKEN,
        status: REFUSED_STATUS,
        decided: Decided::Document,
    },
    Cell {
        case: "the shorthand allows the method and the authorizer allows the caller",
        path: SHORTHAND_ALLOWED_PATH,
        token: ALLOWING_TOKEN,
        status: 200,
        decided: Decided::Integration,
    },
    Cell {
        case: "the shorthand allows the method and the authorizer denies the caller",
        path: SHORTHAND_ALLOWED_PATH,
        token: DENYING_TOKEN,
        status: REFUSED_STATUS,
        decided: Decided::Authorizer,
    },
    Cell {
        case: "the shorthand denies the method and the authorizer allows the caller",
        path: SHORTHAND_DENIED_PATH,
        token: ALLOWING_TOKEN,
        status: REFUSED_STATUS,
        decided: Decided::Document,
    },
    Cell {
        case: "the document names the method nowhere and the authorizer allows the caller",
        path: UNLISTED_PATH,
        token: ALLOWING_TOKEN,
        status: 200,
        decided: Decided::Integration,
    },
    Cell {
        case: "the document names the method nowhere and the authorizer denies the caller",
        path: UNLISTED_PATH,
        token: DENYING_TOKEN,
        status: REFUSED_STATUS,
        decided: Decided::Authorizer,
    },
];

/// The document the api carries: two statements naming a method by an ARN whose stage field is
/// `*`, two naming one in the `execute-api:/{stage}/{verb}/{path}` shorthand, and no statement
/// at all about the last path the api serves.
fn resource_policy(api: &str) -> String {
    let statement = |effect: &str, resource: String| {
        json!({
            "Effect": effect,
            "Principal": "*",
            "Action": "execute-api:Invoke",
            "Resource": resource,
        })
    };
    json!({
        "Version": "2012-10-17",
        "Statement": [
            statement("Allow", any_stage_arn(api, WILDCARD_ALLOWED_PATH)),
            statement("Deny", any_stage_arn(api, WILDCARD_DENIED_PATH)),
            statement("Allow", shorthand(SHORTHAND_ALLOWED_PATH)),
            statement("Deny", shorthand(SHORTHAND_DENIED_PATH)),
        ],
    })
    .to_string()
}

/// The `GET` method of `path` named by an ARN whose STAGE field is IAM's `*`, which is how API
/// Gateway's own resource-policy examples name a method of every stage of an api.
fn any_stage_arn(api: &str, path: &str) -> String {
    format!(
        "arn:aws:execute-api:{REGION}:{account}:{api}/*/GET/{path}",
        account = engine::emulator_account_id(),
    )
}

/// The same method named in the `execute-api:/{stage}/{verb}/{path}` shorthand.
fn shorthand(path: &str) -> String {
    format!("execute-api:/{STAGE}/GET/{path}")
}

/// The ARN of the `GET` method of `path` under the deployed stage as a REFUSAL reports it: the
/// `execute-api` endpoint publishes all but the last four digits of the account masked.
fn reported_method_arn(api: &str, path: &str) -> String {
    let account = engine::emulator_account_id();
    let unmasked = account.len().saturating_sub(4);
    let masked: String = account
        .char_indices()
        .map(|(index, digit)| if index < unmasked { '*' } else { digit })
        .collect();
    format!("arn:aws:execute-api:{REGION}:{masked}:{api}/{STAGE}/GET/{path}")
}

/// The message `answered` states, whichever member of the two an API Gateway body names it by.
fn stated(answered: &Answered) -> String {
    let body: Value = serde_json::from_slice(&answered.body).unwrap_or(Value::Null);
    ["Message", "message"]
        .iter()
        .find_map(|name| body.get(*name).and_then(Value::as_str))
        .unwrap_or_default()
        .to_string()
}

/// What `answered` has to be for `cell`.
fn assert_cell(case: &str, cell: &Cell, api: &str, answered: &Answered) {
    assert_eq!(
        answered.status,
        cell.status,
        "case {case:?}: expected HTTP {}, got {} with {:?}",
        cell.status,
        answered.status,
        answered.text()
    );
    let message = stated(answered);
    match cell.decided {
        Decided::Integration => assert_eq!(
            answered.text(),
            ADMITTED_BODY,
            "case {case:?}: expected the integration's own body {ADMITTED_BODY:?}, got {:?}",
            answered.text()
        ),
        Decided::Authorizer => assert_eq!(
            message, AUTHORIZER_DENY,
            "case {case:?}: expected the authorizer's own refusal {AUTHORIZER_DENY:?}, got {:?}",
            answered.text()
        ),
        Decided::Document => {
            let expected = format!(
                "{DOCUMENT_DENY_PREFIX}{} {DOCUMENT_DENY_CLAUSE}",
                reported_method_arn(api, cell.path)
            );
            assert_eq!(
                message, expected,
                "case {case:?}: expected the document's own refusal {expected:?}, got {:?}",
                answered.text()
            );
        }
    }
}

/// RULE: however a statement of the api's document spells the method — a wildcard-stage ARN or
/// the `execute-api:` shorthand — it decides that method and no other, together with the
/// authorizer's returned policy; and with a TTL of zero every call is decided afresh.
#[tokio::test]
async fn a_policy_decides_each_method_it_names_however_it_spells_it() {
    let router = emulator();
    let function = created_function(&router, FUNCTION, ECHO_HANDLER, AUTHORIZER_SOURCE).await;

    let api = member(
        "CreateRestApi",
        &apigw(
            &router,
            "CreateRestApi",
            "POST",
            "/restapis",
            Some(json!({
                "name": "spelled-policy-authorizer",
                "endpointConfiguration": { "types": ["REGIONAL"] },
            })),
            201,
        )
        .await,
        "id",
    );
    let authorizer = member(
        "CreateAuthorizer",
        &apigw(
            &router,
            "CreateAuthorizer",
            "POST",
            &format!("/restapis/{api}/authorizers"),
            Some(json!({
                "name": "spelled-policy-authorizer",
                "type": "REQUEST",
                "authorizerUri": invocation_uri(&function),
                "identitySource": format!("method.request.header.{IDENTITY_HEADER}"),
                // Nothing is HELD: every cell is decided by its own invocation of the function
                // rather than by what an earlier cell left behind.
                "authorizerResultTtlInSeconds": 0,
            })),
            201,
        )
        .await,
        "id",
    );
    // The grant that admits the invocation the gateway makes to obtain a decision at all,
    // narrowed by the AUTHORIZER's own ARN, which is the `aws:SourceArn` such a grant names.
    let authorizer_arn = format!(
        "arn:aws:execute-api:{REGION}:{account}:{api}/authorizers/{authorizer}",
        account = engine::emulator_account_id(),
    );
    grant(
        &router,
        "the authorizer",
        FUNCTION,
        "apigateway-invoke",
        &[("SourceArn", authorizer_arn.as_str())],
    )
    .await;

    let root = root_resource(&router, &api).await;
    for path in PATHS {
        let guarded = resource(&router, &api, &root, path).await;
        apigw(
            &router,
            &format!("PutMethod({path})"),
            "PUT",
            &format!("/restapis/{api}/resources/{guarded}/methods/GET"),
            Some(json!({ "authorizationType": "CUSTOM", "authorizerId": authorizer })),
            201,
        )
        .await;
        // A `MOCK` integration, so what an ADMITTED call is answered with is the api's own
        // records: the cells vary the two decisions and nothing else.
        apigw(
            &router,
            &format!("PutIntegration({path})"),
            "PUT",
            &format!("/restapis/{api}/resources/{guarded}/methods/GET/integration"),
            Some(json!({
                "type": "MOCK",
                "requestTemplates": { "application/json": r#"{"statusCode": 200}"# },
            })),
            201,
        )
        .await;
        apigw(
            &router,
            &format!("PutMethodResponse({path})"),
            "PUT",
            &format!("/restapis/{api}/resources/{guarded}/methods/GET/responses/200"),
            Some(json!({})),
            201,
        )
        .await;
        apigw(
            &router,
            &format!("PutIntegrationResponse({path})"),
            "PUT",
            &format!("/restapis/{api}/resources/{guarded}/methods/GET/integration/responses/200"),
            Some(json!({ "responseTemplates": { "application/json": ADMITTED_BODY } })),
            201,
        )
        .await;
    }

    // The document, attached BEFORE the deployment the stage serves, because a deployment is the
    // snapshot of the api a stage answers from.
    apigw(
        &router,
        "UpdateRestApi",
        "PATCH",
        &format!("/restapis/{api}"),
        Some(json!({
            "patchOperations": [
                { "op": "replace", "path": "/policy", "value": resource_policy(&api) }
            ]
        })),
        200,
    )
    .await;
    apigw(
        &router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;

    for cell in CELLS {
        let answered = invoke(
            &router,
            &api,
            "GET",
            &format!("/{}", cell.path),
            &[(IDENTITY_HEADER, cell.token)],
            Bytes::new(),
        )
        .await;
        assert_cell(cell.case, cell, &api, &answered);
    }

    // The same cell again, after every other identity and method has been decided: a TTL of zero
    // holds no result, so the call is decided by its own invocation and answers as it first did.
    let first = &CELLS[0];
    let again = invoke(
        &router,
        &api,
        "GET",
        &format!("/{}", first.path),
        &[(IDENTITY_HEADER, first.token)],
        Bytes::new(),
    )
    .await;
    assert_cell(
        "the first cell called a second time under a zero result TTL",
        first,
        &api,
        &again,
    );
}
