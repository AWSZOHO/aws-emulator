// SPDX-License-Identifier: CC0-1.0

//! How this endpoint answers a request it cannot AUTHENTICATE, driven end to end over the
//! `awsQuery` wire with request authentication ON — the configuration the emulator serves
//! traffic in — through the same `MultiServiceRouter` the production router builds.
//!
//! THE RULE UNDER TEST, in two halves that are one rule: a request arriving in this protocol's
//! own wire form (a `POST` of a form-urlencoded body to the root path) is this endpoint's to
//! answer whenever nothing in it names ANOTHER service — which is how a conforming client
//! reaches this emulator, since the emulator answers on an address rather than on any
//! service's DNS name and a caller holding no credential sends no credential scope to be
//! routed by — and an authentication failure of such a request is answered by THIS service's
//! front door, in its own `awsQuery` error envelope (HTTP 403, `Content-Type: text/xml`, an
//! `<ErrorResponse>` whose `<Error>` carries `<Type>Sender</Type>` and the class AWS names for
//! that failure, beside the envelope's `<RequestId>`), never as a server fault and never in
//! another protocol's envelope.
//!
//! WHICH class follows from WHAT the request presented: a request presenting no SigV4
//! credential at all presented nothing to resolve and is told its authentication token is
//! MISSING, while one presenting a credential this emulator cannot resolve is told that
//! credential is invalid. Neither is the authorization denial a RESOLVED principal gets for an
//! action its policies do not permit: a client branches on the code, and collapsing the three
//! sends an operator to debug policy when the credential chain is what came up empty.
//!
//! The rows differ along what the rule generalises over: WHICH operation is called (two
//! serverless-cache writes, a read, a cluster create, a delete and a tagging call), HOW the
//! request presents itself (no `Authorization` header, a header naming another authentication
//! scheme, a credential nothing issued, and — the control — a request genuinely signed with
//! the credential this process published), and WHERE it is addressed (the loopback address in
//! either family, which names no service, and this service's own regional endpoint host).
//!
//! The claim half is also tabled over the request forms around the wire form, so what this
//! endpoint takes on is no wider than that form: another service's request, another method,
//! another path and another media type are left exactly where they were.
//!
//! Amazon SimpleDB and AWS STS are mounted beside this service because they publish the SAME
//! query wire form: a request that names no service is claimed by all three, and the one that
//! SERVES it must be the one whose model names an operation for the body's `Action`.

use std::sync::Arc;

use emulator_server::request_authentication::SigV4Authenticator;
use service_com_amazonaws_elasticache_amazonelasticachev9::EmulatedService;
use smithy_server_runtime::{MultiServiceRouter, Service};

/// This service's SigV4 signing name and the API version an `awsQuery` client sends beside
/// `Action` (`smithy_query(query="service_info")`: sigv4Name `elasticache`, version
/// `2015-02-02`).
const SIGNING_NAME: &str = "elasticache";
const API_VERSION: &str = "2015-02-02";

/// The Region every call below is made in, and this service's regional endpoint host.
const REGION: &str = "us-east-1";
const ENDPOINT_HOST: &str = "elasticache.us-east-1.amazonaws.com";

/// The address a client pointed at this emulator reaches it on, in both families: an address
/// names no service, which is why such a request has only its wire form to be claimed by.
const LOOPBACK_HOST: &str = "127.0.0.1:9297";
const LOOPBACK_HOST_V6: &str = "[::1]:9297";

/// The media type an AWS Query API request carries its body in.
const FORM_CONTENT_TYPE: &str = "application/x-www-form-urlencoded";

/// The status an authentication failure travels with, and the media type this service's error
/// envelope is served as.
const REFUSED_STATUS: u16 = 403;
const XML_CONTENT_TYPE: &str = "text/xml";

/// The fault class an `awsQuery` error envelope states for a client's own failure.
const SENDER_FAULT: &str = "Sender";

/// The class and the fixed sentence AWS answers a request that presented NO credential with.
/// Spelled out here so the wire-visible values are pinned by the test rather than read back
/// out of the code under test.
const MISSING_CREDENTIAL_CODE: &str = "MissingAuthenticationToken";
const MISSING_CREDENTIAL_MESSAGE: &str = "Request is missing Authentication Token";

/// The class and the fixed sentence it answers a credential that resolves to nothing with.
const UNRESOLVED_CREDENTIAL_CODE: &str = "InvalidClientTokenId";
const UNRESOLVED_CREDENTIAL_MESSAGE: &str = "The security token included in the request is invalid.";

