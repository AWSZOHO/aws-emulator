// SPDX-License-Identifier: CC0-1.0

//! A request with a BODY, sent on a real connection to the address a load balancer publishes,
//! and forwarded from there to a `lambda` target group.
//!
//! The rule under test: **the value `LoadBalancer$DNSName` carries is an address a client
//! OUTSIDE this process opens a connection to as it stands, and a request that client frames on
//! that connection is forwarded to a `lambda` target group as an event whose `isBase64Encoded`
//! and `body` follow what the request said its body IS — text content with no transfer encoding
//! over it travels as the text it is, every other body base64-encoded — so the function is
//! handed exactly the bytes that travelled on the connection, whichever way the client framed
//! them.**
//!
//! `LoadBalancer$DNSName` is "the public DNS name of the load balancer": the ONE address a
//! client is handed, and what a client does with it is open a connection and send its request
//! there. `TargetGroup$TargetType` gives `lambda` as "Register a single Lambda function as a
//! target", and `isBase64Encoded` is what tells the handler how to read `body`, so the flag and
//! the encoding of `body` have to agree with each other and with what the request said the body
//! was.
//!
//! What this suite drives that its siblings do not. [`crate::alb_lambda_target_body_encoding`]
//! hands the router a request some client has ALREADY framed, so no byte of it was ever read off
//! a socket; [`crate::alb_lambda_target_published_address`] dials the published address but sends
//! no body at all. Here the CLIENT frames the body — `Content-Length` on one connection, chunked
//! transfer coding on another — on a connection it opened to the published authority, so the
//! bytes the function is handed are the bytes the socket leg read and re-framed, and a published
//! value no client could have dialled fails every row before a byte is sent.
//!
//! The rows are the classification's own ([`crate::alb_lambda_target_body_encoding::rows`], so
//! the two suites cannot drift on what the classes are), and beside them the two framings only a
//! client on a connection can write: a body split across chunks, which is HTTP's own framing and
//! not an encoding of the content, and a chunked body of a type no text carries.
//!
//! Nothing here is timed by the wall clock: the spans the clock owes — a function's activation
//! and the load balancer's move to `active` — are placed by the deployment this suite shares
//! with its sibling rather than slept for, and the one deadline is there so a failure is a
//! failure rather than a hang.

use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::alb_lambda_target_body_encoding::{assert_echoed_event, deploy, emulator, rows};
use crate::load_balancer_dns_name_form::{is_reachable_authority, published_port};

/// How long one dial and one exchange may take. Generous on purpose: everything waited for
/// happens in this process, so a loaded host does not decide a verdict.
const EXCHANGE_BUDGET: Duration = Duration::from_secs(60);

/// The destination every row asks for, which the listener forwards to the `lambda` target group.
const ECHO_PATH: &str = "/echo";

/// How the client FRAMES the body it sends — the one thing about a request that exists only on
/// the connection it was written on.
enum Framing {
    /// `Content-Length`, the framing a client states the length of its body with.
    Length,
    /// `Transfer-Encoding: chunked`, with the body split across chunks, so what the function is
    /// handed is what the socket leg re-assembled.
    Chunked,
}

/// One case: the headers the client writes, the bytes it sends, how it frames them, and whether
/// the event must then carry the body base64-encoded.
struct Case {
    case: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    framing: Framing,
    encoded: bool,
}

/// Every case this suite drives: the classification's own rows, each sent with the length the
/// client states, and then the two chunked framings.
///
/// A chunked body of TEXT is still text — the chunking is HTTP's own framing of the message and
/// not an encoding applied to the content — while a chunked body of a type no text carries is
/// base64-encoded like any other such body, so the two rows hold the rule to the CONTENT rather
/// than to how the bytes arrived.
fn cases() -> Vec<Case> {
    let mut cases: Vec<Case> = rows()
        .into_iter()
        .map(|row| Case {
            case: format!("{} framed by its length", row.case),
            headers: row
                .headers
                .iter()
                .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
                .collect(),
            body: row.body.unwrap_or_default().to_vec(),
            framing: Framing::Length,
            encoded: row.encoded,
        })
        .collect();
    cases.push(Case {
        case: "text split across chunks by the client".to_string(),
        headers: vec![("content-type".to_string(), "text/plain".to_string())],
        body: b"name=ada&lang=en".to_vec(),
        framing: Framing::Chunked,
        encoded: false,
    });
    cases.push(Case {
        case: "bytes no text carries, split across chunks by the client".to_string(),
        headers: vec![(
            "content-type".to_string(),
            "application/octet-stream".to_string(),
        )],
        body: vec![0x00, 0x1b, 0xff, 0xfe, b'\n', 0x7f],
        framing: Framing::Chunked,
        encoded: true,
    });
    cases
}

