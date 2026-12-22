// SPDX-License-Identifier: CC0-1.0

//! Which integrations `PutIntegration` stores and which it refuses when the record names the
//! ENDPOINT its call would be made to and the IDENTITY it would be made as.
//!
//! The two rules under test, each one level above its recorded case:
//!
//! > 1. An `AWS`-type integration is PERFORMED by API Gateway calling the integrated service's
//! >    own API, so the record has to name the identity that call is made as. `credentials` is
//! >    "the credentials required for the integration … To specify an IAM Role for API Gateway
//! >    to assume, use the role's Amazon Resource Name (ARN) … To use resource-based
//! >    permissions on supported Amazon Web Services services, specify null"
//! >    (`Integration$credentials`), and the backend whose OWN resource policy can grant this
//! >    service the call is the function-invoking one — the grant `AddPermission` writes for
//! >    `apigateway.amazonaws.com`. So an integration naming any OTHER backend with no
//! >    `credentials` at all is refused `BadRequestException` (400) and nothing is stored,
//! >    while one naming a function, and one whose backend no control-plane call can know, is
//! >    stored as it stands.
//! > 2. An integration of the HTTP family "takes a fully formed, encoded HTTP(S) URL"
//! >    (`Integration$uri`) for the endpoint API Gateway forwards to, so a URI whose HOST can
//! >    never be resolved to an address names a hop that could never be made and is refused
//! >    `BadRequestException` (400) when the integration is configured. The names that can
//! >    never be resolved are the ones under a top-level domain the root zone never delegates
//! >    (RFC 6761 §6 reserves `invalid`, `test` and `example` and forbids any registration
//! >    under them); every other host MAY have an address, so an integration naming one is
//! >    stored and whatever happens on the connection is reported when a request is served
//! >    through it.
//!
//! Both refusals are stated in API Gateway's own FIXED sentences, which quote back neither the
//! submitted value nor the integration type, and a refused `PutIntegration` leaves the method
//! with NO integration at all — a following `GetIntegration` is refused `NotFoundException`
//! with this service's sentence for an identifier that resolves to nothing.
//!
//! The rows span what each rule generalises over: for the role, the BACKEND the `uri` names
//! (the object store, the table api, the queue api, the topic api, the function-invoking api),
//! the two type words an AWS integration is written under, whether `credentials` is set at
//! all, and the types the rule says nothing about (`HTTP`, `MOCK`); for the endpoint, each
//! reserved top-level domain, a deep name under one, the spellings that do not distinguish a
//! DNS name (letter case, the trailing root dot), both HTTP type words, and — as the rows that
//! must be STORED — a delegated name, one with a port, an IP literal, the local host, and a
//! URI whose host is a stage variable no control-plane call can resolve.

use serde_json::{json, Value};

use crate::rest_api_lifecycle::{create_api, create_resource, string_member, Gateway};

/// The Region every integration `uri` of this suite names.
const REGION: &str = "us-east-1";

/// The error type a refused request carries, and the one a read of a record that does not
/// exist carries.
const BAD_REQUEST: &str = "BadRequestException";

/// See [`BAD_REQUEST`].
const NOT_FOUND: &str = "NotFoundException";

/// The sentence API Gateway refuses an AWS integration that names no role with.
const MISSING_ROLE: &str = "Role ARN must be specified for AWS integrations";

/// The sentence it refuses an HTTP integration whose endpoint could never be reached with.
const INVALID_HTTP_ENDPOINT: &str = "Invalid HTTP endpoint specified for URI";

/// The sentence a read of an integration the method does not carry is refused with.
const NO_SUCH_INTEGRATION: &str = "Invalid Integration identifier specified";

/// A role ARN an integration may name as its `credentials`.
const ROLE: &str = "arn:aws:iam::000000000000:role/apigateway-endpoint-rules";

/// The `uri` of an integration to the function-invoking api, which is the one backend whose
/// own resource policy can grant this service the call.
fn function_uri() -> String {
    format!(
        "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/\
         arn:aws:lambda:{REGION}:000000000000:function:mapped/invocations"
    )
}

/// One row: the integration a `PutIntegration` asks for, and the refusal it earns (or `None`
/// for one the service stores).
struct Row {
    case: &'static str,
    path_part: String,
    verb: &'static str,
    request: Value,
    refusal: Option<&'static str>,
}

