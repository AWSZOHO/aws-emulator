// SPDX-License-Identifier: CC0-1.0

//! WHO produced an answer of this service, as every answer states it: `Server: AmazonS3`.
//!
//! RULE: every response this service serves names the server that produced it in `Server`,
//! with the fixed value `AmazonS3` — "`Server`: The name of the server that created the
//! response" is one of the headers the Amazon S3 API Reference publishes as carried by EVERY
//! response, beside the `x-amz-request-id` / `x-amz-id-2` pair. Nothing in the value is a value
//! of the request or of the moment: it names the service, so a served object, a listing, a
//! refusal and an answer from a surface no modelled operation is bound to all carry the same
//! one. It is what lets a client, a cache or a content delivery network tell an answer this
//! service produced from one produced by something in front of it.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour rather than any handler's internals, and the rows differ along what the rule
//! generalises over: which surface answered (the REST API, the CORS preflight, the website
//! endpoint, the front door that refuses an address), which operation (a create, a write, a
//! read, a metadata read, a partial read, a listing, a delete), and which class of answer (a
//! success with a document, a success with none, a bodyless `304`, and refusals at `400`, `403`
//! and `404` — one of them an answer carrying no error document at all).

use super::bucket_cors::{put_cors, simple_rule};
use super::bucket_lifecycle::{router, send_bytes, send_bytes_signed, Answer};
use super::object_and_tagging_roundtrip::{bucket, put_object, text};

/// The header naming the server that produced an answer, and the name Amazon S3 states in it.
/// Read off the service's own one statement of them, so the suite and the service cannot name
/// two different servers.
const SERVER_HEADER: &str = service_com_amazonaws_s3_amazons3::service::server_header::SERVER_HEADER;
/// See [`SERVER_HEADER`].
const AMAZON_S3: &str = service_com_amazonaws_s3_amazons3::service::server_header::AMAZON_S3;

/// The bucket the rows below act on.
const BUCKET: &str = "answers-name-their-server";

/// The one object they act on, and the bytes it is written with.
const KEY: &str = "assets/served.txt";
/// See [`KEY`].
const BODY: &[u8] = b"the bytes an answer of this service carries\n";

/// Assert that one answer names this service as the server that produced it.
fn names_amazon_s3(case: &str, answered: &Answer) {
    assert_eq!(
        answered.header(SERVER_HEADER).as_deref(),
        Some(AMAZON_S3),
        "case {case:?}: expected the answer (HTTP {}) to name {AMAZON_S3:?} as the server that \
         produced it, got {:?} with body {:?}",
        answered.status,
        answered.header(SERVER_HEADER),
        text(answered)
    );
}

/// One request of the REST table: the surface's own operations, each named by the class of
/// answer it earns.
struct Row {
    case: &'static str,
    method: &'static str,
    /// The path and query, which some rows build from the bucket and key above.
    uri: String,
    headers: Vec<(String, String)>,
    /// The status the row must be answered with, so a row cannot pass by being refused in a
    /// way the rule says nothing about.
    status: u16,
}

#[tokio::test]
async fn every_answer_of_the_rest_api_names_amazon_s3_as_its_server() {
    let router = router();
    bucket(&router, BUCKET).await;
    let written = put_object(&router, BUCKET, KEY, BODY, &[]).await;
    assert_eq!(
        written.status,
        200,
        "the one object the rows read must be written first, got {} with body {:?}",
        written.status,
        text(&written)
    );
    names_amazon_s3("an object write", &written);
    let etag = written
        .header("etag")
        .expect("the stored object must report an ETag");

    let rows: Vec<Row> = vec![
        Row {
            case: "an object read",
            method: "GET",
            uri: format!("/{BUCKET}/{KEY}"),
            headers: Vec::new(),
            status: 200,
        },
        Row {
            case: "a metadata read",
            method: "HEAD",
            uri: format!("/{BUCKET}/{KEY}"),
            headers: Vec::new(),
            status: 200,
        },
        Row {
            case: "a partial read",
            method: "GET",
            uri: format!("/{BUCKET}/{KEY}"),
            headers: vec![(String::from("range"), String::from("bytes=0-1"))],
            status: 206,
        },
        Row {
            case: "a listing",
            method: "GET",
            uri: format!("/{BUCKET}?list-type=2"),
            headers: Vec::new(),
            status: 200,
        },
        Row {
            case: "a read whose caller already holds the current representation",
            method: "GET",
            uri: format!("/{BUCKET}/{KEY}"),
            headers: vec![(String::from("if-none-match"), etag.clone())],
            status: 304,
        },
        Row {
            case: "a read of a key the bucket does not hold",
            method: "GET",
            uri: format!("/{BUCKET}/absent.txt"),
            headers: Vec::new(),
            status: 404,
        },
        Row {
            case: "a metadata read of a key the bucket does not hold",
            method: "HEAD",
            uri: format!("/{BUCKET}/absent.txt"),
            headers: Vec::new(),
            status: 404,
        },
        Row {
            case: "a read in a bucket this emulator does not hold",
            method: "GET",
            uri: String::from("/no-such-bucket-at-all/held.txt"),
            headers: Vec::new(),
            status: 404,
        },
        Row {
            case: "a read naming another account as the bucket owner",
            method: "GET",
            uri: format!("/{BUCKET}/{KEY}"),
            headers: vec![(
                String::from("x-amz-expected-bucket-owner"),
                String::from("111122223333"),
            )],
            status: 403,
        },
        Row {
            case: "a read naming a version id that is not one",
            method: "GET",
            uri: format!("/{BUCKET}/{KEY}?versionId=abc"),
            headers: Vec::new(),
            status: 400,
        },
        Row {
            case: "a request whose path climbs above the root",
            method: "GET",
            uri: format!("/../{BUCKET}/{KEY}"),
            headers: Vec::new(),
            status: 400,
        },
        Row {
            case: "a delete",
            method: "DELETE",
            uri: format!("/{BUCKET}/{KEY}"),
            headers: Vec::new(),
            status: 204,
        },
    ];

    for row in &rows {
        let headers: Vec<(&str, &str)> = row
            .headers
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let answered = send_bytes(&router, row.method, &row.uri, &headers, b"").await;
        assert_eq!(
            answered.status,
            row.status,
            "case {:?}: expected HTTP {}, got {} with body {:?}",
            row.case,
            row.status,
            answered.status,
            text(&answered)
        );
        names_amazon_s3(row.case, &answered);
    }
}

