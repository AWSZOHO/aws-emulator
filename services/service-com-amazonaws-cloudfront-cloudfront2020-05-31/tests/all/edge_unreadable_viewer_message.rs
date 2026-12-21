// SPDX-License-Identifier: CC0-1.0

//! WHO refused a viewer that never reached an origin: every answer the EDGE generates itself at
//! the address a distribution publishes, read off a socket.
//!
//! RULE: an answer CloudFront produced ITSELF names the edge in its `Server` response header —
//! the fixed value `CloudFront` — whatever the refusal was and whether it was decided before or
//! inside the data plane, so a client (or an operator reading a 4xx) can tell an EDGE refusal
//! from an answer the origin produced. That includes a viewer MESSAGE the edge could not read as
//! an HTTP request at all: a message whose request line, field lines or framing fields are no
//! readable HTTP request is refused with the client-error status for "malformed request syntax"
//! (RFC 9110 §15.5.1, and RFC 9112 §6.1 for a framing two fields state differently), and that
//! refusal is the edge's own answer — not the HTTP server's canned reply, which names nobody.
//!
//! The rows differ along WHAT the edge refused: the request line, the protocol, a field line, the
//! method, and each of the two fields that frame a body (a length that is no length, two lengths
//! that disagree, a length beside a transfer coding) — plus the refusals this address already
//! made about a readable request, so the rule is asserted over the whole class rather than over
//! the one malformation that was reported: a host the address does not serve, and a protocol
//! upgrade no distribution's edge serves. The second suite carries the same rule for a refusal
//! taken INSIDE the data plane, where the distribution's web ACL decided it.
//!
//! The positive control in the same suite: a well-formed viewer request on the same address is
//! answered by the ORIGIN, reported as a cache miss and carrying no edge `Server` — which is
//! what makes the header a statement about WHO answered rather than a header the address always
//! writes.
//!
//! The harness (the router, the create and the poll that waits for the deployment) is
//! [`crate::distribution_lifecycle`]'s and the socket client
//! [`crate::published_edge_address`]'s, reused rather than copied.

use crate::distribution_lifecycle::{
    awaited_deployment, create_distribution, edge_listener_authority, emulator_with_engine,
    is_published_edge_address, API_VERSION, HOST,
};
use crate::edge_viewer_protocol_policy::Answered;
use crate::edge_web_acl::{emulator_with_waf, BLOCKED_PATH, BLOCKING_RULE};
use crate::published_edge_address::{dial_as, dial_bytes};
use crate::waf_control_plane::SCOPE_CLOUDFRONT;

/// The `Server` CloudFront states on an answer it generated itself.
const EDGE: &str = "CloudFront";

/// The response header the edge names itself in, read without regard to case (a header name is
/// case-insensitive, RFC 9110).
const SERVER: &str = "server";

/// The response header CloudFront reports a cache outcome in, and the outcome of an answer the
/// origin produced for the request being served.
const X_CACHE: &str = "x-cache";
const MISS: &str = "Miss from cloudfront";

/// The AWS-managed cache policy `Managed-CachingDisabled`, whose TTLs are all zero: every dial
/// is answered by the origin rather than out of the edge cache.
const CACHING_DISABLED: &str = "4135ea2d-6df8-44a3-9df3-4b5a84be39ad";

/// A viewer path the origin below answers with a `DistributionList`.
const SERVED_PATH: &str = "/2020-05-31/distribution";

/// One row: the case, the bytes the viewer writes on the connection, and the status the edge
/// owes it.
struct Row {
    case: &'static str,
    /// The bytes themselves, built from the host the distribution published — a row that states
    /// a host of its own ignores it.
    message: fn(&str) -> String,
    status: u16,
}