/// The rows of rule 1: which AWS integrations name an identity the call can be made as.
fn role_rows() -> Vec<Row> {
    let object_uri = format!("arn:aws:apigateway:{REGION}:s3:path/shelf/report.txt");
    let table_uri = format!("arn:aws:apigateway:{REGION}:dynamodb:action/PutItem");
    let queue_uri = format!("arn:aws:apigateway:{REGION}:sqs:path/000000000000/orders");
    let topic_uri = format!("arn:aws:apigateway:{REGION}:sns:action/Publish");
    let variable_uri = format!("arn:aws:apigateway:{REGION}:${{stageVariables.svc}}:action/Put");
    vec![
        Row {
            case: "an object write with no credentials",
            path_part: "object-bare".to_string(),
            verb: "PUT",
            request: json!({ "type": "AWS", "httpMethod": "PUT", "uri": object_uri }),
            refusal: Some(MISSING_ROLE),
        },
        Row {
            case: "the same object write with a role",
            path_part: "object-role".to_string(),
            verb: "PUT",
            request: json!({
                "type": "AWS", "httpMethod": "PUT", "uri": object_uri, "credentials": ROLE,
            }),
            refusal: None,
        },
        Row {
            case: "a table action with no credentials",
            path_part: "table-bare".to_string(),
            verb: "POST",
            request: json!({ "type": "AWS", "httpMethod": "POST", "uri": table_uri }),
            refusal: Some(MISSING_ROLE),
        },
        Row {
            case: "a queue action with no credentials",
            path_part: "queue-bare".to_string(),
            verb: "POST",
            request: json!({ "type": "AWS", "httpMethod": "POST", "uri": queue_uri }),
            refusal: Some(MISSING_ROLE),
        },
        Row {
            case: "a topic action with no credentials",
            path_part: "topic-bare".to_string(),
            verb: "POST",
            request: json!({ "type": "AWS", "httpMethod": "POST", "uri": topic_uri }),
            refusal: Some(MISSING_ROLE),
        },
        Row {
            case: "the caller's own identity passed through, which names no role to assume",
            path_part: "object-caller".to_string(),
            verb: "PUT",
            request: json!({
                "type": "AWS",
                "httpMethod": "PUT",
                "uri": object_uri,
                "credentials": "arn:aws:iam::*:user/*",
            }),
            refusal: None,
        },
        Row {
            case: "a non-proxy function invocation with no credentials, which the function's \
                   own resource policy grants",
            path_part: "function-bare".to_string(),
            verb: "POST",
            request: json!({ "type": "AWS", "httpMethod": "POST", "uri": function_uri() }),
            refusal: None,
        },
        Row {
            case: "a proxy function invocation with no credentials",
            path_part: "function-proxy".to_string(),
            verb: "ANY",
            request: json!({
                "type": "AWS_PROXY", "httpMethod": "POST", "uri": function_uri(),
            }),
            refusal: None,
        },
        Row {
            case: "a backend named by a stage variable, which no control-plane call resolves",
            path_part: "variable-backend".to_string(),
            verb: "POST",
            request: json!({ "type": "AWS", "httpMethod": "POST", "uri": variable_uri }),
            refusal: None,
        },
        Row {
            case: "an HTTP integration, which names no AWS service call at all",
            path_part: "http-bare".to_string(),
            verb: "GET",
            request: json!({
                "type": "HTTP", "httpMethod": "GET", "uri": "https://example.com/pets",
            }),
            refusal: None,
        },
        Row {
            case: "a MOCK integration, which calls no backend",
            path_part: "mock-bare".to_string(),
            verb: "GET",
            request: json!({ "type": "MOCK" }),
            refusal: None,
        },
    ]
}

