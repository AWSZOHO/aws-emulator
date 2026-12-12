// SPDX-License-Identifier: CC0-1.0

//! Whether a continuation token this service never MINTED resumes a listing, driven over
//! the wire.
//!
//! Every case goes through the real router (the harness `tests/all/application_lifecycle.rs`
//! owns), so the restJson1 routing, the boundary constraint validation, the handler and the
//! response serialization all run exactly as they do in the emulator binary.
//!
//! RULE under test: a `NextToken` is this service's own opaque value, so the only value
//! that resumes a page is one the listing itself minted for that scope — a value shaped
//! exactly like one it minted, around a position it never handed out, is refused (the 400
//! `ValidationException` each paged operation models for a `NextToken` it cannot resolve)
//! rather than applied as a cursor, which is what keeps a walk over the tokens reporting
//! every item exactly once and never answering an empty page for a token nothing issued.
//! The same holds across stores: the secret a token is authenticated under belongs to the
//! store that handed it out, so another store refuses it.
//!
//! The rows span what the rule generalises over: every paged listing of this service, each
//! driven at the scope it is paged over (the nine rows `tests/all/page_token_spelling.rs`
//! builds), crossed with each way an issued token can be altered and still have the shape
//! of a minted one — a key byte dropped, two dropped, the last key byte re-written above
//! and below the one issued, one and two key bytes appended, and a byte re-written in the
//! middle of the token — plus a bounded family of ARBITRARY alterations from one fixed
//! seed, which is where in the token the alteration lands. Each row also pins that the
//! token the listing did hand out still resumes afterwards and that the listing's own walk
//! is unchanged by the refusals. One further row is the same listing in another store.
//!
//! `tests/all/page_token_spelling.rs` pins the other renderings of an issued token,
//! `tests/all/page_token_scope.rs` the listing and scope a token names a position in, and
//! `tests/all/sub_check_results.rs` the families of value that carry no listing marker at
//! all.

use serde_json::{json, Value};
use service_com_amazonaws_ssmsap_ssmsap::state::MAX_PAGE_SIZE;

use crate::application_lifecycle::{valid_registration, Emulator};
use crate::page_token_spelling::{fixture, items, next_token, request, walk, Case};
use crate::validation_message_rendering::{message, VALIDATION_EXCEPTION};

/// The path `ListApplications` is bound to (`smithy_query(query="digest")`), which the
/// cross-store row is driven on.
const APPLICATIONS: &str = "/list-applications";

/// The shortest value the modelled `NextToken` pattern admits (`^.{16,2048}$`,
/// `smithy_query(query="shape", shape="NextToken")`): every value the rows present is at
/// least this long, so the boundary validator admits it and the refusal under test is the
/// handler's own.
const MIN_TOKEN_LENGTH: usize = 16;

/// The seed the arbitrary alterations are drawn from, so a failing case is reproducible
/// from this file alone.
const SEED: u64 = 0x5F3A_C1D9_2B74_6E15;

/// How many arbitrary alterations each row is driven with.
const ARBITRARY_CASES: usize = 8;

/// The hexadecimal rendering of one byte, as a token is written in.
fn byte(value: u8) -> String {
    ::hex::encode([value])
}

/// An issued token with its trailing byte — the last byte of the key it names a position
/// by — replaced by `value`.
fn last_byte_replaced(token: &str, value: u8) -> String {
    format!("{}{}", &token[..token.len() - 2], byte(value))
}

/// Every alteration of `token` that leaves a value with the SHAPE of a minted token:
/// lower-case hexadecimal throughout, wide enough to carry what a minted token carries,
/// and a position behind it that the listing never handed out.
///
/// `'A'` and `'Z'` are the two directions a key can be moved in — a key sorting BELOW the
/// position the caller reached (which a listing that accepted it would report items for a
/// second time) and one sorting ABOVE every item of the scope (which it would report
/// nothing at all for).
fn alterations(token: &str) -> Vec<(String, String)> {
    let candidates = vec![
        (
            "the last key byte dropped".to_string(),
            token[..token.len() - 2].to_string(),
        ),
        (
            "the last two key bytes dropped".to_string(),
            token[..token.len() - 4].to_string(),
        ),
        (
            "the last key byte raised".to_string(),
            last_byte_replaced(token, b'Z'),
        ),
        (
            "the last key byte lowered".to_string(),
            last_byte_replaced(token, b'A'),
        ),
        (
            "a key byte appended".to_string(),
            format!("{token}{}", byte(b'Z')),
        ),
        (
            "two key bytes appended".to_string(),
            format!("{token}{}{}", byte(b'Z'), byte(b'A')),
        ),
        ("a byte re-written in the middle".to_string(), {
            let middle = (token.len() / 4) * 2;
            let replacement = if token[middle..middle + 2] == byte(b'Z') {
                byte(b'A')
            } else {
                byte(b'Z')
            };
            format!(
                "{}{replacement}{}",
                &token[..middle],
                &token[middle + 2..]
            )
        }),
    ];
    distinct(token, candidates)
}

