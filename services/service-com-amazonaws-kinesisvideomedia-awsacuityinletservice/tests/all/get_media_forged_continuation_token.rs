// SPDX-License-Identifier: CC0-1.0

//! What a `GetMedia` read presenting a continuation token this service never ISSUED is
//! answered with, when the text it presents is one of this service's own tokens with a field
//! rewritten.
//!
//! The rule under test, one level above any single call:
//!
//! > A continuation token is an opaque value Kinesis Video Streams itself mints, so a text it
//! > did not mint is a text it cannot decode, whatever that text carries: it is refused HTTP
//! > 400 `InvalidArgumentException` with the one sentence the service states for a token it
//! > cannot decode. The two answers reserved for a token the service DID mint — reporting that
//! > the fragment the cursor named has been dropped, and refusing the credential as no longer
//! > current — are for those texts only, and a text differing from a minted one in ANY field
//! > is not one of them.
//!
//! The rows span what the rule generalises over: WHICH field of a token this stream's own log
//! really handed out is rewritten (the instant it states it was minted at, the cursor it
//! names, the stamp it carries) and by HOW MUCH (a millisecond either way, so the text still
//! states an instant inside the window; the epoch and an instant far ahead, so it states one
//! outside it; another cursor this log has handed a token out for). Both identifier forms
//! address the stream, since the answer is the token's and not the addressing's.
//!
//! Nothing here sleeps and no case bounds a wait: every row rewrites text, and the token's own
//! text is what the service decides from.

use bytes::Bytes;

use crate::control_plane_stream_reads::{error_code, json, status, Harness};
use crate::get_media::split_payload;
use crate::refusal_message_fidelity::message;

/// The chunks the stream of this suite is seeded with: two, so the token handed out with the
/// first resumes with media and the rows are about the token rather than about an empty log.
const MEDIA: &[&[u8]] = &[b"forged-token-first-chunk", b"forged-token-second-chunk"];

/// The tag the chunk framing hands the continuation token out in
/// (`GetMediaOutput$Payload`: "AWS_KINESISVIDEO_CONTINUATION_TOKEN (UTF-8 string) - In the
/// event your `GetMedia` call terminates, you can use this continuation token in your next
/// request to get the next chunk where the last request terminated").
const CONTINUATION_TOKEN_TAG: &str = "AWS_KINESISVIDEO_CONTINUATION_TOKEN";

/// The status, code and sentence a read presenting a token this service cannot decode is
/// refused with, written out here rather than read off the handler's own constants: a test
/// that re-asserted those would follow any drift of them instead of pinning the contract.
///
/// Source: `GetMedia` declares `InvalidArgumentException` with `httpError` 400
/// (`smithy_query(query="operation", operation="GetMedia",
/// model_path="services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/smithy-model/com-amazonaws-kinesisvideomedia-awsacuityinletservice.json")`),
/// and the sentence is the one the recorded refusal of an undecodable token states, which the
/// suite beside this one (`refusal_message_fidelity`) pins for the whole class.
const INVALID_ARGUMENT_STATUS: u16 = 400;
const INVALID_ARGUMENT_CODE: &str = "InvalidArgumentException";
const UNDECODABLE_TOKEN_MESSAGE: &str = "Illegal embedded sign character";

/// The tag a session stopped by a condition of the stream reports the condition in, and the
/// one a dropped fragment is reported with
/// (`GetMediaOutput$Payload`: "AWS_KINESISVIDEO_ERROR_CODE", "AWS_KINESISVIDEO_ERROR_ID").
///
/// Asserted ABSENT for every row: a text this service never minted names no fragment of the
/// stream, so answering it as a fragment that has gone would report a drop of media the log
/// still holds.
const ERROR_CODE_TAG: &str = "AWS_KINESISVIDEO_ERROR_CODE";
const ERROR_ID_TAG: &str = "AWS_KINESISVIDEO_ERROR_ID";

