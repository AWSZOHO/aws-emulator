// SPDX-License-Identifier: CC0-1.0

//! What IGNORING CASE means to this pattern language, driven through
//! `TestEventPattern` over the wire (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: AWSEvents.TestEventPattern`) on the real `MultiServiceRouter` —
//! the operation that answers the verdict a rule's pattern would reach.
//!
//! The RULE asserted here: **`equals-ignore-case` holds where every character of
//! the operand stands in the value as one of THAT CHARACTER's own case forms —
//! its own lower-case form or its own upper-case form, each taken in full. It is a
//! statement about each letter rather than about the text as a whole, and it is
//! the same statement for a letter outside ASCII as for one inside it: a letter
//! whose upper-case form is two letters is matched by that whole form and by its
//! own lower-case form and by nothing else, so neither the lower-case letters its
//! upper-case form is made of nor another letter that happens to spell the same
//! sound satisfies it; an accented letter matches its own accented upper-case form
//! and not the unaccented letter, nor the decomposed spelling that renders the
//! same.** The same comparison, anchored at one end, is what the nested
//! `{"prefix": {"equals-ignore-case": …}}` and `{"suffix": {…}}` operands ask for,
//! and what `anything-but` negates when it wraps one.
//!
//! Recorded behavior: EventBridge publishes no fold table for the operator, so the
//! rows are the spellings a client writes and the verdict each must get. The case
//! forms themselves are the Unicode case mappings — `char::to_lowercase` and
//! `char::to_uppercase`, which implement the full mappings, so `ß` upper-cases to
//! the two letters `SS` and the `fi` ligature to `FI`.
//!
//! The rows differ along what the rule generalises over: whether the letters are
//! inside ASCII, whether a letter's case form is LONGER than the letter (`ß`, the
//! `fi` ligature, the dotted capital `I`), which side of the comparison the longer
//! form is written on, whether the value's spelling only renders the same
//! (precomposed against decomposed, the capital sharp s, an unaccented letter), and
//! where the comparison is anchored (the whole value, its start, its end, and the
//! negation of each).
//!
//! `tests/all/pattern_and_connection_filters.rs` owns the operator table as a
//! whole; this suite is the one axis it cannot see: which SPELLINGS of one value
//! the fold admits.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "ap-southeast-2";

/// The detail member every row below carries its value at.
const MEMBER: &str = "word";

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

/// An event envelope carrying `written` at the detail member the terms read.
fn event_carrying(written: &str) -> Value {
    json!({
        "version": "0",
        "id": "0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d",
        "account": engine::emulator_account_id(),
        "source": "com.demo.words",
        "time": "2026-01-01T12:00:00Z",
        "region": REGION,
        "resources": [],
        "detail-type": "Word Seen",
        "detail": { MEMBER: written },
    })
}

