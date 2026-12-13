// SPDX-License-Identifier: CC0-1.0

//! WHICH resource a durable-execution listing is authorized against, across the three services
//! that decide it.
//!
//! RULE: a control-plane call of this service is decided by IAM against the resource its own
//! input ADDRESSES, spelled as the REQUEST named it — the function ARN carrying the qualifier
//! the request named, the unpublished version's own label included, and the unqualified function
//! ARN only where the request named no qualifier at all. So a grant written at the unqualified
//! function ARN does not permit a request that names a qualifier, a grant written at one
//! qualifier does not permit a request for another or for the function itself, and the
//! mismatching call is refused `AccessDeniedException` (HTTP 403) naming the action and the
//! resource the request asked for. It holds whichever half of the documented
//! `FunctionName`/`Qualifier` pair carries the qualifier.
//!
//! `ListDurableExecutionsByFunction` is the surface it is driven over here, because its whole
//! answer is scoped by that qualifier ("The function version to filter executions by") — but
//! the decision is the SERVICE's front door and not this operation's, so what the rows pin is
//! the resource every control-plane call of this service is judged against.
//!
//! The decision is the real one: each role is created with IAM's own `CreateRole` +
//! `PutRolePolicy` and assumed through STS's own `AssumeRole` on the same engine, so what the
//! gate reads is the document IAM persisted and the session STS minted.
//!
//! The rows differ along what the rule generalises over: which resource the grant names (the
//! function, the unpublished version, a published version), which qualifier the request names,
//! and whether that qualifier travels in the `Qualifier` member or inside the `FunctionName`
//! itself.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::capacity_provider_authorization::xml_element;
use crate::event_source_mapping_role_access::form_encode;
use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, zip_file, ACCOUNT, REGION,
    ROLE,
};

/// Where `ListDurableExecutionsByFunction` is bound
/// (`GET /2025-12-01/functions/{FunctionName}/durable-executions`).
const DURABLE_EXECUTIONS_URI: &str = "/2025-12-01/functions";

/// Where `CreateFunction` and `PublishVersion` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The function every row lists the executions of.
const FUNCTION: &str = "durable-grant-scope";

/// The session name every assumed role below is entered under, which the refusal names.
const SESSION: &str = "probe";

/// The access-key id standing for the account's own published credential: neither STS nor IAM
/// holds a record of it, so it speaks for the account itself — the position the fixtures are
/// made from.
const ACCOUNT_KEY: &str = "EMULATORTESTKEY12345";

/// The refusal this service answers an unauthorized control-plane call with: the AWS COMMON
/// error, which no operation of this model declares a shape for.
const ACCESS_DENIED: &str = "AccessDeniedException";

/// The action IAM publishes for the operation under test, in this service's own namespace.
const ACTION: &str = "lambda:ListDurableExecutionsByFunction";

/// The unpublished version's own label, as the model's `Qualifier` pattern spells it.
const LATEST: &str = "$LATEST";

/// What a dispatched request answered.
struct Answer {
    status: u16,
    error_type: Option<String>,
    body: bytes::Bytes,
}

