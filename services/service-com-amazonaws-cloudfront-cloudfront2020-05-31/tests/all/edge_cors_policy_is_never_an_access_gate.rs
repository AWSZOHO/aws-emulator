// SPDX-License-Identifier: CC0-1.0

//! A CORS response headers policy is no ACCESS GATE: what it decides is which
//! `Access-Control-*` headers an answer carries, and nothing about whether the request is
//! served.
//!
//! RULE: a response headers policy's `CorsConfig` "is used for cross-origin resource sharing
//! (CORS). CloudFront adds these headers to HTTP responses that it sends", and
//! `AccessControlAllowOrigins` is "a list of origins (domain names) that CloudFront can use as
//! the value for the `Access-Control-Allow-Origin` HTTP response header" — so the configuration
//! selects the headers an answer CARRIES and decides neither its status nor its body.
//! CloudFront reads a viewer's `Origin` for nothing. Three consequences this suite pins, none
//! of them asserted anywhere yet:
//!
//! * `AccessControlAllowMethods` answers the PREFLIGHT and gates no actual request. A read
//!   whose method that list does not name at all is served exactly as one it names, with the
//!   same group on the answer — the list is about what a browser may do next, not about what
//!   this request may do.
//! * A method outside `AccessControlAllowMethods` is signalled on a PREFLIGHT's answer by its
//!   ABSENCE from `Access-Control-Allow-Methods`: the preflight is answered the methods the
//!   configuration names whichever method it asked about, and is never refused for asking.
//! * The only viewer request the edge refuses here is one the BEHAVIOUR's own `AllowedMethods`
//!   does not list, and that refusal is CloudFront's own page under `X-Cache: Error from
//!   cloudfront` — never the CONTROL plane's `<ErrorResponse>` serialization, which is this
//!   API's own envelope and no part of what a viewer data plane emits. That answer reaches no
//!   origin, so the whole of it is CloudFront's own to judge.
//!
//! Every row is driven at the address the distribution PUBLISHES, dialled on a socket, which is
//! what a viewer handed that name does, and stating nothing but an `Origin` — the client the
//! behaviour is recorded for: a server-side fetch, a proxy, a webview or a test harness, none
//! of which states `Sec-Fetch-Site`. The reads are then repeated at this emulator's own
//! endpoint, where the same plane answers a request stating the published name as its host, as
//! the request a BROWSER sends from the page's own site (`Sec-Fetch-Site: same-origin`) — the
//! emulator's own front door is what decides which browser-classified requests that endpoint
//! serves at all, which is a property of this emulator rather than of CloudFront
//! ([`crate::edge_response_headers_policy`] is its subject) — and the two answers are compared,
//! so the group a policy decides is the same wherever the plane is reached.
//!
//! The staged shape — a private bucket behind an origin access control, the CORS policy, the
//! distribution and the wait for the clock to deploy it — is
//! [`crate::edge_cors_policy_never_refuses_a_viewer`]'s, whose own rows cover the origins a
//! policy names and does not name; the dial and the reading of an answer are
//! [`crate::edge_lambda_url_origin`]'s. Both are reused rather than copied: what this suite adds
//! is the methods half of the rule and the representation of the one refusal.

use crate::edge_cors_policy_never_refuses_a_viewer::{
    staged, stored, Staged, CORS_PREFIX, ERROR, FOREIGN, GRANTED, METHOD_NOT_ALLOWED_DETAIL,
    OBJECTS,
};
use crate::edge_lambda_url_origin::Answered;

/// The envelope the CONTROL plane serializes an error in: an `<ErrorResponse>` under this API's
/// own namespace. The refusal CloudFront itself makes never carries it.
const CONTROL_PLANE_ENVELOPE: &str = "<ErrorResponse";

/// The error code this emulator's own front door refuses a request it reads as a browser's
/// with. No answer of this plane is it: CloudFront refuses no request for an `Origin`.
const NOT_A_VIEWER_REFUSAL: &str = "AccessDenied";

/// The CORS response headers a row reads off an answer.
const ALLOW_ORIGIN: &str = "access-control-allow-origin";
const ALLOW_METHODS: &str = "access-control-allow-methods";

/// The header a browser asks a preflight with: "the `Access-Control-Request-Method` request
/// header is used by browsers when issuing a preflight request, to let the server know which
/// HTTP method will be used when the actual request is made".
const ASKS_FOR: &str = "access-control-request-method";

