// SPDX-License-Identifier: CC0-1.0

//! What a deployed stage answers when BOTH an api resource policy and a Lambda `REQUEST`
//! authorizer have a say about the call.
//!
//! THE RULE UNDER TEST: **the api's own `policy` is consulted for every request a deployed
//! stage answers, BEFORE the method's `Authorizer` is called, and the two decide together: an
//! explicit `Deny` in the document refuses the call outright — with the document's own
//! sentence, naming the principal, the action and the method, and with the authorizer never
//! called — while a document that does not deny leaves the decision to the authorizer's
//! returned policy, so a call it allows is served by the method's integration and one it does
//! not is refused with the gateway's own authorizer sentence. A document that says NOTHING
//! about the method does not refuse such a call: the policy the authorizer returned is a grant
//! of `execute-api:Invoke` on that method, so the document is not the only grant there is.**
//!
//! `RestApi$policy` is "a stringified JSON policy document that applies to this RestApi
//! regardless of the caller and Method configuration", and an `Authorizer` of type `REQUEST`
//! "returns an IAM policy" that is evaluated for `execute-api:Invoke` on the method the request
//! addressed: two decisions over one call, and every cell of that matrix is ANSWERED within the
//! request.
//!
//! The rows span what the rule generalises over: what the document states about the addressed
//! method (an `Allow`, an explicit `Deny`, nothing at all) crossed with what the authorizer's
//! returned policy states about it (an `Allow`, an explicit `Deny`) — every cell of the matrix
//! — and each refusal's own SENTENCE, which is what says WHICH of the two refused.
//!
//! Why it matters: a caller refused by one gate and allowed by the other must be refused, a
//! caller both gates admit must be served, and a caller the document says nothing about must
//! not be refused for a grant it never needed — an api that carries a policy about one path
//! would otherwise close every other path it never mentions.
//!
//! Only a suite that mounts both services can pin this: the authorizer's function and the run
//! that returns its policy are AWS Lambda's, and the api, its document, the authorizer record,
//! the method and the stage are API Gateway's.

use bytes::Bytes;
use serde_json::{json, Value};

use crate::proxy_event_call_facts::{
    apigw, created_function, emulator, grant, invocation_uri, invoke, member, resource,
    root_resource, ECHO_HANDLER, REGION, STAGE,
};

/// The function the authorizer names.
const FUNCTION: &str = "policy-and-authorizer";

/// The header the authorizer declares as its identity source, and the two values the rows
/// present in it — the authorizer returns an `Allow` for one and a `Deny` for the other.
const IDENTITY_HEADER: &str = "x-caller";
const ALLOWING_TOKEN: &str = "allow";
const DENYING_TOKEN: &str = "deny";

/// The three paths the api's own document decides differently: it allows the invoke of the
/// first, states an explicit `Deny` for the second and says nothing at all about the third.
const ALLOWED_PATH: &str = "open";
const DENIED_PATH: &str = "closed";
const UNLISTED_PATH: &str = "unlisted";

/// The body the `MOCK` integration behind each method answers an admitted call with, so what
/// proves a call reached the integration is the integration's own body and nothing else.
const ADMITTED_BODY: &str = r#"{"served":"by the integration"}"#;

/// The status API Gateway refuses a call either gate does not admit at.
const REFUSED_STATUS: u16 = 403;

/// The sentence the gateway refuses a call the AUTHORIZER's returned policy denies with: the
/// fixed text of an explicit deny in a policy of the identity-based class that policy belongs
/// to, with nothing of the request in it.
const AUTHORIZER_DENY: &str = "User is not authorized to access this resource with an explicit \
                               deny in an identity-based policy";

/// What a refusal the DOCUMENT itself decided states, up to and including the action: the
/// principal a method that authenticates nobody speaks for, and the action a resource policy
/// is written about. The method's own ARN follows it, which the rows check separately because
/// it carries this run's api id.
const DOCUMENT_DENY_PREFIX: &str =
    "User: anonymous is not authorized to perform: execute-api:Invoke on resource: ";

/// The authorizer's function: it returns an `Allow` or a `Deny` for the method the event names,
/// chosen by the identity source it was handed, so one function serves every cell and each
/// resource is built from the event's own `methodArn`. The identity is read without case, as an
/// HTTP field name compares.
const AUTHORIZER_SOURCE: &str = r#"
def lambda_handler(event, context):
    presented = ""
    for name, value in (event.get("headers") or {}).items():
        if name.lower() == "x-caller" and value:
            presented = value
    arn = event["methodArn"]
    effect = "Allow" if presented == "allow" else "Deny"
    return {
        "principalId": "principal-" + presented,
        "policyDocument": {
            "Version": "2012-10-17",
            "Statement": [
                {"Action": "execute-api:Invoke", "Effect": effect, "Resource": arn}
            ],
        },
    }
"#;

/// Which gate refused a cell, which is what its sentence says.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Refused {
    /// The method's integration answered: both gates admitted the call.
    NotAtAll,
    /// The api's own document denied the invoke, naming the action and the method.
    ByTheDocument,
    /// The authorizer's returned policy denied it.
    ByTheAuthorizer,
}

/// One cell of the matrix: the path the client calls (which is what the api's own document
/// decides) and the identity it presents (which is what the authorizer decides).
struct Cell {
    case: &'static str,
    path: &'static str,
    token: &'static str,
    status: u16,
    refused: Refused,
}