impl Answer {
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    fn error_code(&self) -> String {
        self.error_type
            .clone()
            .or_else(|| {
                self.json()
                    .get("__type")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_default()
    }

    fn message(&self) -> String {
        let document = self.json();
        document
            .get("Message")
            .or_else(|| document.get("message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// Lambda beside the IAM and STS services over ONE shared engine, which is what `core/router`
/// assembles.
fn router_with_identity(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    // Nothing here signs: the `Authorization` header carries only the credential scope, which
    // is where a service reads the caller's access key id from.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(engine),
        ),
    );
    router
}

/// One Lambda request signed with `access_key_id`.
async fn lambda(router: &MultiServiceRouter, access_key_id: &str, uri: &str) -> Answer {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("http://lambda.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("lambda.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/lambda/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        error_type: parts
            .headers
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string),
        body,
    }
}

/// One `awsQuery` call to IAM or STS, signed with the account's own credential.
async fn query(
    router: &MultiServiceRouter,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, String)],
) -> String {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{signing_name}.amazonaws.com/"))
        .header("host", format!("{signing_name}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY}/20260101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("a well-formed awsQuery request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "setup {action:?}: the call must be served, got {status} {text}"
    );
    text
}

/// Create the role `role` granting `action` on `resource` alone, assume it through STS, and
/// answer the access key id of the session.
async fn granted_session(
    router: &MultiServiceRouter,
    role: &str,
    action: &str,
    resource: &str,
) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{ACCOUNT}:root") },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    query(
        router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", role.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": action,
            "Resource": resource,
        }],
    })
    .to_string();
    query(
        router,
        "iam",
        "2010-05-08",
        "PutRolePolicy",
        &[
            ("RoleName", role.to_string()),
            ("PolicyName", "listing".to_string()),
            ("PolicyDocument", document),
        ],
    )
    .await;
    let assumed = query(
        router,
        "sts",
        "2011-06-15",
        "AssumeRole",
        &[
            ("RoleArn", format!("arn:aws:iam::{ACCOUNT}:role/{role}")),
            ("RoleSessionName", SESSION.to_string()),
        ],
    )
    .await;
    xml_element(&assumed, "AccessKeyId")
        .unwrap_or_else(|| panic!("setup: AssumeRole must answer an AccessKeyId, got {assumed}"))
}

/// The unqualified ARN of the function every row lists.
fn function_arn() -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:{FUNCTION}")
}

/// The principal a session of `role` speaks for, which the refusal names.
fn session_arn(role: &str) -> String {
    format!("arn:aws:sts::{ACCOUNT}:assumed-role/{role}/{SESSION}")
}

/// One row: the grant one session holds, the request another makes, and whether IAM permits it.
struct Row {
    /// What makes this row its own case.
    case: &'static str,
    /// The qualifier the GRANT's resource carries, or `None` for the unqualified function ARN.
    granted: Option<&'static str>,
    /// The path the listing is requested at, built from the function reference and the query
    /// string the request carries.
    requested: String,
    /// The qualifier the REQUEST names, which is what the resource it is judged against
    /// carries.
    names: Option<&'static str>,
    /// Whether the grant covers the request.
    served: bool,
}

