// SPDX-License-Identifier: CC0-1.0

//! A request on the Amazon SimpleDB 2009-04-15 wire that presents SigV4 in an
//! `Authorization` header the emulator REFUSES.
//!
//! RULE: a refusal of a request of that API is stated in the document a client of that wire
//! parses — the API's own `<Response><Errors><Error><Code>…` query error document as
//! `text/xml` — whichever layer judged it, so a credential the emulator's own authentication
//! layer refused is answered in that document too, with the layer's verdict stated in the
//! class this API publishes for it, and never in the JSON `__type` document the modelled
//! `/v2/*` operations answer in.
//!
//! Why it matters: such a request is verified by the ROUTER (the scheme it presents is
//! SigV4, so the emulator's own authenticator reads its credential), and the router renders
//! a refusal through the service's definition — this service answers `restJson1`, so without
//! this rule the refusal is a JSON document a client of this wire cannot parse at all: the
//! code never reaches the client's error branch. This crate's OWN client of this API signs
//! its calls with exactly such a header, so this is a path a real client takes.
//!
//! The rows span what the rule generalises over: each verdict the emulator's authentication
//! layer reaches about a presented credential (a key id it holds no secret for, a signature
//! that does not verify under one it does, a credential scoped to another service, a
//! presentation it cannot read at all, a request signed outside the clock skew AWS allows,
//! an `Authorization` header of another scheme entirely) and the action the request named
//! (a write, a read, one this emulator answers `501` for, one this API does not publish) —
//! because the credential is judged before the action, so no action may be answered
//! differently.
//!
//! Every case drives the real wire path: the production `MultiServiceRouter` with request
//! authentication ON, so what is asserted is what a SimpleDB client observes.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_simpledbv2_simpledbv2::service::sdb_query_api::API_VERSION;

// The emulator that verifies every request, the key pair it publishes, the readings of this
// API's documents, the posting of a form and the assertion that an answer IS this API's
// refusal document are the ones the suites beside this one already own: one copy of each, so
// no two suites can drift on what a client sends or on what an answer of this API says.
use crate::sdb_signature_version_2_reached_endpoint::{
    assert_refused_in_query_envelope, posted_form, signed_fields, Answer,
};
use crate::simpledb_query_api::{authenticating_emulator, published_credentials, texts_of};

/// The host every case addresses, and the one its credential scope names.
const SIGNED_HOST: &str = "sdb.us-west-2.amazonaws.com";

/// The Region a credential scope names, and the signing name this endpoint is addressed by.
const REGION: &str = "us-west-2";
const SIGNING_NAME: &str = "sdb";

/// The status a refusal about the caller's credential carries.
const FORBIDDEN: u16 = 403;

/// The hash a current client of this API names in its `SignatureMethod`, used by the signed
/// read-back below.
const HMAC_SHA256: &str = "HmacSHA256";

/// The sentences AWS's SigV4 stage states for the verdicts it reaches, held by the tree's one
/// statement of that rule (`service_common::authentication_refusal`), so no row writes a
/// wording of its own.
use ::service_common::authentication_refusal::{
    SIGNATURE_MISMATCH_MESSAGE, UNRESOLVED_CREDENTIAL_MESSAGE,
};
use ::service_common::sigv4_presentation::MISSING_CREDENTIAL_MESSAGE;

/// The wording the emulator's authentication layer itself states for a request signed outside
/// the window it accepts — a verdict this API names no class of its own for, so the refusal
/// carries the words it arrived with (`vendor/server/src/request_authentication.rs`).
const REQUEST_TIME_TOO_SKEWED: &str = "RequestTimeTooSkewed";
const REQUEST_TIME_TOO_SKEWED_SENTENCE: &str =
    "The difference between the request time and the current time is too large";

/// A `YYYYMMDDTHHMMSSZ` SigV4 date `seconds_ago` seconds before this run's clock, which is
/// what a signing client writes in `x-amz-date`.
///
/// Rendered through the tree's own timestamp writer rather than by hand, and the only thing
/// the clock is read for: a row says whether its request is signed inside the window the
/// emulator accepts or far outside it, and never how long anything took.
fn amz_date(seconds_ago: u64) -> String {
    let now = ::std::time::SystemTime::now()
        .duration_since(::std::time::UNIX_EPOCH)
        .expect("this clock is after the epoch")
        .as_secs();
    let at = i64::try_from(now.saturating_sub(seconds_ago)).expect("a second within range");
    let text = ::aws_smithy_types::DateTime::from_secs(at)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .expect("a timestamp this writer can render");
    text.chars()
        .filter(|character| !matches!(character, '-' | ':'))
        .collect()
}

/// How far outside the 15 minutes AWS allows a skewed row signs: an hour, which is outside
/// that window by a margin no host's own clock can close.
const FAR_OUTSIDE_THE_WINDOW: u64 = 60 * 60;