/// The verdict `TestEventPattern` reaches for the term `term` against `written`.
async fn verdict(router: &MultiServiceRouter, case: &str, term: &Value, written: &str) -> bool {
    let pattern = json!({ "detail": { MEMBER: [term] } });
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

/// RULE: every character of the operand stands in the value as one of that
/// character's own case forms, and the value is nothing else.
#[tokio::test]
async fn equals_ignore_case_admits_each_letters_own_case_forms_and_no_other_spelling() {
    let router = emulator();
    // (case, the operand, the value the event carries, whether they compare equal)
    let rows: Vec<(&str, &str, &str, bool)> = vec![
        // ASCII, where each letter's two forms are one character each.
        ("ascii-as-written", "order created", "order created", true),
        ("ascii-all-upper", "order created", "ORDER CREATED", true),
        ("ascii-mixed", "order created", "Order Created", true),
        ("ascii-upper-operand", "ORDER CREATED", "order created", true),
        ("ascii-other-punctuation", "order created", "order-created", false),
        ("ascii-trailing-space", "order created", "order created ", false),
        ("ascii-shorter-value", "order created", "order", false),
        ("digits-and-punctuation", "a-1_b", "A-1_B", true),
        // A letter whose upper-case form is TWO letters: both of its own forms
        // hold, and a spelling that is neither does not.
        ("upper-keeping-sharp-s", "straße", "STRAßE", true),
        ("sharp-s-as-upper-ss", "straße", "STRASSE", true),
        ("mixed-with-upper-ss", "straße", "StraSSe", true),
        ("sharp-s-as-written", "straße", "straße", true),
        ("sharp-s-mixed-case-rest", "straße", "Straße", true),
        ("sharp-s-as-lower-ss", "straße", "strasse", false),
        ("sharp-s-as-mixed-ss", "straße", "STRAsSE", false),
        ("capital-sharp-s", "straße", "STRAẞE", false),
        // The same letter on the OPERAND's side: an operand spelled with the two
        // letters is satisfied by those letters' own forms, not by the one letter
        // whose upper-case form spells them.
        ("upper-ss-operand-against-ss", "STRASSE", "strasse", true),
        ("upper-ss-operand-against-sharp-s", "STRASSE", "straße", false),
        // Accented letters, whose forms are one character each.
        ("accented-as-written", "été", "été", true),
        ("upper-accented", "été", "ÉTÉ", true),
        ("mixed-accented", "été", "Été", true),
        ("upper-accented-operand", "ÉTÉ", "été", true),
        ("accents-dropped", "été", "ete", false),
        ("accents-dropped-upper", "été", "ETE", false),
        ("decomposed-accents", "été", "e\u{301}te\u{301}", false),
        // A ligature, whose upper-case form is two letters and whose lower-case
        // form is itself.
        ("ligature-upper-form", "ﬁn", "FIN", true),
        ("ligature-as-written", "ﬁn", "ﬁn", true),
        ("ligature-spelled-out", "ﬁn", "fin", false),
        // The dotted capital I, whose lower-case form is two characters.
        ("dotted-capital-lowered", "İ", "i\u{307}", true),
        ("dotted-capital-as-written", "İ", "İ", true),
        ("dotted-capital-against-plain-i", "İ", "i", false),
        ("plain-i-against-dotted-capital", "i", "İ", false),
        ("plain-i-upper", "i", "I", true),
    ];

    for (case, wanted, written, expected) in rows {
        let term = json!({ "equals-ignore-case": wanted });
        let actual = verdict(&router, case, &term, written).await;
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {wanted:?} to {} {written:?}, it answered {actual}",
            if expected { "equal" } else { "differ from" }
        );
        // The negation of the same comparison is its exact complement.
        let negated = json!({ "anything-but": { "equals-ignore-case": wanted } });
        let actual = verdict(&router, case, &negated, written).await;
        assert_eq!(
            actual, !expected,
            "case {case:?}: expected anything-but {wanted:?} to {} {written:?}, it answered \
             {actual}",
            if expected { "withhold" } else { "admit" }
        );
    }
}

/// RULE, anchored at one end: a `prefix`/`suffix` operand handed through
/// `equals-ignore-case` compares the same case forms, reading only as much of the
/// value as the operand covers.
#[tokio::test]
async fn a_folded_affix_compares_the_same_case_forms_at_its_own_end() {
    let router = emulator();
    // (case, which end the operand anchors at, the operand, the value, whether it
    // holds)
    let rows: Vec<(&str, &str, &str, &str, bool)> = vec![
        ("an ascii prefix", "prefix", "order", "ORDER CREATED", true),
        ("an ascii suffix", "suffix", "created", "ORDER CREATED", true),
        ("a prefix of letters whose forms are one character", "prefix", "stra", "STRASSE", true),
        ("a suffix whose letter's upper-case form is two", "suffix", "ße", "STRASSE", true),
        ("that suffix against the two lower-case letters", "suffix", "ße", "strasse", false),
        ("a prefix whose letter's upper-case form is two", "prefix", "straße", "STRASSEN", true),
        ("an accented prefix", "prefix", "ét", "ÉTÉ", true),
        ("an accented suffix", "suffix", "é", "ÉTÉ", true),
        ("an accented prefix against the unaccented value", "prefix", "ét", "ETE", false),
        ("a prefix longer than the value", "prefix", "order created now", "ORDER", false),
        ("a prefix the value carries in the middle", "prefix", "created", "ORDER CREATED", false),
        ("a suffix the value carries at its start", "suffix", "order", "ORDER CREATED", false),
    ];

    for (case, affix, wanted, written, expected) in rows {
        let term = json!({ affix: { "equals-ignore-case": wanted } });
        let actual = verdict(&router, case, &term, written).await;
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the {affix} {wanted:?} to {} {written:?}, it answered \
             {actual}",
            if expected { "hold for" } else { "fail" }
        );
    }
}