const CELLS: &[Cell] = &[
    Cell {
        case: "the document allows the method and the authorizer allows the caller",
        path: ALLOWED_PATH,
        token: ALLOWING_TOKEN,
        status: 200,
        refused: Refused::NotAtAll,
    },
    Cell {
        case: "the document allows the method and the authorizer denies the caller",
        path: ALLOWED_PATH,
        token: DENYING_TOKEN,
        status: REFUSED_STATUS,
        refused: Refused::ByTheAuthorizer,
    },
    Cell {
        case: "the document denies the method and the authorizer allows the caller",
        path: DENIED_PATH,
        token: ALLOWING_TOKEN,
        status: REFUSED_STATUS,
        refused: Refused::ByTheDocument,
    },
    Cell {
        case: "the document denies the method and the authorizer denies the caller too",
        path: DENIED_PATH,
        token: DENYING_TOKEN,
        status: REFUSED_STATUS,
        refused: Refused::ByTheDocument,
    },
    Cell {
        case: "the document says nothing about the method and the authorizer allows the caller",
        path: UNLISTED_PATH,
        token: ALLOWING_TOKEN,
        status: 200,
        refused: Refused::NotAtAll,
    },
    Cell {
        case: "the document says nothing about the method and the authorizer denies the caller",
        path: UNLISTED_PATH,
        token: DENYING_TOKEN,
        status: REFUSED_STATUS,
        refused: Refused::ByTheAuthorizer,
    },
];

/// The document the api carries: it allows the invoke of one path and states an explicit `Deny`
/// for another, both named by the method's own ARN, and names the third path nowhere.
fn resource_policy(api: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Effect": "Allow",
                "Principal": "*",
                "Action": "execute-api:Invoke",
                "Resource": method_arn(api, ALLOWED_PATH),
            },
            {
                "Effect": "Deny",
                "Principal": "*",
                "Action": "execute-api:Invoke",
                "Resource": method_arn(api, DENIED_PATH),
            },
        ],
    })
    .to_string()
}

/// The ARN of the `GET` method of `path` under the deployed stage, which is what a statement
/// names a method by and what a refusal the document decided reports.
fn method_arn(api: &str, path: &str) -> String {
    format!(
        "arn:aws:execute-api:{REGION}:{account}:{api}/{STAGE}/GET/{path}",
        account = engine::emulator_account_id(),
    )
}

/// RULE: every cell of (the api document's effect x the authorizer's effect) is answered within
/// the request, the document's explicit deny refusing it ahead of the authorizer and an
/// unstated document leaving the decision to the authorizer alone.
#[tokio::test]
async fn a_resource_policy_and_a_lambda_authorizer_decide_every_cell() {
    let router = emulator();
    let function = created_function(&router, FUNCTION, ECHO_HANDLER, AUTHORIZER_SOURCE).await;

    let api = member(
        "CreateRestApi",
        &apigw(
            &router,
            "CreateRestApi",
            "POST",
            "/restapis",
            Some(json!({ "name": "policy-and-authorizer" })),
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
                "name": "policy-and-authorizer",
                "type": "REQUEST",
                "authorizerUri": invocation_uri(&function),
                "identitySource": format!("method.request.header.{IDENTITY_HEADER}"),
                // Nothing is HELD, so every cell is decided by its own invocation of the
                // function rather than by what an earlier cell left cached.
                "authorizerResultTtlInSeconds": 0,
            })),
            201,
        )
        .await,
        "id",
    );
    // The grant that admits the invocation the gateway makes to obtain a decision at all.
    grant(&router, "the authorizer", FUNCTION, "apigateway-invoke", &[]).await;

    let root = root_resource(&router, &api).await;
    for path in [ALLOWED_PATH, DENIED_PATH, UNLISTED_PATH] {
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

    // The document, attached BEFORE the deployment the stage serves, because a deployment is
    // the snapshot of the api a stage answers from.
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
        let case = cell.case;
        let answered = invoke(
            &router,
            &api,
            "GET",
            &format!("/{}", cell.path),
            &[(IDENTITY_HEADER, cell.token)],
            Bytes::new(),
        )
        .await;
        assert_eq!(
            answered.status,
            cell.status,
            "case {case:?}: expected HTTP {}, got {} with {:?}",
            cell.status,
            answered.status,
            answered.text()
        );
        let body: Value = serde_json::from_slice(&answered.body).unwrap_or(Value::Null);
        let stated = ["Message", "message"]
            .iter()
            .find_map(|name| body.get(*name).and_then(Value::as_str))
            .unwrap_or_default()
            .to_string();
        match cell.refused {
            Refused::NotAtAll => assert_eq!(
                answered.text(),
                ADMITTED_BODY,
                "case {case:?}: expected the integration's own body, got {:?}",
                answered.text()
            ),
            Refused::ByTheAuthorizer => assert_eq!(
                stated, AUTHORIZER_DENY,
                "case {case:?}: expected the authorizer's own refusal {AUTHORIZER_DENY:?}, got \
                 {:?}",
                answered.text()
            ),
            Refused::ByTheDocument => {
                // The document's own sentence: the principal a method that authenticates
                // nobody speaks for, the action the document decides, and the method it was
                // asked about — never the authorizer's fixed sentence.
                assert!(
                    stated.starts_with(DOCUMENT_DENY_PREFIX),
                    "case {case:?}: expected the document's own refusal starting \
                     {DOCUMENT_DENY_PREFIX:?}, got {stated:?}"
                );
                let named = method_arn(&api, cell.path);
                // The account is masked in what a refusal publishes, so the sentence names
                // the method by the tail of its ARN.
                let resource = named.rsplit_once(':').map(|(_, tail)| tail).unwrap_or(&named);
                assert!(
                    stated.contains(resource),
                    "case {case:?}: expected the refusal to name the method {resource:?}, got \
                     {stated:?}"
                );
            }
        }
    }
}