/// The authorization denial, which no row here may be answered: it is what a RESOLVED
/// principal gets for an action its policies do not permit, and none of these requests ever
/// named a principal whose policies could be read.
const AUTHORIZATION_DENIAL: &str = "AccessDenied";

/// How a request presents itself to the authentication layer.
#[derive(Clone, Copy, Debug)]
enum Presentation {
    /// No `Authorization` header at all, which is no SigV4 presentation.
    Unsigned,
    /// A header naming another authentication scheme, which presents no AWS signature either.
    AnotherScheme,
    /// A well-formed SigV4 presentation naming an access key id nothing ever issued.
    UnknownCredential,
    /// Genuinely signed with the credential this process published.
    Signed,
}

/// A router serving this service with request authentication ON, beside the two wire-form
/// peers that publish the same AWS Query API form, and the account's own published credential
/// — the one credential a signed row is signed with.
fn authenticating_emulator() -> (MultiServiceRouter, (String, String)) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    let published = SigV4Authenticator::minted_credentials()
        .expect("turning request authentication on publishes this process's keys");
    (
        router,
        (
            published.access_key_id.clone(),
            published.secret_access_key.clone(),
        ),
    )
}

/// What one call answered: the status, the `Content-Type` and the body as it arrived.
struct Answer {
    status: u16,
    content_type: String,
    body: String,
}

impl Answer {
    /// The text of the FIRST `<name>` element of the document, or `None` when it carries none.
    fn element(&self, name: &str) -> Option<&str> {
        let open = format!("<{name}>");
        let close = format!("</{name}>");
        let start = self.body.find(&open)? + open.len();
        let end = self.body[start..].find(&close)? + start;
        Some(&self.body[start..end])
    }
}

/// Dispatch `action` with no parameters beyond `Version`, presented as `presentation` says and
/// addressed to `host`.
async fn call(
    router: &MultiServiceRouter,
    credential: &(String, String),
    presentation: Presentation,
    host: &str,
    action: &str,
    parameters: &[(&str, &str)],
) -> Answer {
    let mut body = format!("Action={action}&Version={API_VERSION}");
    for (name, value) in parameters {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(value);
    }
    let mut builder = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", host)
        .header("content-type", FORM_CONTENT_TYPE);
    builder = match presentation {
        Presentation::AnotherScheme => builder.header("authorization", "Basic YWxpY2U6c2VjcmV0"),
        Presentation::UnknownCredential => builder.header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{SIGNING_NAME}/\
                 aws4_request, SignedHeaders=host, Signature=deadbeef"
            ),
        ),
        Presentation::Unsigned | Presentation::Signed => builder,
    };
    let mut request = builder
        .body(body.into_bytes())
        .expect("the request is well formed");
    if matches!(presentation, Presentation::Signed) {
        service_common::in_process_sigv4::sign_in_process_request_as(
            &mut request,
            SIGNING_NAME,
            REGION,
            &credential.0,
            &credential.1,
        )
        .await
        .expect("the request signs");
    }
    let (parts, payload) = request.into_parts();
    let response = router
        .dispatch(http::Request::from_parts(parts, bytes::Bytes::from(payload)))
        .await;
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let body = String::from_utf8_lossy(&response.into_body()).into_owned();
    Answer {
        status,
        content_type,
        body,
    }
}

/// The signed operations a row calls, each with a request the wire form carries: one per kind
/// of call this control plane serves.
///
/// Every one of them is signed in the model — the service lists `aws.auth#sigv4` and no
/// operation of it carries an `@optionalAuth` override
/// (`smithy_query(query="digest")`) — so each must be refused for what the request presented
/// rather than served.
fn signed_operations() -> Vec<(&'static str, Vec<(&'static str, &'static str)>)> {
    vec![
        (
            "CreateServerlessCache",
            vec![
                ("ServerlessCacheName", "unsigned-probe"),
                ("Engine", "valkey"),
            ],
        ),
        (
            "ModifyServerlessCache",
            vec![("ServerlessCacheName", "unsigned-probe")],
        ),
        (
            "DescribeServerlessCaches",
            vec![("ServerlessCacheName", "unsigned-probe")],
        ),
        (
            "CreateCacheCluster",
            vec![
                ("CacheClusterId", "unsigned-probe"),
                ("CacheNodeType", "cache.t3.micro"),
            ],
        ),
        (
            "DeleteCacheSubnetGroup",
            vec![("CacheSubnetGroupName", "unsigned-probe")],
        ),
        (
            "AddTagsToResource",
            vec![(
                "ResourceName",
                "arn%3Aaws%3Aelasticache%3Aus-east-1%3A000000000000%3Acluster%3Aunsigned-probe",
            )],
        ),
    ]
}