/// A `CONTINUATION_TOKEN` start selector over `token`.
fn selector(token: &str) -> serde_json::Value {
    serde_json::json!({
        "StartSelectorType": "CONTINUATION_TOKEN",
        "ContinuationToken": token,
    })
}

/// The fields of `token`, as this service spells a continuation token: the head, the log, the
/// cursor, the instant it was minted at and the stamp taken over them
/// (`crate::…state::continuation_token`). A row rewrites exactly one of them.
fn fields(token: &str) -> Vec<String> {
    token.split('-').map(str::to_string).collect()
}

/// `token` with its field `index` (counted from the FRONT) rewritten as `value`.
fn with_field(token: &str, index: usize, value: &str) -> String {
    let mut parts = fields(token);
    assert!(
        index < parts.len(),
        "setup: {token:?} has no field {index} to rewrite"
    );
    parts[index] = value.to_string();
    parts.join("-")
}

/// The field of a token's text that states the instant it was minted at, as a number.
fn mint_instant(token: &str) -> u64 {
    let parts = fields(token);
    let stated = parts
        .get(parts.len().saturating_sub(2))
        .cloned()
        .unwrap_or_default();
    stated
        .parse()
        .unwrap_or_else(|_| panic!("setup: {token:?} must state a mint instant, got {stated:?}"))
}

/// Where the mint instant and the stamp sit in a token's text.
fn mint_instant_field(token: &str) -> usize {
    fields(token).len().saturating_sub(2)
}

fn stamp_field(token: &str) -> usize {
    fields(token).len().saturating_sub(1)
}

/// The cursor field of a token's text.
fn cursor_field(token: &str) -> usize {
    fields(token).len().saturating_sub(3)
}

/// Assert that `response` is the modelled refusal of a token this service cannot decode, and
/// that it states nothing of the request.
fn assert_refused_as_undecodable(
    case: &str,
    response: &http::Response<Bytes>,
    token: &str,
    identifier: &str,
) {
    assert_eq!(
        status(response),
        INVALID_ARGUMENT_STATUS,
        "case {case:?}: expected HTTP {INVALID_ARGUMENT_STATUS}, got {} ({}) {:?}",
        status(response),
        error_code(response),
        json(response)
    );
    assert_eq!(
        error_code(response),
        INVALID_ARGUMENT_CODE,
        "case {case:?}: expected {INVALID_ARGUMENT_CODE}, got {:?}",
        error_code(response)
    );
    assert_eq!(
        message(response),
        UNDECODABLE_TOKEN_MESSAGE,
        "case {case:?}: expected the class's sentence, got {:?}",
        message(response)
    );
    let body = String::from_utf8_lossy(response.body()).to_string();
    assert!(
        !body.contains(ERROR_CODE_TAG) && !body.contains(ERROR_ID_TAG),
        "case {case:?}: a text this service never minted names no fragment of the stream, so \
         the answer must report no dropped fragment, got {body:?}"
    );
    let stated = message(response);
    assert!(
        !stated.contains(token) && !stated.contains(identifier),
        "case {case:?}: the refusal must state neither the token nor the stream, got {stated:?}"
    );
}