/// What a BROWSER states on a request it sends from the page's own origin, which is what this
/// emulator's own endpoint serves a browser-classified request for.
const SAME_ORIGIN: (&str, &str) = ("sec-fetch-site", "same-origin");

/// The methods one staged policy's `AccessControlAllowMethods` names, as the header lists them:
/// `READ_METHODS` names the method the read rows use, `WRITE_METHODS` names no read method at
/// all — so a row proves a read is served whether or not that list names its method.
const READ_METHODS: [&str; 2] = ["GET", "HEAD"];
const WRITE_METHODS: [&str; 1] = ["PUT"];

/// The methods as `Access-Control-Allow-Methods` lists them.
fn listed(methods: &[&str]) -> String {
    methods.join(", ")
}

/// What no answer of this plane may be, whichever address served it: this emulator's own
/// refusal of a request it read as a browser's from another site.
fn assert_is_no_cross_site_refusal(case: &str, answer: &Answered) {
    assert!(
        !answer.body.contains(NOT_A_VIEWER_REFUSAL),
        "case {case:?}: expected no {NOT_A_VIEWER_REFUSAL:?} refusal of a viewer request, got \
         status {} with {:?} (headers {:?})",
        answer.status,
        answer.body,
        answer.stated_headers()
    );
}

/// The names of every CORS header `answer` carries, which is the whole of what the policy
/// decides: a row whose origin the policy does not name must carry none of them.
fn cors_headers(answer: &Answered) -> Vec<String> {
    answer
        .stated_headers()
        .into_iter()
        .map(|(name, _value)| name)
        .filter(|name| name.starts_with(CORS_PREFIX))
        .collect()
}

/// The CORS group on one answer: the viewer's own origin as the allowed one and the rest of the
/// group the configuration states, or no `Access-Control-*` header at all.
fn assert_group(case: &str, answer: &Answered, allow_origin: Option<&str>) {
    match allow_origin {
        Some(granted) => {
            assert_eq!(
                answer.stated(ALLOW_ORIGIN).as_deref(),
                Some(granted),
                "case {case:?}: expected the viewer's own origin as the allowed one, got {:?} \
                 (every header {:?})",
                answer.stated(ALLOW_ORIGIN),
                answer.stated_headers()
            );
            // The rest of the group the configuration states, so a granted row is granted the
            // whole group rather than one header of it.
            for (name, value) in [
                ("access-control-allow-credentials", "true"),
                ("access-control-expose-headers", "x-amz-cf-id"),
            ] {
                assert_eq!(
                    answer.stated(name).as_deref(),
                    Some(value),
                    "case {case:?}: expected {name:?} to be {value:?}, got {:?} (every header \
                     {:?})",
                    answer.stated(name),
                    answer.stated_headers()
                );
            }
        }
        None => assert!(
            cors_headers(answer).is_empty(),
            "case {case:?}: expected an answer carrying no CORS header at all, got {:?} (every \
             header {:?})",
            cors_headers(answer),
            answer.stated_headers()
        ),
    }
}

/// One viewer READ: the method it uses, the `Origin` it states (if any), the object it asks for
/// and the value the answer's `Access-Control-Allow-Origin` must carry — `None` where the
/// answer must carry no `Access-Control-*` header at all.
struct Read {
    case: &'static str,
    method: &'static str,
    origin: Option<&'static str>,
    key: &'static str,
    allow_origin: Option<&'static str>,
}

/// The read rows, which are the same whichever methods the policy names: what the CORS group
/// decides is read off the answer, and whether the read is served is not the policy's to decide.
const READS: [Read; 5] = [
    Read {
        case: "a GET from the origin the policy names",
        method: "GET",
        origin: Some(GRANTED),
        key: OBJECTS[0].0,
        allow_origin: Some(GRANTED),
    },
    Read {
        case: "a GET from an origin the policy does not name",
        method: "GET",
        origin: Some(FOREIGN),
        key: OBJECTS[0].0,
        allow_origin: None,
    },
    Read {
        case: "a GET stating no origin at all, which is no CORS request",
        method: "GET",
        origin: None,
        key: OBJECTS[1].0,
        allow_origin: None,
    },
    Read {
        case: "a GET for the second object from the origin the policy names",
        method: "GET",
        origin: Some(GRANTED),
        key: OBJECTS[1].0,
        allow_origin: Some(GRANTED),
    },
    Read {
        case: "a HEAD from the origin the policy names",
        method: "HEAD",
        origin: Some(GRANTED),
        key: OBJECTS[0].0,
        allow_origin: Some(GRANTED),
    },
];