/// The table. Every row is refused by the edge BEFORE the origin, so every answer carries the
/// edge's own `Server`.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "bytes that are no request line",
            message: |_host| "not a request line\r\n\r\n".to_string(),
            status: 400,
        },
        Row {
            case: "a request line stating no version",
            message: |host| format!("GET /object\r\nHost: {host}\r\n\r\n"),
            status: 400,
        },
        Row {
            case: "a request line stating a protocol that is no HTTP version",
            message: |host| format!("GET /object SPDY/3.1\r\nHost: {host}\r\n\r\n"),
            status: 400,
        },
        Row {
            case: "a request target carrying a space",
            message: |host| format!("GET /ob ject HTTP/1.1\r\nHost: {host}\r\n\r\n"),
            status: 400,
        },
        Row {
            case: "a field name carrying a space",
            message: |host| format!("GET /object HTTP/1.1\r\nHost: {host}\r\nBad Field: v\r\n\r\n"),
            status: 400,
        },
        Row {
            case: "a field line carrying no colon",
            message: |host| format!("GET /object HTTP/1.1\r\nHost: {host}\r\nBadField v\r\n\r\n"),
            status: 400,
        },
        Row {
            case: "a content length that is no length",
            message: |host| {
                format!("POST /object HTTP/1.1\r\nHost: {host}\r\nContent-Length: three\r\n\r\nabc")
            },
            status: 400,
        },
        Row {
            case: "two content lengths stating different endings",
            message: |host| {
                format!(
                    "POST /object HTTP/1.1\r\nHost: {host}\r\nContent-Length: 3\r\n\
                     Content-Length: 4\r\n\r\nabc"
                )
            },
            status: 400,
        },
        Row {
            case: "a content length beside a transfer coding",
            message: |host| {
                format!(
                    "POST /object HTTP/1.1\r\nHost: {host}\r\nContent-Length: 6\r\n\
                     Transfer-Encoding: chunked\r\n\r\n0\r\n\r\n"
                )
            },
            status: 400,
        },
        Row {
            case: "a readable request for a host this address does not serve",
            message: |_host| {
                "GET /object HTTP/1.1\r\nHost: viewer.example.com\r\nConnection: close\r\n\r\n"
                    .to_string()
            },
            status: 421,
        },
        Row {
            case: "a readable request asking to switch protocols",
            message: |host| {
                format!(
                    "GET /object HTTP/1.1\r\nHost: {host}\r\nConnection: Upgrade\r\n\
                     Upgrade: websocket\r\n\r\n"
                )
            },
            status: 501,
        },
    ]
}

/// One `DistributionConfig`: one origin this emulator really serves — this service's own
/// control-plane host, whose `GET /2020-05-31/distribution` answers a `DistributionList` — under
/// a behaviour that caches nothing, so the control below is the origin's own answer.
fn config_xml(reference: &str) -> String {
    config_behind(reference, None)
}

/// [`config_xml`] naming `web_acl` as the `WebACLId` the configuration puts in front of the
/// distribution, for the half of the rule decided INSIDE the data plane.
fn config_behind(reference: &str, web_acl: Option<&str>) -> String {
    let member = web_acl
        .map(|arn| format!("<WebACLId>{arn}</WebACLId>"))
        .unwrap_or_default();
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items>\
         <Origin><Id>primary</Id><DomainName>{HOST}</DomainName></Origin>\
         </Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>primary</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
         <CachePolicyId>{CACHING_DISABLED}</CachePolicyId>\
         </DefaultCacheBehavior>\
         <Comment>{reference}</Comment>\
         <Enabled>true</Enabled>{member}\
         </DistributionConfig>"
    )
}