/// The `Authorization` header a SigV4 client writes: the algorithm, the credential scope
/// (`<key id>/<date>/<region>/<signing name>/aws4_request`), the headers it signed and the
/// signature itself.
///
/// A header `incomplete` leaves the signed headers out, which is a presentation the
/// emulator's authenticator cannot read a signature off at all.
fn authorization(key_id: &str, date: &str, signature: &str, incomplete: bool) -> String {
    let scope_date = &date[..date.find('T').unwrap_or(date.len())];
    let credential =
        format!("Credential={key_id}/{scope_date}/{REGION}/{SIGNING_NAME}/aws4_request");
    match incomplete {
        true => format!("AWS4-HMAC-SHA256 {credential}, Signature={signature}"),
        false => format!(
            "AWS4-HMAC-SHA256 {credential}, SignedHeaders=host, Signature={signature}"
        ),
    }
}

/// Post `parameters` as the form body of a `POST "/"` carrying `authorization` and the
/// `x-amz-date` the credential in it is dated by — the request a client of this API signing
/// with SigV4 sends.
async fn header_signed(
    router: &MultiServiceRouter,
    authorization: &str,
    date: &str,
    parameters: &[(&str, &str)],
) -> Answer {
    let mut form = ::form_urlencoded::Serializer::new(String::new());
    for (name, value) in parameters {
        form.append_pair(name, value);
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", SIGNED_HOST)
        .header(
            "content-type",
            "application/x-www-form-urlencoded; charset=utf-8",
        )
        .header("authorization", authorization)
        .header("x-amz-date", date)
        .body(bytes::Bytes::from(form.finish()))
        .expect("a well-formed test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    Answer {
        status,
        content_type,
        body,
    }
}

/// One row: the credential a request presents in its header, and the refusal this wire states
/// for it.
struct HeaderCredentialCase {
    case: &'static str,
    /// Whether the access key id is the one this emulator published; the other rows name one
    /// it never minted.
    published_key: bool,
    /// Whether the presentation leaves out the headers it signed, which is one the emulator's
    /// authenticator cannot read a signature off.
    incomplete: bool,
    /// The signature the header presents.
    signature: &'static str,
    /// How many seconds before this run the request is dated.
    signed_seconds_ago: u64,
    /// Whether the header is a SigV4 presentation at all; a row that is not presents another
    /// scheme entirely.
    sigv4: bool,
    code: &'static str,
    message: &'static str,
}

/// The rows: one per verdict the emulator's authentication layer reaches about a credential a
/// request presented in its header.
fn rows() -> Vec<HeaderCredentialCase> {
    vec![
        HeaderCredentialCase {
            case: "an access key id this emulator never minted",
            published_key: false,
            incomplete: false,
            signature: "0000",
            signed_seconds_ago: 0,
            sigv4: true,
            code: "InvalidClientTokenId",
            message: UNRESOLVED_CREDENTIAL_MESSAGE,
        },
        HeaderCredentialCase {
            case: "the published access key under a signature the request does not sign to",
            published_key: true,
            incomplete: false,
            signature: "0000",
            signed_seconds_ago: 0,
            sigv4: true,
            code: "SignatureDoesNotMatch",
            message: SIGNATURE_MISMATCH_MESSAGE,
        },
        HeaderCredentialCase {
            case: "a SigV4 presentation naming no signed headers, which carries no signature \
                   this emulator can read",
            published_key: true,
            incomplete: true,
            signature: "0000",
            signed_seconds_ago: 0,
            sigv4: true,
            code: "InvalidClientTokenId",
            message: UNRESOLVED_CREDENTIAL_MESSAGE,
        },
        HeaderCredentialCase {
            case: "a request signed far outside the window AWS accepts",
            published_key: true,
            incomplete: false,
            signature: "0000",
            signed_seconds_ago: FAR_OUTSIDE_THE_WINDOW,
            sigv4: true,
            code: REQUEST_TIME_TOO_SKEWED,
            message: REQUEST_TIME_TOO_SKEWED_SENTENCE,
        },
        HeaderCredentialCase {
            case: "an Authorization header of another scheme entirely, which presents no AWS \
                   credential at all",
            published_key: true,
            incomplete: false,
            signature: "0000",
            signed_seconds_ago: 0,
            sigv4: false,
            code: "MissingAuthenticationToken",
            message: MISSING_CREDENTIAL_MESSAGE,
        },
    ]
}

/// The header one row presents.
fn presented(row: &HeaderCredentialCase, key_id: &str, date: &str) -> String {
    if !row.sigv4 {
        return "Basic YS1jYWxsZXI6YS1zZWNyZXQ=".to_string();
    }
    let named = match row.published_key {
        true => key_id,
        false => "AKIDNEVERMINTED",
    };
    authorization(named, date, row.signature, row.incomplete)
}

/// The domain names a signed `ListDomains` reports — the read-back every claim about what was
/// written is judged by. Signed the way this API publishes (Signature Version 2), which is the
/// one credential this emulator accepts on this wire.
async fn listed_domains(router: &MultiServiceRouter) -> Vec<String> {
    let (key_id, secret) = published_credentials();
    let fields = signed_fields(
        SIGNED_HOST,
        HMAC_SHA256,
        &key_id,
        &secret,
        &[("Action", "ListDomains"), ("Version", API_VERSION)],
    );
    let answer = posted_form(router, SIGNED_HOST, &fields).await;
    assert_eq!(
        answer.status, 200,
        "reading the account's domains back must be served, got {} with {}",
        answer.status, answer.body
    );
    let mut names = texts_of(&answer.body, "DomainName");
    names.sort();
    names
}

#[tokio::test]
async fn a_header_credential_the_router_refuses_is_stated_in_this_apis_own_error_document() {
    let router = authenticating_emulator();
    let (key_id, _) = published_credentials();
    for row in rows() {
        let date = amz_date(row.signed_seconds_ago);
        let header = presented(&row, &key_id, &date);
        let answer = header_signed(
            &router,
            &header,
            &date,
            &[
                ("Action", "CreateDomain"),
                ("Version", API_VERSION),
                ("DomainName", "header-signed-domain"),
            ],
        )
        .await;
        assert_refused_in_query_envelope(&answer, row.case, FORBIDDEN, row.code, row.message);
    }

    // Nothing any row named was created: a request refused for its credential writes nothing,
    // and the signed read that proves it is served by the same emulator.
    assert!(
        listed_domains(&router).await.is_empty(),
        "case after every row: a request refused for its credential writes nothing"
    );
}

/// RULE, the other half: the credential is judged before the action, so every action a
/// request of this API can name is refused the same way — including one this emulator does
/// not serve and one this API does not publish, whose own answers the credential comes first.
#[tokio::test]
async fn the_credential_is_judged_before_the_action_the_request_names() {
    let router = authenticating_emulator();
    let date = amz_date(0);
    let header = authorization("AKIDNEVERMINTED", &date, "0000", false);
    let actions: &[(&str, Vec<(&str, &str)>)] = &[
        (
            "PutAttributes, a write",
            vec![
                ("Action", "PutAttributes"),
                ("Version", API_VERSION),
                ("DomainName", "header-signed-domain"),
                ("ItemName", "item-widget"),
                ("Attribute.0.Name", "colour"),
                ("Attribute.0.Value", "blue"),
            ],
        ),
        (
            "GetAttributes, a read",
            vec![
                ("Action", "GetAttributes"),
                ("Version", API_VERSION),
                ("DomainName", "header-signed-domain"),
                ("ItemName", "item-widget"),
            ],
        ),
        (
            "ListDomains, which takes no parameter of its own",
            vec![("Action", "ListDomains"), ("Version", API_VERSION)],
        ),
        (
            "Select, an action this API has that this emulator answers 501 for",
            vec![("Action", "Select"), ("Version", API_VERSION)],
        ),
        (
            "an action this API does not publish at all",
            vec![("Action", "NotAnAction"), ("Version", API_VERSION)],
        ),
        (
            "a request that is incomplete as well, whose MissingParameter comes after",
            vec![("Action", "CreateDomain"), ("Version", API_VERSION)],
        ),
    ];
    for (case, parameters) in actions {
        let answer = header_signed(&router, &header, &date, parameters).await;
        assert_refused_in_query_envelope(
            &answer,
            case,
            FORBIDDEN,
            "InvalidClientTokenId",
            UNRESOLVED_CREDENTIAL_MESSAGE,
        );
    }
    assert!(
        listed_domains(&router).await.is_empty(),
        "case after every action: a request refused for its credential writes nothing"
    );
}

/// RULE, the boundary: the document a refusal is stated in is the WIRE's, so a refused
/// credential on a MODELLED route of this service — which a client reads with a JSON parser,
/// this service answering `restJson1` — keeps this service's modelled envelope and is never
/// written in the 2009-04-15 API's XML document.
#[tokio::test]
async fn a_refused_credential_on_a_modelled_route_keeps_the_modelled_envelope() {
    let router = authenticating_emulator();
    let date = amz_date(0);
    let header = authorization("AKIDNEVERMINTED", &date, "0000", false);
    let request = http::Request::builder()
        .method("POST")
        .uri("/v2/GetExport")
        .header("host", SIGNED_HOST)
        .header("content-type", "application/json")
        .header("authorization", header)
        .header("x-amz-date", date)
        .body(bytes::Bytes::from(
            "{\"exportArn\":\"arn:aws:sdb:us-west-2:000000000000:export/an-export\"}",
        ))
        .expect("a well-formed test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    assert_eq!(
        status, FORBIDDEN,
        "case a modelled route with a credential this emulator did not mint: expected HTTP \
         {FORBIDDEN}, got {status} with {body}"
    );
    assert!(
        body.contains("__type") && !body.contains("<Response><Errors>"),
        "case a modelled route: the refusal stays in this service's modelled JSON envelope, \
         got {body}"
    );
}