/// RULE: a request this endpoint cannot authenticate is refused by THIS service's front door —
/// 403, `text/xml`, an `<ErrorResponse>` whose `<Error>` carries the Sender fault and the class
/// AWS names for what the request presented, beside the envelope's `<RequestId>` — whichever
/// operation it named and wherever it was addressed.
#[tokio::test]
async fn a_request_this_endpoint_cannot_authenticate_is_refused_in_its_own_envelope() {
    let (router, credential) = authenticating_emulator();

    // (the presentation, the class it is answered with, that class's fixed sentence)
    let presentations: [(Presentation, &str, &str); 3] = [
        (
            Presentation::Unsigned,
            MISSING_CREDENTIAL_CODE,
            MISSING_CREDENTIAL_MESSAGE,
        ),
        (
            Presentation::AnotherScheme,
            MISSING_CREDENTIAL_CODE,
            MISSING_CREDENTIAL_MESSAGE,
        ),
        (
            Presentation::UnknownCredential,
            UNRESOLVED_CREDENTIAL_CODE,
            UNRESOLVED_CREDENTIAL_MESSAGE,
        ),
    ];

    for (action, parameters) in signed_operations() {
        for host in [LOOPBACK_HOST, LOOPBACK_HOST_V6, ENDPOINT_HOST] {
            for (presentation, code, message) in presentations {
                let case = format!("{action} {presentation:?} at {host}");
                let answer =
                    call(&router, &credential, presentation, host, action, &parameters).await;
                assert_eq!(
                    answer.status, REFUSED_STATUS,
                    "case {case:?}: an authentication failure is HTTP {REFUSED_STATUS}, got {} \
                     with {:?}",
                    answer.status, answer.body
                );
                assert_eq!(
                    answer.content_type, XML_CONTENT_TYPE,
                    "case {case:?}: this service answers in XML, got {:?} with {:?}",
                    answer.content_type, answer.body
                );
                assert_eq!(
                    (
                        answer.element("Type"),
                        answer.element("Code"),
                        answer.element("Message")
                    ),
                    (Some(SENDER_FAULT), Some(code), Some(message)),
                    "case {case:?}: expected the {code} envelope with AWS's own wording, got {:?}",
                    answer.body
                );
                assert_ne!(
                    answer.element("Code"),
                    Some(AUTHORIZATION_DENIAL),
                    "case {case:?}: an authentication failure must not be answered as an \
                     authorization denial, got {:?}",
                    answer.body
                );
                assert!(
                    answer
                        .element("RequestId")
                        .is_some_and(|id| !id.is_empty()),
                    "case {case:?}: the envelope names the request it answers, got {:?}",
                    answer.body
                );
            }

            // The control: the same call, genuinely signed with the credential this process
            // published, is served — so every row above was refused for what it presented and
            // not because the operation refuses everything.
            let case = format!("{action} signed at {host}");
            let answer = call(
                &router,
                &credential,
                Presentation::Signed,
                host,
                action,
                &parameters,
            )
            .await;
            assert_ne!(
                answer.status, REFUSED_STATUS,
                "case {case:?}: a signed call must not be refused authentication, got {:?}",
                answer.body
            );
            for refused in [MISSING_CREDENTIAL_CODE, UNRESOLVED_CREDENTIAL_CODE] {
                assert_ne!(
                    answer.element("Code"),
                    Some(refused),
                    "case {case:?}: a signed call must not be told its credential is missing or \
                     unknown, got {} with {:?}",
                    answer.status,
                    answer.body
                );
            }
        }
    }
}

/// The request forms the claim is tabled over: what each row writes on the wire.
struct ClaimRow {
    case: &'static str,
    method: &'static str,
    path: &'static str,
    host: &'static str,
    content_type: Option<&'static str>,
    authorization: Option<&'static str>,
    target: Option<&'static str>,
    claimed: bool,
}