/// Drive every read row at the address the distribution published, then the same read at this
/// emulator's own endpoint as a browser sends it from the page's own site, and assert both.
async fn assert_reads_are_served(staged: &Staged, named_methods: &[&str]) {
    for row in &READS {
        let case = format!("{} ({} named)", row.case, listed(named_methods));
        let headers: Vec<(&str, &str)> = row
            .origin
            .map(|origin| vec![("origin", origin)])
            .unwrap_or_default();
        let path = format!("/{}", row.key);

        let answer = Answered::of_stating(&case, &staged.domain, row.method, &path, &headers).await;
        assert_is_no_cross_site_refusal(&case, &answer);
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected the object to be served, got {} (headers {:?}, body {:?})",
            answer.status,
            answer.stated_headers(),
            answer.body
        );
        // The entity is the ORIGIN's object, byte for byte — the policy wrote no part of it. A
        // `HEAD` carries no entity to compare, so its row stands on the headers alone.
        if row.method == "GET" {
            assert_eq!(
                answer.body,
                stored(row.key),
                "case {case:?}: expected the stored object's bytes, got {:?}",
                answer.body
            );
        }
        assert_group(&case, &answer, row.allow_origin);
        // What a PREFLIGHT asks about is never on an actual request's answer, whatever the
        // configuration's `AccessControlAllowMethods` names.
        assert_eq!(
            answer.stated(ALLOW_METHODS),
            None,
            "case {case:?}: expected no {ALLOW_METHODS:?} on an actual request's answer, got \
             {:?}",
            answer.stated(ALLOW_METHODS)
        );

        // And the same read at this emulator's own endpoint, under the name the distribution
        // published: one data plane, one answer.
        let mut stated = headers.clone();
        stated.push(SAME_ORIGIN);
        let endpoint = format!("{case} at this emulator's endpoint");
        let through = Answered::through(
            &staged.router,
            &endpoint,
            &staged.domain,
            row.method,
            &path,
            &stated,
        )
        .await;
        assert_is_no_cross_site_refusal(&endpoint, &through);
        assert_eq!(
            (through.status, through.stated(ALLOW_ORIGIN)),
            (answer.status, answer.stated(ALLOW_ORIGIN)),
            "case {endpoint:?}: answered {} / {:?} where the published address answered {} / \
             {:?}",
            through.status,
            through.stated(ALLOW_ORIGIN),
            answer.status,
            answer.stated(ALLOW_ORIGIN)
        );
        assert_eq!(
            through.body, answer.body,
            "case {endpoint:?}: served {:?} where the published address served {:?}",
            through.body, answer.body
        );
    }
}

// ---------------------------------------------------------------------------
// A read is served whatever the configuration's methods list names
// ---------------------------------------------------------------------------

/// Every read is served the object where the policy's `AccessControlAllowMethods` names the
/// read's own method.
#[tokio::test]
async fn a_read_is_served_where_the_configuration_names_its_method() {
    let staged = staged(
        "cors-gate-reads",
        "cors-gate-reads-origin",
        &[GRANTED],
        &READ_METHODS,
    )
    .await;
    assert_reads_are_served(&staged, &READ_METHODS).await;
}

/// And the same reads, with the same group on each answer, where that list names NO read method
/// at all: it answers a preflight and gates nothing.
#[tokio::test]
async fn a_read_is_served_even_where_the_configuration_names_no_read_method() {
    let staged = staged(
        "cors-gate-writes",
        "cors-gate-writes-origin",
        &[GRANTED],
        &WRITE_METHODS,
    )
    .await;
    assert_reads_are_served(&staged, &WRITE_METHODS).await;
}

// ---------------------------------------------------------------------------
// The preflight: the methods list is answered, never enforced
// ---------------------------------------------------------------------------