/// RULE: the listing is authorized against the function ARN the request named, carrying the
/// qualifier it named — so only a grant written at that very resource permits it.
#[tokio::test]
async fn a_durable_listing_is_authorized_against_the_qualifier_the_request_names() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_with_identity(&engine);

    // The function RUNS AS the execution role its create names, and IAM is mounted here to
    // answer about it, so that role is created — trusting this service — before the function
    // that runs as it. The name is the last segment of the ARN [`ROLE`] carries, which is the
    // name IAM holds a role under.
    query(
        &router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            (
                "RoleName",
                ROLE.rsplit('/')
                    .next()
                    .expect("the execution role ARN carries a name")
                    .to_string(),
            ),
            (
                "AssumeRolePolicyDocument",
                json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": { "Service": "lambda.amazonaws.com" },
                        "Action": "sts:AssumeRole",
                    }],
                })
                .to_string(),
            ),
        ],
    )
    .await;

    // The function the listing is made on, with one published version so a request naming a
    // version resolves to something.
    let created = create_function(
        &router,
        &json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "setup: CreateFunction must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(&engine);
    let published = json_call(
        &router,
        "POST",
        &format!("{FUNCTIONS_URI}/{FUNCTION}/versions"),
        &json!({}),
    )
    .await;
    assert_eq!(
        published.status,
        201,
        "setup: PublishVersion must answer 201, got {} {}",
        published.status,
        String::from_utf8_lossy(&published.body)
    );
    let version = published
        .json()
        .get("Version")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| panic!("setup: PublishVersion must answer a Version"));
    assert_eq!(
        version, "1",
        "setup: the first published version must be 1, got {version:?}"
    );

    let listing = |reference: String| format!("{DURABLE_EXECUTIONS_URI}/{reference}/durable-executions");
    let rows = vec![
        Row {
            case: "the function itself, listed unqualified",
            granted: None,
            requested: listing(FUNCTION.to_string()),
            names: None,
            served: true,
        },
        Row {
            case: "the function itself, listed at the unpublished version",
            granted: None,
            requested: format!("{}?Qualifier=%24LATEST", listing(FUNCTION.to_string())),
            names: Some(LATEST),
            served: false,
        },
        Row {
            case: "the function itself, listed at a published version",
            granted: None,
            requested: format!("{}?Qualifier=1", listing(FUNCTION.to_string())),
            names: Some("1"),
            served: false,
        },
        Row {
            case: "the function itself, with the version inside the name",
            granted: None,
            requested: listing(format!("{FUNCTION}:1")),
            names: Some("1"),
            served: false,
        },
        Row {
            case: "a published version, listed at that version",
            granted: Some("1"),
            requested: format!("{}?Qualifier=1", listing(FUNCTION.to_string())),
            names: Some("1"),
            served: true,
        },
        Row {
            case: "a published version, with the version inside the name",
            granted: Some("1"),
            requested: listing(format!("{FUNCTION}:1")),
            names: Some("1"),
            served: true,
        },
        Row {
            case: "a published version, listed unqualified",
            granted: Some("1"),
            requested: listing(FUNCTION.to_string()),
            names: None,
            served: false,
        },
        Row {
            case: "the unpublished version, listed at that version",
            granted: Some(LATEST),
            requested: format!("{}?Qualifier=%24LATEST", listing(FUNCTION.to_string())),
            names: Some(LATEST),
            served: true,
        },
        Row {
            case: "the unpublished version, listed unqualified",
            granted: Some(LATEST),
            requested: listing(FUNCTION.to_string()),
            names: None,
            served: false,
        },
        Row {
            case: "the unpublished version, listed at a published version",
            granted: Some(LATEST),
            requested: format!("{}?Qualifier=1", listing(FUNCTION.to_string())),
            names: Some("1"),
            served: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let role = format!("durable-listing-{index}");
        let granted_resource = match row.granted {
            None => function_arn(),
            Some(qualifier) => format!("{}:{qualifier}", function_arn()),
        };
        let session = granted_session(&router, &role, ACTION, &granted_resource).await;
        let answered = lambda(&router, &session, &row.requested).await;

        if row.served {
            assert_eq!(
                answered.status,
                200,
                "case {:?}: expected the listing to be served, got {} {} {}",
                row.case,
                answered.status,
                answered.error_code(),
                answered.text()
            );
            assert!(
                answered.json().get("DurableExecutions").is_some(),
                "case {:?}: a served listing reports the executions member, got {}",
                row.case,
                answered.text()
            );
            continue;
        }
        assert_eq!(
            (answered.status, answered.error_code().as_str()),
            (403, ACCESS_DENIED),
            "case {:?}: expected the call to be refused, got {} {} {}",
            row.case,
            answered.status,
            answered.error_code(),
            answered.text()
        );
        // The refusal names the principal that signed, the action it asked for and the
        // resource the REQUEST addressed — which is the qualifier it named and not the one the
        // grant carries.
        let addressed = match row.names {
            None => function_arn(),
            Some(qualifier) => format!("{}:{qualifier}", function_arn()),
        };
        let expected = format!(
            "User: {} is not authorized to perform: {ACTION} on resource: {addressed} because \
             no identity-based policy allows the {ACTION} action",
            session_arn(&role)
        );
        assert_eq!(
            answered.message(),
            expected,
            "case {:?}: expected the refusal to name the requested resource, got {:?}",
            row.case,
            answered.message()
        );
    }
}
