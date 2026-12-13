// SPDX-License-Identifier: CC0-1.0

//! The modelled `TagMap` entry maximum, counted by a HANDLER, against the same maximum
//! counted by the centralized constraint walk.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is
//! what a signed AWS SDK request observes.
//!
//! The rule under test: a modelled bound this service's own handler counts is answered in the
//! words this service answers that same bound in when the walk counts it. `TagResource` merges
//! the request's pairs into the set the contact already holds, so the count that can pass the
//! walk and still break the modelled maximum is the count of the MERGED set — the walk sees the
//! request and never the store — and a refusal of it therefore comes from the handler. The
//! maximum broken is the one modelled maximum either way, so the answer is the schema layer's
//! property-count finding over the count at fault, carrying the modelled `reason` and blaming
//! no member, exactly as the parent suite pins it for a request map past the same maximum.
//!
//! Each row is checked twice over: against the sentence this suite TRANSCRIBES, and against
//! the answer the walk itself gives for a request carrying that row's merged count, read off
//! the wire — so the two paths can only agree by stating one sentence.
//!
//! A child module of `refusal_wording` rather than a suite of its own: it is the same rule
//! about the same answers, and it drives that suite's harness and reads its transcribed
//! expectations rather than growing a second copy of either.

use std::collections::BTreeMap;

use super::{blamed_members, generated, message, reason, too_many_properties, FIELD_VALIDATION_FAILED};
use crate::email_contacts::{emulator, error_code};
use crate::resource_tag_writes::{tag, TAG_MUTATION_SUCCESS_STATUS};
use crate::resource_tags::{create_tagged, pair, tag_map, tags_ok, MAX_TAGS};

/// A set of `count` pairs the CONTACT already holds, keyed apart from the keys a request
/// below adds, so a row's merged count is its held count plus the keys its request introduces.
fn held(count: usize) -> BTreeMap<String, String> {
    (0..count)
        .map(|n| pair(&format!("held-{n:04}"), &format!("value-{n:04}")))
        .collect()
}

/// A set of `count` pairs no contact of these rows holds, so every one of them is a key the
/// request introduces.
fn fresh(count: usize) -> BTreeMap<String, String> {
    (0..count)
        .map(|n| pair(&format!("fresh-{n:04}"), &format!("value-{n:04}")))
        .collect()
}

/// `entries` with a value replaced at the first key [`held`] mints: a pair that changes a
/// value rather than adding one, so it does not grow the merged set.
fn replacing_a_held_key(mut entries: BTreeMap<String, String>) -> BTreeMap<String, String> {
    entries.insert("held-0000".to_string(), "replaced".to_string());
    entries
}

/// One `TagResource` call whose merge would take the stored set past the modelled maximum.
struct Merge {
    /// What this row varies, named in every assertion.
    what: &'static str,
    /// The set the contact holds before the call.
    held: BTreeMap<String, String>,
    /// The pairs the call submits — itself inside every constraint the shape declares, so
    /// nothing in front of the handler can refuse it.
    requested: BTreeMap<String, String>,
    /// How many entries the merged set would have carried: the count the answer must state.
    merged: usize,
}

/// Every row submits a map the walk admits and would leave a set past the modelled maximum,
/// and the rows differ along what the rule generalises over: how many entries the contact
/// already holds (the maximum, one below it, half of it), how many keys the request
/// introduces (one, two, seven, a whole map of them), whether it also replaces keys the
/// contact holds, and how far past the maximum the merged count therefore reaches.
fn merge_table() -> Vec<Merge> {
    vec![
        Merge {
            what: "one new key onto a set at the maximum",
            held: held(MAX_TAGS),
            requested: fresh(1),
            merged: MAX_TAGS + 1,
        },
        Merge {
            what: "one new key beside a value the same request replaces",
            held: held(MAX_TAGS),
            requested: replacing_a_held_key(fresh(1)),
            merged: MAX_TAGS + 1,
        },
        Merge {
            what: "seven new keys onto a set at the maximum",
            held: held(MAX_TAGS),
            requested: fresh(7),
            merged: MAX_TAGS + 7,
        },
        Merge {
            what: "two new keys onto a set one below the maximum",
            held: held(MAX_TAGS - 1),
            requested: fresh(2),
            merged: MAX_TAGS + 1,
        },
        Merge {
            what: "the largest map the shape admits onto a half-full set",
            held: held(MAX_TAGS / 2),
            requested: fresh(MAX_TAGS),
            merged: MAX_TAGS / 2 + MAX_TAGS,
        },
    ]
}