impl Case {
    /// The request head this case writes, and the body bytes that follow it — the framing a
    /// CLIENT wrote, which is what the socket leg reads.
    fn written(&self, published: &str) -> (String, Vec<u8>) {
        let mut head = format!("POST {ECHO_PATH} HTTP/1.1\r\nHost: {published}\r\n");
        for (name, value) in &self.headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        let body = match self.framing {
            Framing::Length => {
                head.push_str(&format!("Content-Length: {}\r\n", self.body.len()));
                self.body.clone()
            }
            Framing::Chunked => {
                head.push_str("Transfer-Encoding: chunked\r\n");
                chunked(&self.body)
            }
        };
        head.push_str("Connection: close\r\n\r\n");
        (head, body)
    }
}

/// `body` written as HTTP/1.1 chunked transfer coding, split in two so a reader that kept the
/// framing rather than undoing it is seen to have: each chunk's length in hexadecimal, its
/// bytes, and the zero-length chunk that ends the body.
fn chunked(body: &[u8]) -> Vec<u8> {
    let mut written = Vec::new();
    let split = body.len() / 2;
    for part in [&body[..split], &body[split..]] {
        if part.is_empty() {
            continue;
        }
        written.extend_from_slice(format!("{:x}\r\n", part.len()).as_bytes());
        written.extend_from_slice(part);
        written.extend_from_slice(b"\r\n");
    }
    written.extend_from_slice(b"0\r\n\r\n");
    written
}

/// Dial the published address and exchange one request on it, as a client that was handed the
/// value does: a connection in the clear to the authority it names, the head and the body bytes
/// written as the client framed them, and the answer read off the connection.
///
/// The bytes are written as BYTES, which is why this dial is its own: a body of a type no text
/// carries is no `&str`, and the request the siblings' shared dial sends is one
/// (`crate::alb_desync_mitigation_and_forwarded_for::raw_exchange`).
///
/// Only the PORT is taken from the published authority, once that authority has been held to
/// being one a client outside this process reaches as it stands
/// ([`is_reachable_authority`]): the core binds its listeners on loopback, so the dial is to this
/// machine.
async fn exchange(case: &str, published: &str, head: &str, body: &[u8]) -> (u16, String) {
    assert!(
        is_reachable_authority(published),
        "case {case:?}: expected an address a client outside this process dials as it stands, \
         got {published:?}"
    );
    let port = published_port(published);
    let mut stream = tokio::time::timeout(
        EXCHANGE_BUDGET,
        tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)),
    )
    .await
    .unwrap_or_else(|_| panic!("case {case:?}: {published} did not accept a connection"))
    .unwrap_or_else(|error| panic!("case {case:?}: {published} refused a connection: {error}"));
    let mut written = head.as_bytes().to_vec();
    written.extend_from_slice(body);
    stream
        .write_all(&written)
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the request was not sent: {error}"));
    let mut answer = Vec::new();
    tokio::time::timeout(EXCHANGE_BUDGET, stream.read_to_end(&mut answer))
        .await
        .unwrap_or_else(|_| panic!("case {case:?}: {published} did not answer in time"))
        .unwrap_or_else(|error| panic!("case {case:?}: the answer was not read: {error}"));
    let raw = String::from_utf8_lossy(&answer).to_string();
    let status = raw
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or_else(|| panic!("case {case:?}: no status line in {raw:?}"));
    (status, raw)
}

/// The JSON object an answer carries, taken from the answer as it came off the connection: what
/// follows the head, read from its first brace to its last, so whichever way the answer itself
/// was framed the object the function returned is what is judged.
fn answered_object(case: &str, raw: &str) -> String {
    let body = raw
        .split_once("\r\n\r\n")
        .map(|(_head, body)| body)
        .unwrap_or_else(|| panic!("case {case:?}: the answer carries no body: {raw:?}"));
    let start = body
        .find('{')
        .unwrap_or_else(|| panic!("case {case:?}: no object in the answer {raw:?}"));
    let end = body
        .rfind('}')
        .unwrap_or_else(|| panic!("case {case:?}: no object in the answer {raw:?}"));
    body[start..=end].to_string()
}

/// RULE: see the module docs — the published address is dialled as it stands, and the body the
/// client framed on that connection reaches the Lambda target with `isBase64Encoded` and `body`
/// following what the request said the body is.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_body_framed_on_the_published_address_reaches_the_lambda_target_as_it_was_sent() {
    let (router, engine) = emulator();
    let published = deploy(&router, &engine).await;

    for case in cases() {
        let (head, body) = case.written(&published);
        let (status, raw) = exchange(&case.case, &published, &head, &body).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the function's own 200 from {published}, got {status} in {raw:?}",
            case.case
        );
        let object = answered_object(&case.case, &raw);
        assert_echoed_event(&case.case, case.encoded, &case.body, &object);
    }
}