/// A preflight is answered the methods the configuration NAMES, whichever method it asked
/// about: a method outside `AccessControlAllowMethods` is signalled by its absence from
/// `Access-Control-Allow-Methods`, and the preflight is not refused for asking.
#[tokio::test]
async fn a_preflight_signals_a_method_the_configuration_omits_by_leaving_it_out() {
    // Both configurations answer the same question, so the rows span what each list names and
    // what it omits: the methods asked about are one the reading list names, one only the
    // writing list names, and one neither names.
    for (reference, bucket, methods) in [
        (
            "cors-gate-preflight-read",
            "cors-gate-preflight-read-origin",
            &READ_METHODS[..],
        ),
        (
            "cors-gate-preflight-write",
            "cors-gate-preflight-write-origin",
            &WRITE_METHODS[..],
        ),
    ] {
        let staged = staged(reference, bucket, &[GRANTED], methods).await;
        for asked in ["GET", "PUT", "DELETE"] {
            let case = format!("a preflight asking about {asked} answered by {methods:?}");
            let answer = Answered::of_stating(
                &case,
                &staged.domain,
                "OPTIONS",
                &format!("/{}", OBJECTS[0].0),
                &[("origin", GRANTED), (ASKS_FOR, asked)],
            )
            .await;
            assert_is_no_cross_site_refusal(&case, &answer);
            assert_ne!(
                answer.status, 403,
                "case {case:?}: a preflight is answered, never refused for the method it asks \
                 about, got {} (headers {:?}, body {:?})",
                answer.status,
                answer.stated_headers(),
                answer.body
            );
            assert_eq!(
                answer.stated(ALLOW_METHODS).as_deref(),
                Some(listed(methods).as_str()),
                "case {case:?}: expected the configured methods, got {:?} (every header {:?})",
                answer.stated(ALLOW_METHODS),
                answer.stated_headers()
            );
            assert_eq!(
                answer.stated(ALLOW_ORIGIN).as_deref(),
                Some(GRANTED),
                "case {case:?}: expected the asking origin to be allowed, got {:?} (every \
                 header {:?})",
                answer.stated(ALLOW_ORIGIN),
                answer.stated_headers()
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The one refusal that is CloudFront's, in CloudFront's own words
// ---------------------------------------------------------------------------

/// The only viewer request refused is one the BEHAVIOUR's own `AllowedMethods` does not list,
/// and it is refused with CloudFront's own page rather than with the control plane's error
/// envelope — whatever the CORS configuration says about that method.
#[tokio::test]
async fn the_only_refusal_is_the_behaviours_own_and_it_is_cloudfronts_own_page() {
    let staged = staged(
        "cors-gate-method",
        "cors-gate-method-origin",
        &[GRANTED],
        // The configuration names `PUT` among the methods a preflight may be told about, which
        // is no permission for the behaviour to serve one.
        &WRITE_METHODS,
    )
    .await;
    let key = OBJECTS[0].0;
    let path = format!("/{key}");

    // Every method the staged behaviour's `AllowedMethods` leaves out — the rest of the model's
    // `Method` enum beside the `GET`/`HEAD`/`OPTIONS` it lists
    // (`smithy_query(query="shape", shape="Method")`).
    for method in ["POST", "PUT", "PATCH", "DELETE"] {
        let case = format!("{method}, which the behaviour does not allow");
        let answer =
            Answered::of_stating(&case, &staged.domain, method, &path, &[("origin", GRANTED)])
                .await;
        assert_is_no_cross_site_refusal(&case, &answer);
        assert_eq!(
            answer.status, 403,
            "case {case:?}: expected CloudFront's own refusal of the method, got {} (headers \
             {:?}, body {:?})",
            answer.status,
            answer.stated_headers(),
            answer.body
        );
        assert_eq!(
            answer.stated("x-cache").as_deref(),
            Some(ERROR),
            "case {case:?}: expected X-Cache {ERROR:?}, got {:?} (every header {:?})",
            answer.stated("x-cache"),
            answer.stated_headers()
        );
        assert!(
            answer.body.contains(METHOD_NOT_ALLOWED_DETAIL),
            "case {case:?}: expected CloudFront's own page naming the method, got {:?}",
            answer.body
        );
        // The refusal reached no origin, so the whole of this answer is CloudFront's own: it
        // carries no serialization of this API's control plane at all.
        assert!(
            !answer.body.contains(CONTROL_PLANE_ENVELOPE),
            "case {case:?}: a refusal CloudFront made is its own page, never the control \
             plane's envelope, got {:?}",
            answer.body
        );
        assert!(
            !answer.body.contains(stored(key)),
            "case {case:?}: a refusal CloudFront produced must carry none of the object's \
             bytes, got {:?}",
            answer.body
        );
    }

    // And the read the refusals surround is still served, with its group.
    let case = "a GET after the refused methods";
    let answer =
        Answered::of_stating(case, &staged.domain, "GET", &path, &[("origin", GRANTED)]).await;
    assert_eq!(
        (answer.status, answer.body.as_str()),
        (200, stored(key)),
        "case {case:?}: expected the object to still be served, got {} with {:?}",
        answer.status,
        answer.body
    );
    assert_group(case, &answer, Some(GRANTED));
}
