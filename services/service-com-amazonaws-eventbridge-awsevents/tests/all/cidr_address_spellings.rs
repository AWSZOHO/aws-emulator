// SPDX-License-Identifier: CC0-1.0

//! Which SPELLINGS of an address the `cidr` operator reads, driven through
//! `TestEventPattern` over the wire (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: AWSEvents.TestEventPattern`) on the real `MultiServiceRouter` —
//! the operation that answers the verdict a rule's pattern would reach, so each
//! row is read exactly where a client reads one.
//!
//! The RULE asserted here: **the `cidr` operator compares ADDRESSES, and an IPv4
//! address is written as four DECIMAL octets — so a leading zero is padding of
//! the octet it stands in rather than a different value, and `10.008.3.4` is the
//! host `10.8.3.4` is, inside every block that holds it. Text carrying anything
//! beside those four octets is no address at all and is inside no block: a port
//! after it, a prefix length, surrounding space, an octet past the 255 one holds,
//! a count of octets other than four, a figure in another base, or a single number
//! standing for the whole address. An address of one family is never inside a
//! block of the other, which is what withholds the IPv4-mapped IPv6 form of a host
//! from an IPv4 block.** The reading is the same on both sides of the comparison:
//! the operand's own block is read by it too, so a block written with padded
//! octets names the block its canonical spelling names.
//!
//! Recorded behavior: EventBridge publishes no grammar for the operand's or the
//! value's spelling, so the rows are the forms a client writes an address in and
//! the verdict each must get.
//!
//! The rows differ along WHAT is written where the address goes — the padding, the
//! octet count, the per-octet value, the base, the extra text, the family and the
//! type of the leaf (a number rather than text) — and the block is held fixed, so
//! a reader that accepted a spelling by widening what counts as an address fails
//! here on the rows that must be withheld.
//!
//! `tests/all/pattern_and_connection_filters.rs` owns the operator table as a
//! whole and `tests/all/matcher_leaf_values_and_zero_bit_masks.rs` the zero-bit
//! mask; this suite is the one axis neither can see: the spelling of the address
//! itself.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "ap-southeast-2";

/// The block every row below compares against: a /16, so the rows that are inside
/// it differ from it in the octets the mask does NOT fix as well as in their
/// spelling.
const BLOCK: &str = "10.8.0.0/16";

/// The detail member the address is carried in.
const MEMBER: &str = "client";

/// One `awsJson1_1` call to EventBridge over the router.
async fn events(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("events.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSEvents.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTTESTTEST/20260101/{REGION}/events/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice::<Value>(&payload).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&payload)
            )
        })
    };
    (status, parsed)
}

fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// An event envelope carrying `written` at the detail member the pattern names:
/// every field `TestEventPattern$Event` makes mandatory, and nothing else the
/// pattern reads.
fn event_carrying(written: Value) -> Value {
    json!({
        "version": "0",
        "id": "0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d",
        "account": engine::emulator_account_id(),
        "source": "com.demo.network",
        "time": "2026-01-01T12:00:00Z",
        "region": REGION,
        "resources": [],
        "detail-type": "Client Seen",
        "detail": { MEMBER: written },
    })
}

/// The verdict `TestEventPattern` reaches for `block` against the leaf `written`.
async fn verdict(router: &MultiServiceRouter, case: &str, block: &str, written: Value) -> bool {
    let pattern = json!({ "detail": { MEMBER: [{ "cidr": block }] } });
    let (status, body) = events(
        router,
        "TestEventPattern",
        &json!({
            "EventPattern": pattern.to_string(),
            "Event": event_carrying(written).to_string(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} {body}"
    );
    body["Result"].as_bool().unwrap_or_else(|| {
        panic!("case {case:?}: TestEventPattern answered no boolean Result: {body}")
    })
}

/// RULE: an IPv4 address is four decimal octets, so padding is padding; anything
/// else written where the address goes is no address and is inside no block.
#[tokio::test]
async fn a_cidr_block_holds_every_spelling_of_the_addresses_inside_it_and_nothing_else() {
    let router = emulator();
    // (case, what the event carries at the member, whether the block holds it)
    let rows: Vec<(&str, Value, bool)> = vec![
        ("plain-address", json!("10.8.3.4"), true),
        ("zero-padded-octet", json!("10.008.3.4"), true),
        ("every-octet-padded", json!("010.008.003.004"), true),
        ("a-padded-zero-octet", json!("10.8.000.4"), true),
        ("the-block's-own-network-address", json!("10.8.0.0"), true),
        ("the-last-address-of-the-block", json!("10.8.255.255"), true),
        ("with-port", json!("10.8.3.4:443"), false),
        ("with-prefix-length", json!("10.8.3.4/32"), false),
        ("leading-space", json!(" 10.8.3.4"), false),
        ("trailing-space", json!("10.8.3.4 "), false),
        ("ipv4-mapped-ipv6", json!("::ffff:10.8.3.4"), false),
        ("as-integer", json!(168_297_220), false),
        ("as-integer-text", json!("168297220"), false),
        ("an-octet-past-255", json!("10.8.256.4"), false),
        ("three-octets", json!("10.8.3"), false),
        ("five-octets", json!("10.8.3.4.5"), false),
        ("an-empty-octet", json!("10..3.4"), false),
        ("a-hexadecimal-octet", json!("10.0x8.3.4"), false),
        ("a-signed-octet", json!("10.+8.3.4"), false),
        ("outside-the-block", json!("10.9.3.4"), false),
        ("another-family", json!("2001:db8::1"), false),
        ("not-an-address-at-all", json!("ten-eight"), false),
        ("a-boolean-leaf", json!(true), false),
    ];

    for (case, written, expected) in rows {
        let actual = verdict(&router, case, BLOCK, written.clone()).await;
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the block {BLOCK} to {} {written}, it answered {actual}",
            if expected { "hold" } else { "withhold" }
        );
    }
}

/// RULE, on the OPERAND's own side: the block is read by the same reading, so a
/// block written with padded octets, or from any host inside it, names the block
/// its canonical spelling names.
#[tokio::test]
async fn a_block_written_with_padded_octets_is_the_block_it_names() {
    let router = emulator();
    // (case, the block as the operand writes it, the leaf, whether it is inside)
    let rows: Vec<(&str, &str, Value, bool)> = vec![
        ("a padded block over a host inside it", "010.008.0.0/16", json!("10.8.3.4"), true),
        ("a padded block over a host outside it", "010.008.0.0/16", json!("10.9.3.4"), false),
        (
            "a padded block over the padded spelling of a host inside it",
            "010.008.0.0/16",
            json!("10.008.3.4"),
            true,
        ),
        ("a block written from a host inside it", "10.8.3.4/16", json!("10.8.9.9"), true),
        ("a padded host as the block", "010.008.003.004/16", json!("10.8.9.9"), true),
    ];

    for (case, block, written, expected) in rows {
        let actual = verdict(&router, case, block, written.clone()).await;
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the block {block} to {} {written}, it answered {actual}",
            if expected { "hold" } else { "withhold" }
        );
    }
}