/// One HTTP endpoint row: the host spelling the `uri` names and whether it can be resolved.
///
/// The reserved top-level domains are the ones RFC 6761 §6 sets aside with "DNS
/// Registries/Registrars MUST NOT grant requests to register" a name under them, so no zone
/// under one is ever delegated; `localhost` is reserved by the same section as a name that
/// EXISTS, naming the loopback interface, and the documentation DOMAINS (`example.com` and its
/// siblings) are delegated and do resolve.
fn endpoint_rows() -> Vec<Row> {
    let unresolvable: [(&'static str, &'static str, &'static str); 6] = [
        ("a host under the reserved .invalid", "invalid-tld", "https://backend.invalid/orders"),
        ("a deep host under .invalid", "invalid-deep", "https://api.backend.example.invalid/v1"),
        ("a host under the reserved .test", "test-tld", "https://backend.test/orders"),
        ("a host under the reserved .example", "example-tld", "http://backend.example/orders"),
        ("the same name in upper case", "invalid-case", "https://BACKEND.INVALID/orders"),
        (
            "the same name carrying the root dot",
            "invalid-root-dot",
            "https://backend.invalid./orders",
        ),
    ];
    let resolvable: [(&'static str, &'static str, &'static str); 5] = [
        ("a delegated host name", "delegated", "https://backend.example.com/orders"),
        ("a delegated host on a port", "delegated-port", "https://backend.example.com:8443/v1"),
        ("an IPv4 literal, which is its own address", "literal", "http://192.0.2.10:8080/orders"),
        ("the local host", "local", "http://localhost:9000/orders"),
        (
            "a host the stage's own variables name",
            "variable-host",
            "https://${stageVariables.backend}/orders",
        ),
    ];
    let mut rows: Vec<Row> = Vec::new();
    for (case, path_part, uri) in unresolvable {
        for (kind, suffix) in [("HTTP", "std"), ("HTTP_PROXY", "proxy")] {
            rows.push(Row {
                case,
                path_part: format!("{path_part}-{suffix}"),
                verb: "GET",
                request: json!({ "type": kind, "httpMethod": "GET", "uri": uri }),
                refusal: Some(INVALID_HTTP_ENDPOINT),
            });
        }
    }
    for (case, path_part, uri) in resolvable {
        for (kind, suffix) in [("HTTP", "std"), ("HTTP_PROXY", "proxy")] {
            rows.push(Row {
                case,
                path_part: format!("{path_part}-{suffix}"),
                verb: "GET",
                request: json!({ "type": kind, "httpMethod": "GET", "uri": uri }),
                refusal: None,
            });
        }
    }
    rows.push(Row {
        case: "a URI of a scheme no HTTP endpoint is addressed by",
        path_part: "other-scheme".to_string(),
        verb: "GET",
        request: json!({
            "type": "HTTP", "httpMethod": "GET", "uri": "ftp://backend.example.com/orders",
        }),
        refusal: Some(INVALID_HTTP_ENDPOINT),
    });
    rows
}

/// Put `row`'s integration on a method of its own and assert what the service made of it: the
/// refusal and its sentence, or the stored record — and, for a refused row, that the method
/// carries no integration at all afterwards.
async fn assert_row(gateway: &Gateway, api: &str, root: &str, row: &Row) {
    let case = row.case;
    let resource = string_member(
        &create_resource(gateway, api, root, &row.path_part).await,
        "id",
        case,
    );
    let answer = gateway
        .call(
            "PUT",
            &format!("/restapis/{api}/resources/{resource}/methods/{}", row.verb),
            Some(json!({ "authorizationType": "NONE" })),
        )
        .await;
    assert_eq!(
        answer.status, 201,
        "case {case:?}: setup PutMethod must succeed, got {} with {:?}",
        answer.status, answer.body
    );
    let path = format!(
        "/restapis/{api}/resources/{resource}/methods/{}/integration",
        row.verb
    );
    let put = gateway.call("PUT", &path, Some(row.request.clone())).await;
    let read = gateway.call("GET", &path, None).await;
    match row.refusal {
        Some(sentence) => {
            assert_eq!(
                (put.status, put.error.as_deref()),
                (400, Some(BAD_REQUEST)),
                "case {case:?}: expected HTTP 400 {BAD_REQUEST}, got {} {:?} with {:?}",
                put.status,
                put.error,
                put.body
            );
            assert_eq!(
                put.body.get("message").and_then(Value::as_str),
                Some(sentence),
                "case {case:?}: expected the sentence {sentence:?}, got {:?}",
                put.body
            );
            assert_eq!(
                (read.status, read.error.as_deref()),
                (404, Some(NOT_FOUND)),
                "case {case:?}: a refused PutIntegration must store nothing, got {} {:?} with \
                 {:?}",
                read.status,
                read.error,
                read.body
            );
            assert_eq!(
                read.body.get("message").and_then(Value::as_str),
                Some(NO_SUCH_INTEGRATION),
                "case {case:?}: expected the sentence for an integration that does not exist, \
                 got {:?}",
                read.body
            );
        }
        None => {
            assert_eq!(
                put.status, 201,
                "case {case:?}: expected the integration to be stored, got {} {:?} with {:?}",
                put.status, put.error, put.body
            );
            assert_eq!(
                read.status, 200,
                "case {case:?}: GetIntegration must report the stored record, got {} with {:?}",
                read.status, read.body
            );
            assert_eq!(
                read.body.get("type"),
                row.request.get("type"),
                "case {case:?}: expected the stored type, got {:?}",
                read.body
            );
        }
    }
}

/// RULE 1: see the module docs.
#[tokio::test]
async fn an_aws_integration_is_stored_only_when_it_names_an_identity_to_call_as() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "integration-role-rules").await;
    for row in &role_rows() {
        assert_row(&gateway, &api, &root, row).await;
    }
}

/// RULE 2: see the module docs.
#[tokio::test]
async fn an_http_integration_is_stored_only_when_its_host_can_be_resolved() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "integration-endpoint-rules").await;
    for row in &endpoint_rows() {
        assert_row(&gateway, &api, &root, row).await;
    }
}