/// RULE: a continuation token of this stream's own log with any field of its text rewritten is
/// text this service never issued, so it is refused 400 `InvalidArgumentException` with the
/// one sentence for a token it cannot decode — never answered as a dropped fragment and never
/// as a credential whose window has closed.
#[tokio::test]
async fn a_rewritten_continuation_token_is_refused_as_one_this_service_cannot_decode() {
    let harness = Harness::new();
    let name = "forged-token-stream";
    let arn = harness.create_stream(name).await;
    harness.produce(Some(name), None, MEDIA);

    let read = harness
        .get_media(
            &serde_json::json!({ "StreamName": name }),
            serde_json::json!({ "StartSelectorType": "EARLIEST" }),
        )
        .await;
    assert_eq!(
        status(&read),
        200,
        "setup: the whole log must read back, got {} ({})",
        status(&read),
        error_code(&read)
    );
    let tokens: Vec<String> = split_payload("the seeding read", read.body(), MEDIA)
        .iter()
        .map(|chunk| chunk.tag(CONTINUATION_TOKEN_TAG))
        .collect();
    assert_eq!(
        tokens.len(),
        MEDIA.len(),
        "setup: expected one cursor per chunk, got {tokens:?}"
    );
    // The cursor handed out with the FIRST chunk: the one whose text the rows rewrite, and the
    // one whose unaltered text resumes with the chunks after it.
    let minted = tokens.first().cloned().unwrap_or_default();
    let other = tokens.last().cloned().unwrap_or_default();
    assert!(
        !minted.is_empty() && !other.is_empty() && minted != other,
        "setup: the two chunks must carry two different tokens, got {tokens:?}"
    );
    let stated_at = mint_instant(&minted);

    // (case, the text presented) — each row rewrites ONE field of a token this log really
    // handed out.
    let rows: Vec<(&str, String)> = vec![
        (
            "the mint instant one millisecond later",
            with_field(
                &minted,
                mint_instant_field(&minted),
                &(stated_at + 1).to_string(),
            ),
        ),
        (
            "the mint instant one millisecond earlier",
            with_field(
                &minted,
                mint_instant_field(&minted),
                &stated_at.saturating_sub(1).to_string(),
            ),
        ),
        (
            "the mint instant at the epoch",
            with_field(&minted, mint_instant_field(&minted), "0"),
        ),
        (
            "the mint instant far ahead of the clock",
            with_field(
                &minted,
                mint_instant_field(&minted),
                &stated_at.saturating_mul(2).to_string(),
            ),
        ),
        (
            "the cursor of another chunk's token",
            with_field(
                &minted,
                cursor_field(&minted),
                &fields(&other)
                    .get(cursor_field(&other))
                    .cloned()
                    .unwrap_or_default(),
            ),
        ),
        (
            "the stamp of another chunk's token",
            with_field(
                &minted,
                stamp_field(&minted),
                &fields(&other)
                    .get(stamp_field(&other))
                    .cloned()
                    .unwrap_or_default(),
            ),
        ),
        (
            "a stamp of nothing",
            with_field(
                &minted,
                stamp_field(&minted),
                &"0".repeat(
                    fields(&minted)
                        .get(stamp_field(&minted))
                        .map(String::len)
                        .unwrap_or_default(),
                ),
            ),
        ),
    ];

    // Both identifier forms address the one stream every row is presented against.
    let addressings: Vec<(&str, serde_json::Value, String)> = vec![
        (
            "by name",
            serde_json::json!({ "StreamName": name }),
            name.to_string(),
        ),
        (
            "by ARN",
            serde_json::json!({ "StreamARN": arn.clone() }),
            arn.clone(),
        ),
    ];

    for (row_case, presented) in &rows {
        assert_ne!(
            *presented, minted,
            "case {row_case:?}: the row must present a text other than the minted one"
        );
        for (addressing_case, addressing, identifier) in &addressings {
            let case = format!("{row_case} {addressing_case}");
            let response = harness.get_media(addressing, selector(presented)).await;
            assert_refused_as_undecodable(&case, &response, presented, identifier);
        }
    }

    // The positive control: the token as it was minted still resumes the read, so the rows
    // above refuse a rewritten text rather than every text.
    let resumed = harness
        .get_media(
            &serde_json::json!({ "StreamName": name }),
            selector(&minted),
        )
        .await;
    assert_eq!(
        status(&resumed),
        200,
        "case \"the minted text\": the token as it was handed out must resume the read, got {} \
         ({}) {:?}",
        status(&resumed),
        error_code(&resumed),
        json(&resumed)
    );
    let chunks = split_payload("the minted text", resumed.body(), &MEDIA[1..]);
    assert_eq!(
        chunks.len(),
        MEDIA.len() - 1,
        "case \"the minted text\": expected the {} chunks after the first, got {}",
        MEDIA.len() - 1,
        chunks.len()
    );
}