#[tokio::test]
async fn the_unmodelled_surfaces_name_amazon_s3_as_their_server() {
    let router = router();
    bucket(&router, BUCKET).await;
    let configured = put_cors(&router, BUCKET, &simple_rule("GET", "https://app.example.com")).await;
    assert_eq!(
        configured.status,
        200,
        "the bucket must take its cors configuration, got {} with body {:?}",
        configured.status,
        text(&configured)
    );
    names_amazon_s3("a cors configuration write", &configured);

    // The CORS PREFLIGHT: the `OPTIONS` a browser sends before a cross-origin call, which
    // carries no credential at all — one a rule admits, and one no rule admits.
    let preflights: [(&str, &str, u16); 2] = [
        ("a preflight a rule admits", "https://app.example.com", 200),
        ("a preflight no rule admits", "https://other.example.com", 403),
    ];
    for (case, origin, status) in preflights {
        let answered = send_bytes_signed(
            &router,
            "",
            "OPTIONS",
            "s3.us-east-1.amazonaws.com",
            &format!("/{BUCKET}/{KEY}"),
            &[
                ("origin", origin),
                ("access-control-request-method", "GET"),
            ],
            b"",
        )
        .await;
        assert_eq!(
            answered.status, status,
            "case {case:?}: expected HTTP {status}, got {} with body {:?}",
            answered.status,
            text(&answered)
        );
        names_amazon_s3(case, &answered);
    }

    // The WEBSITE ENDPOINT, which is a different endpoint from the REST API's and is reached
    // anonymously: this bucket carries no website configuration, so what it answers is the
    // refusal S3 publishes for a bucket that was never configured for one — and that answer
    // names its server like every other.
    let host = format!("{BUCKET}.s3-website-us-east-1.amazonaws.com");
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("http://{host}/index.html"))
        .header("host", &host)
        .body(bytes::Bytes::new())
        .expect("the test request must build");
    let (parts, body) = router.dispatch(request).await.into_parts();
    let answered = Answer {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    };
    assert_eq!(
        answered.status,
        404,
        "case \"a website request to a bucket with no website configuration\": expected HTTP \
         404, got {} with body {:?}",
        answered.status,
        text(&answered)
    );
    names_amazon_s3(
        "a website request to a bucket with no website configuration",
        &answered,
    );
}

/// The one name every surface states, over an exchange that reaches two of them: nothing in
/// the value follows the request, so two answers to two different requests name the same
/// server.
#[tokio::test]
async fn the_name_is_the_services_own_and_not_a_value_of_the_request() {
    let router = router();
    bucket(&router, BUCKET).await;
    let first = send_bytes(&router, "GET", &format!("/{BUCKET}?list-type=2"), &[], b"").await;
    let second = send_bytes(
        &router,
        "GET",
        &format!("/{BUCKET}/absent.txt"),
        &[("x-amz-meta-echo", "a value of the request")],
        b"",
    )
    .await;
    assert_eq!(
        (
            first.header(SERVER_HEADER).as_deref(),
            second.header(SERVER_HEADER).as_deref()
        ),
        (Some(AMAZON_S3), Some(AMAZON_S3)),
        "expected both answers to name {AMAZON_S3:?}, got {:?} and {:?}",
        first.header(SERVER_HEADER),
        second.header(SERVER_HEADER)
    );
}