/// RULE, the claim half: this endpoint takes on a request in the AWS Query API's own wire form
/// — a `POST` of a form-encoded body to the root path — whose signals name this service or no
/// service at all, and takes on nothing else.
///
/// The rows differ along what the rule generalises over: the signal that names a service (a
/// credential scope, the endpoint host, an `X-Amz-Target`, and none at all), and each part of
/// the wire form (the method, the path, the media type).
#[test]
fn the_claim_is_the_query_wire_form_and_no_wider() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let service = EmulatedService::new(engine);

    let rows = [
        ClaimRow {
            case: "an unsigned query request on the loopback address",
            method: "POST",
            path: "/",
            host: LOOPBACK_HOST,
            content_type: Some(FORM_CONTENT_TYPE),
            authorization: None,
            target: None,
            claimed: true,
        },
        ClaimRow {
            case: "the same on the IPv6 loopback address",
            method: "POST",
            path: "/",
            host: LOOPBACK_HOST_V6,
            content_type: Some(FORM_CONTENT_TYPE),
            authorization: None,
            target: None,
            claimed: true,
        },
        ClaimRow {
            case: "an unsigned query request on this service's own endpoint",
            method: "POST",
            path: "/",
            host: ENDPOINT_HOST,
            content_type: Some(FORM_CONTENT_TYPE),
            authorization: None,
            target: None,
            claimed: true,
        },
        ClaimRow {
            case: "a request signed for this service",
            method: "POST",
            path: "/",
            host: LOOPBACK_HOST,
            content_type: Some(FORM_CONTENT_TYPE),
            authorization: Some(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/elasticache/\
                 aws4_request, SignedHeaders=host, Signature=00",
            ),
            target: None,
            claimed: true,
        },
        ClaimRow {
            case: "a request signed for another service",
            method: "POST",
            path: "/",
            host: LOOPBACK_HOST,
            content_type: Some(FORM_CONTENT_TYPE),
            authorization: Some(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/sts/aws4_request, \
                 SignedHeaders=host, Signature=00",
            ),
            target: None,
            claimed: false,
        },
        ClaimRow {
            case: "an unsigned request on another service's endpoint",
            method: "POST",
            path: "/",
            host: "sts.us-east-1.amazonaws.com",
            content_type: Some(FORM_CONTENT_TYPE),
            authorization: None,
            target: None,
            claimed: false,
        },
        ClaimRow {
            case: "an unsigned request naming another service in a target header",
            method: "POST",
            path: "/",
            host: LOOPBACK_HOST,
            content_type: Some(FORM_CONTENT_TYPE),
            authorization: None,
            target: Some("DynamoDB_20120810.PutItem"),
            claimed: false,
        },
        ClaimRow {
            case: "another method",
            method: "GET",
            path: "/",
            host: LOOPBACK_HOST,
            content_type: Some(FORM_CONTENT_TYPE),
            authorization: None,
            target: None,
            claimed: false,
        },
        ClaimRow {
            case: "another path",
            method: "POST",
            path: "/2015-02-02/caches",
            host: LOOPBACK_HOST,
            content_type: Some(FORM_CONTENT_TYPE),
            authorization: None,
            target: None,
            claimed: false,
        },
        ClaimRow {
            case: "another media type",
            method: "POST",
            path: "/",
            host: LOOPBACK_HOST,
            content_type: Some("application/x-amz-json-1.1"),
            authorization: None,
            target: None,
            claimed: false,
        },
        ClaimRow {
            case: "no media type at all",
            method: "POST",
            path: "/",
            host: LOOPBACK_HOST,
            content_type: None,
            authorization: None,
            target: None,
            claimed: false,
        },
    ];

    for row in rows {
        let mut builder = http::Request::builder()
            .method(row.method)
            .uri(row.path)
            .header("host", row.host);
        if let Some(content_type) = row.content_type {
            builder = builder.header("content-type", content_type);
        }
        if let Some(authorization) = row.authorization {
            builder = builder.header("authorization", authorization);
        }
        if let Some(target) = row.target {
            builder = builder.header("x-amz-target", target);
        }
        let (parts, ()) = builder.body(()).expect("the request is well formed").into_parts();
        let claimed = service.can_handle(&parts);
        assert_eq!(
            claimed, row.claimed,
            "case {:?}: expected this service to claim it == {}, got {claimed}",
            row.case, row.claimed
        );
    }
}

/// RULE, the narrowness the claim rests on, over the whole router: a request this endpoint does
/// not claim is nobody's, so it is answered as the unknown route it is rather than by this
/// service — the honest answer the claim must not take from it.
#[tokio::test]
async fn a_request_outside_the_wire_form_is_claimed_by_nobody() {
    let (router, _) = authenticating_emulator();
    let request = http::Request::builder()
        .method("GET")
        .uri("/")
        .header("host", LOOPBACK_HOST)
        .body(bytes::Bytes::new())
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(&response.into_body()).into_owned();
    assert_eq!(
        status, 404,
        "a request no service claims is answered as the unknown route it is, got {status} with \
         {body:?}"
    );
    assert!(
        !body.contains(MISSING_CREDENTIAL_CODE),
        "a request this endpoint does not claim must not be answered by it, got {body:?}"
    );
}