/// `ARBITRARY_CASES` alterations drawn from [`SEED`]: at a byte position anywhere in the
/// token, either that byte re-written, the token cut short there, or a byte appended.
///
/// The draw is a linear congruential sequence (the one Numerical Recipes publishes), so
/// the family is the same on every machine and every run.
fn arbitrary_alterations(token: &str) -> Vec<(String, String)> {
    let mut state = SEED;
    let mut next = move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as usize
    };
    let bytes = token.len() / 2;
    let mut candidates: Vec<(String, String)> = Vec::new();
    for case in 0..ARBITRARY_CASES {
        let at = next() % bytes;
        let value = (next() % 256) as u8;
        let (label, altered) = match case % 3 {
            0 => (
                format!("byte {at} re-written as {value:#04x}"),
                format!(
                    "{}{}{}",
                    &token[..at * 2],
                    byte(value),
                    &token[(at + 1) * 2..]
                ),
            ),
            1 => (
                format!("cut short at byte {at}"),
                token[..at * 2].to_string(),
            ),
            _ => (
                format!("byte {value:#04x} appended"),
                format!("{token}{}", byte(value)),
            ),
        };
        candidates.push((format!("seed {SEED:#x}: {label}"), altered));
    }
    distinct(token, candidates)
}

/// The candidates that are a value of their own: different from the issued token, long
/// enough for the modelled `NextToken` pattern, and not a repeat of another candidate.
fn distinct(token: &str, candidates: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut kept: Vec<(String, String)> = Vec::new();
    for (label, candidate) in candidates {
        if candidate != token
            && candidate.len() >= MIN_TOKEN_LENGTH
            && !kept.iter().any(|(_, seen)| *seen == candidate)
        {
            kept.push((label, candidate));
        }
    }
    kept
}

/// Present one altered token to a listing and require the modelled refusal of it.
async fn refused(emulator: &Emulator, case: &Case, label: &str, altered: &str) {
    let name = &case.label;
    let reply = request(emulator, case, None, Some(altered)).await;
    assert_eq!(
        reply.status, 400,
        "case {name:?} / {label} ({altered:?}): expected 400, got {reply:?}"
    );
    assert_eq!(
        reply.code(),
        VALIDATION_EXCEPTION,
        "case {name:?} / {label}: expected {VALIDATION_EXCEPTION}, got {reply:?}"
    );
    let expected = format!("NextToken {altered} is not a valid pagination token");
    let stated = message(&reply);
    assert_eq!(
        stated, expected,
        "case {name:?} / {label}: expected {expected:?}, got {stated:?}"
    );
    assert!(
        reply.member(case.items).is_none(),
        "case {name:?} / {label}: a refusal reports no items, got {reply:?}"
    );
}