/// RULE: every answer the edge generates itself names the edge in its `Server`, and a message
/// that is no readable HTTP request is one of those answers.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_refusal_the_edge_makes_itself_names_the_edge_in_its_server_header() {
    let (router, engine) = emulator_with_engine();
    let case = "the distribution the viewer dials";
    let created = create_distribution(&router, &config_xml("unreadable-viewer-message")).await;
    assert_eq!(
        created.status, 201,
        "case {case}: expected the create to be accepted with 201, got {} with {}",
        created.status, created.raw
    );
    let read = |member: &str| {
        created
            .root()
            .find_text(member)
            .unwrap_or_else(|| panic!("case {case}: the create reports no {member}: {}", created.raw))
            .to_string()
    };
    let (id, domain) = (read("Id"), read("DomainName"));
    assert!(
        is_published_edge_address(&domain),
        "case {case}: expected an address a client of this emulator can dial, got {domain:?}"
    );
    let address = edge_listener_authority(&engine, case, &id);
    // A configuration that has not reached the edge locations serves no viewer.
    awaited_deployment(&router, case, &id).await;

    // The positive control FIRST: the same address serves a well-formed viewer request from the
    // origin, so every refusal below is about the message and not about an address that answers
    // nothing.
    let served = Answered::read(
        "a well-formed viewer request",
        dial_as(&address, "GET", SERVED_PATH, &domain).await,
    );
    assert_eq!(
        (served.status(), served.header(X_CACHE)),
        (200, Some(MISS)),
        "case a well-formed viewer request: expected the origin's own answer, got {} with {:?}",
        served.status(),
        served.raw()
    );
    assert_ne!(
        served.header(SERVER),
        Some(EDGE),
        "case a well-formed viewer request: expected an answer the origin produced to name no \
         edge, got {:?}",
        served.raw()
    );
    assert!(
        served.raw().contains("DistributionList"),
        "case a well-formed viewer request: expected the origin's own bytes, got {:?}",
        served.raw()
    );

    for row in rows() {
        let case = row.case;
        let message = (row.message)(&domain);
        let answered = Answered::read(case, dial_bytes(&address, message.as_bytes()).await);
        assert_eq!(
            answered.status(),
            row.status,
            "case {case:?}: expected the edge to answer {}, got {} with {:?}",
            row.status,
            answered.status(),
            answered.raw()
        );
        assert_eq!(
            answered.header(SERVER),
            Some(EDGE),
            "case {case:?}: expected the refusal to name the edge ({EDGE:?}) in its Server \
             header, got {:?} in {:?}",
            answered.header(SERVER),
            answered.raw()
        );
        // The refusal is the edge's own, so it carries none of the origin's bytes.
        assert!(
            !answered.raw().contains("DistributionList"),
            "case {case:?}: expected none of the origin's bytes, got {:?}",
            answered.raw()
        );
    }
}

/// RULE, for the refusals the edge makes INSIDE the data plane: a viewer the distribution's web
/// ACL did not let through is refused by CloudFront with no origin request made, so that answer
/// names the edge in its `Server` too — while the same distribution's served answer, which the
/// origin produced, does not.
///
/// The rows differ along what decided the answer: the web ACL's own rule, and the origin.
#[tokio::test]
async fn a_refusal_the_web_acl_made_names_the_edge_in_its_server_header() {
    let router = emulator_with_waf();
    let web_acl = crate::waf_control_plane::create_web_acl(
        &router,
        "edge-names-itself",
        SCOPE_CLOUDFRONT,
        "{\"Allow\":{}}",
        BLOCKING_RULE,
    )
    .await
    .arn;
    let case = "the distribution behind a web ACL";
    let created = create_distribution(
        &router,
        &config_behind("unreadable-viewer-message-waf", Some(&web_acl)),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case}: expected the create to be accepted with 201, got {} with {}",
        created.status, created.raw
    );
    let read = |member: &str| {
        created
            .root()
            .find_text(member)
            .unwrap_or_else(|| panic!("case {case}: the create reports no {member}: {}", created.raw))
            .to_string()
    };
    let (id, domain) = (read("Id"), read("DomainName"));
    awaited_deployment(&router, case, &id).await;

    // (case, the viewer path, the status the edge owes it, whether the edge names itself)
    let rows: [(&str, &str, u16, bool); 2] = [
        ("the path the web ACL blocks", BLOCKED_PATH, 403, true),
        ("a path the web ACL lets through", SERVED_PATH, 200, false),
    ];
    for (case, path, status, names_the_edge) in rows {
        let request = ::http::Request::builder()
            .method("GET")
            .uri(path)
            .header("host", &domain)
            .body(::bytes::Bytes::new())
            .expect("the viewer request is well formed");
        let response = router.dispatch(request).await;
        let answered = response.status().as_u16();
        let server = response
            .headers()
            .get(SERVER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let body = String::from_utf8_lossy(&response.into_body()).to_string();
        assert_eq!(
            answered, status,
            "case {case:?}: expected {status}, got {answered} with {body:?}"
        );
        assert_eq!(
            server.as_deref() == Some(EDGE),
            names_the_edge,
            "case {case:?}: expected the answer to name the edge == {names_the_edge}, got \
             {server:?}"
        );
    }
}