#[tokio::test]
async fn a_merge_past_the_entry_maximum_reads_like_a_request_map_past_it() {
    let table = merge_table();
    assert!(
        table.len() >= 5,
        "the table must span the class, got {} rows",
        table.len()
    );

    for (index, case) in table.iter().enumerate() {
        // One account per row: the published per-account email-contact quota bounds how many
        // contacts one account may hold, and these rows are about the answer's wording.
        let em = emulator();
        assert!(
            case.requested.len() <= MAX_TAGS,
            "case {:?}: the submitted map must be one the walk admits, got {} entries",
            case.what,
            case.requested.len()
        );
        let introduced = case
            .requested
            .keys()
            .filter(|key| !case.held.contains_key(key.as_str()))
            .count();
        assert_eq!(
            case.held.len() + introduced,
            case.merged,
            "case {:?}: the row must state the count its merge would leave",
            case.what
        );
        assert!(
            case.merged > MAX_TAGS,
            "case {:?}: the row must take the set past the maximum, got {}",
            case.what,
            case.merged
        );

        let arn = create_tagged(&em, &format!("merging-{index}"), Some(&case.held)).await;
        let (status, body) = tag(&em, &arn, &case.requested).await;
        assert_eq!(
            status, 400,
            "case {:?}: a merge past the maximum must be refused, got {status} / {body:?}",
            case.what
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {:?}: expected ValidationException, got {body:?}",
            case.what
        );

        // The sentence this suite transcribes for the schema layer's finding, over the count
        // the merge would have left and the modelled maximum.
        let stated = message(&body);
        let expected = too_many_properties(case.merged, MAX_TAGS);
        assert_eq!(
            stated, expected,
            "case {:?}: expected {expected:?}, got {stated:?}",
            case.what
        );
        assert_eq!(
            reason(&body),
            FIELD_VALIDATION_FAILED,
            "case {:?}: expected the reason {FIELD_VALIDATION_FAILED:?}, got {body:?}",
            case.what
        );
        let blamed = blamed_members(&body);
        assert!(
            blamed.is_empty(),
            "case {:?}: a sentence reporting no member blames none, got {blamed:?}",
            case.what
        );

        // The SAME count, broken on the request's own map, so the walk in front of the
        // handler is what counts it: the two sentences are read off the wire and compared,
        // which is what tells one renderer from two.
        let other = create_tagged(&em, &format!("walked-{index}"), None).await;
        let (walked_status, walked_body) = tag(&em, &other, &generated(case.merged)).await;
        assert_eq!(
            walked_status, status,
            "case {:?}: the same count on the request's own map must carry the same status, \
             got {walked_status} / {walked_body:?}",
            case.what
        );
        assert_eq!(
            message(&walked_body),
            stated,
            "case {:?}: a bound the handler counted must read like one the walk counted, got \
             {:?} against {stated:?}",
            case.what,
            message(&walked_body)
        );
        assert_eq!(
            reason(&walked_body),
            reason(&body),
            "case {:?}: both layers must state one reason, got {:?}",
            case.what,
            reason(&walked_body)
        );
        assert_eq!(
            blamed_members(&walked_body),
            blamed,
            "case {:?}: both layers must blame the same members, got {:?}",
            case.what,
            blamed_members(&walked_body)
        );

        // A refused merge persists nothing, so the sentence is all the call did.
        let reported = tags_ok(&em, &arn).await;
        assert_eq!(
            reported, case.held,
            "case {:?}: a refused merge must leave the stored set alone, got {} pairs",
            case.what,
            reported.len()
        );
    }
}

/// The bound itself: a merge that lands ON the modelled maximum is served, so the refusal
/// above belongs to the count past the maximum and not to merging into a full set.
#[tokio::test]
async fn a_merge_that_lands_on_the_entry_maximum_is_served() {
    // (case, the set held, the pairs submitted)
    let rows = [
        (
            "the last free slot filled by one new key",
            held(MAX_TAGS - 1),
            fresh(1),
        ),
        (
            "a set at the maximum whose values are replaced",
            held(MAX_TAGS),
            tag_map([pair("held-0000", "replaced"), pair("held-0199", "replaced")]),
        ),
        (
            "half a set filled to the maximum at once",
            held(MAX_TAGS / 2),
            fresh(MAX_TAGS / 2),
        ),
    ];

    for (index, (case, start, requested)) in rows.into_iter().enumerate() {
        let em = emulator();
        let arn = create_tagged(&em, &format!("landing-{index}"), Some(&start)).await;
        let (status, body) = tag(&em, &arn, &requested).await;
        assert_eq!(
            status, TAG_MUTATION_SUCCESS_STATUS,
            "case {case:?}: a merge inside the maximum must be served \
             {TAG_MUTATION_SUCCESS_STATUS}, got {status} / {body:?}"
        );

        let mut expected = start.clone();
        expected.extend(requested.clone());
        assert_eq!(
            expected.len(),
            MAX_TAGS,
            "case {case:?}: the row must land on the maximum, got {} entries",
            expected.len()
        );
        let reported = tags_ok(&em, &arn).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: the merged set must be the one stored, got {} pairs",
            reported.len()
        );
    }
}