/// RULE: only a token a listing itself minted resumes it — an issued token with its key
/// altered, cut short or extended carries no position this listing handed out, so it is
/// refused with the 400 `ValidationException` naming the member and the value rather than
/// used as a cursor, and the listing goes on reporting every item it holds exactly once.
#[tokio::test]
async fn an_altered_token_is_refused_by_every_paged_listing() {
    let (emulator, cases) = fixture().await;

    for case in &cases {
        let label = &case.label;

        // What the listing holds, before any altered token is presented to it.
        let whole = walk(&emulator, case, None).await;
        assert!(
            whole.len() >= 2,
            "case {label:?}: the row needs the listing to hold at least two items, got {}",
            whole.len()
        );

        // The token the listing hands out, one item in.
        let first = request(&emulator, case, Some(1), None).await;
        assert_eq!(
            first.status, 200,
            "case {label:?}: expected 200, got {first:?}"
        );
        let token = next_token(&first).unwrap_or_else(|| {
            panic!("case {label:?}: expected the listing to hand out a token, got {first:?}")
        });

        let altered = alterations(&token);
        assert!(
            altered.len() >= 5,
            "case {label:?}: expected the alterations of {token:?} to be values of their \
             own, got {altered:?}"
        );
        let arbitrary = arbitrary_alterations(&token);
        assert!(
            !arbitrary.is_empty(),
            "case {label:?}: expected arbitrary alterations of {token:?}, got none"
        );
        for (spelling, candidate) in altered.iter().chain(arbitrary.iter()) {
            refused(&emulator, case, spelling, candidate).await;
        }

        // The token the listing DID hand out still resumes, at the position it names,
        // whatever page size follows it: the refusals narrowed nothing it did issue.
        for max_results in [Some(1), Some(2), Some(MAX_PAGE_SIZE), None] {
            let page = request(&emulator, case, max_results, Some(&token)).await;
            assert_eq!(
                page.status, 200,
                "case {label:?} at MaxResults {max_results:?}: expected 200, got {page:?}"
            );
            let reported = items(&page, case.items);
            let wanted: Vec<Value> = whole[1..]
                .iter()
                .take(max_results.unwrap_or(MAX_PAGE_SIZE) as usize)
                .cloned()
                .collect();
            assert_eq!(
                reported, wanted,
                "case {label:?} at MaxResults {max_results:?}: expected the items after the \
                 first, got {reported:?}"
            );
        }

        // And the refusals left the listing reporting every item it holds, exactly once
        // and in one order, whatever page size it is walked at.
        for max_results in [Some(1), Some(2), None] {
            let walked = walk(&emulator, case, max_results).await;
            assert_eq!(
                walked, whole,
                "case {label:?} at MaxResults {max_results:?}: expected every item exactly \
                 once, got {walked:?}"
            );
        }
    }
}

/// The two applications the cross-store row registers in each store.
const APPLICATION_ONE: &str = "hdb-store-one";
const APPLICATION_TWO: &str = "hdb-store-two";

/// RULE, the same one across stores: the secret a token is authenticated under belongs to
/// the store that handed the token out, so the same listing of ANOTHER store — another
/// emulator process, a restarted one — refuses it rather than seeking into items of its own
/// by the position it names.
#[tokio::test]
async fn a_token_of_another_store_is_refused() {
    let issuer = Emulator::new();
    let other = Emulator::new();

    // The SAME two applications in both stores, so the position the token names is one the
    // other store holds an item at too: what refuses it there is the store it was minted
    // in, and nothing about the items.
    for store in [&issuer, &other] {
        for id in [APPLICATION_ONE, APPLICATION_TWO] {
            let reply = store
                .send("/register-application", valid_registration(id, "HANA"))
                .await;
            assert_eq!(
                reply.status, 200,
                "case {id:?}: expected 200 from RegisterApplication, got {reply:?}"
            );
        }
    }

    let first = issuer.send(APPLICATIONS, json!({"MaxResults": 1})).await;
    assert_eq!(first.status, 200, "expected 200, got {first:?}");
    let token = next_token(&first)
        .unwrap_or_else(|| panic!("expected the listing to hand out a token, got {first:?}"));

    // The store that minted it resumes from it, at the second of its two applications.
    let resumed = issuer
        .send(APPLICATIONS, json!({"NextToken": token}))
        .await;
    assert_eq!(
        resumed.status, 200,
        "a store resumes from its own token, got {resumed:?}"
    );
    let reported: Vec<Value> = resumed
        .member("Applications")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        reported.len(),
        1,
        "expected the one application after the first, got {reported:?}"
    );

    // The other store does not: it minted no such value.
    let refused = other
        .send(APPLICATIONS, json!({"NextToken": token}))
        .await;
    assert_eq!(refused.status, 400, "expected 400, got {refused:?}");
    assert_eq!(
        refused.code(),
        VALIDATION_EXCEPTION,
        "expected {VALIDATION_EXCEPTION}, got {refused:?}"
    );
    let expected = format!("NextToken {token} is not a valid pagination token");
    let stated = message(&refused);
    assert_eq!(stated, expected, "expected {expected:?}, got {stated:?}");

    // And its own listing is untouched by the refusal: both of its applications, once.
    let whole = other.send(APPLICATIONS, json!({})).await;
    let listed: Vec<Value> = whole
        .member("Applications")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        listed.len(),
        2,
        "expected the other store to report both its applications, got {whole:?}"
    );
}
