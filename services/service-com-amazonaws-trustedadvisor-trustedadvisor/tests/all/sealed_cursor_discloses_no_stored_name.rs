// SPDX-License-Identifier: CC0-1.0

//! What a continuation token this service hands out DISCLOSES, driven over HTTP
//! through the same `MultiServiceRouter` the emulator serves with.
//!
//! Every paginated read of this service pages on the NAME of a stored record: the
//! check catalog resumes after a check's id, the recommendation listings after a
//! recommendation's ARN, the resource listings after a resource's ARN, and the
//! organization-level reads after a MEMBER account's recommendation or
//! recommendation-resource ARN — an ARN that carries the owning account's id as a
//! segment of itself. So the rule pinned here, over a table of all seven reads:
//! **a cursor whose position is the name of a stored record travels SEALED — the
//! issuing store reads its own position back out of the token, and nobody holding
//! the token reads that name, or the account id inside it, out of it — while the
//! position it names, the sequence it walks and the token a repeated read answers
//! with are exactly what they were.**
//!
//! Rows differ along the operation, the LEVEL the read is taken at (account and
//! organization), whether the list is taken under a parent resource, and the FORM
//! of the key the read pages on (a bare check id, a recommendation ARN, a
//! recommendation-resource ARN) — the three forms a key takes in this service.
//!
//! The seven reads and the second entry each one needs to truncate come from the
//! table in `tests/all/page_token_refusal_sentence.rs`, which pins the other half
//! of the same token: WHICH values a read resumes from. How the cursor is
//! rendered is `tests/all/shared_page_token_rendering.rs`, and what its scope
//! carries is `tests/all/cursor_scope_encoding.rs`.
//!
//! Every call is made as an account whose support plan includes the Trusted
//! Advisor API; the gate ahead of every handler is pinned in
//! `tests/all/support_level_gate.rs`.

use serde_json::Value;
use service_common::page_tokens::sealed_page_cursor;

use crate::page_token_refusal_sentence::{
    emulator_with_two_entries_in_every_read, paginated_reads,
};
use crate::recommendation_loop::{call, label};

/// What separates the digest of a cursor's scope from the key it points at.
/// Written out here rather than shared with `src/state.rs`: this suite reads the
/// halves the ISSUING store unseals for it, not a second copy of the encoding.
const CURSOR_SEPARATOR: char = '\u{1f}';

/// How many characters the fixed-width stand-in a cursor carries for its scope is
/// written in — `service_common::page_tokens::scope_digest` is a hexadecimal
/// SHA-256 digest.
const DIGEST_CHARS: usize = 64;

/// The prefix every ARN of this service's own resources starts with — the ARN
/// patterns `AccountRecommendationArn`, `RecommendationResourceArn` and
/// `CheckSummary$arn` all begin `arn:aws:trustedadvisor:`. A token that carried
/// its cursor in the clear would show it to anyone holding the token.
const ARN_PREFIX: &str = "arn:aws:trustedadvisor:";

/// A page size wider than any sequence this suite walks, so a read taken with it
/// reports its whole sequence in one page.
const WHOLE_SEQUENCE: i32 = 50;

/// How many single-entry pages a walk below may take before it is a defect rather
/// than a long sequence: far more pages than the seeded store holds entries in any
/// one of these reads.
const PAGES_AT_MOST: usize = 200;

/// The entries a paginated response reports: its one top-level array, whatever
/// the list member of that operation is called.
///
/// Every paginated output of this service models exactly two members — the list
/// and `nextToken` (`smithy_query(query="operation",operation="ListChecks,
/// ListRecommendations,ListRecommendationResources,ListOrganizationRecommendations,
/// ListOrganizationRecommendationAccounts,ListOrganizationRecommendationResources,
/// ListRecommendationsForResource",
/// model_path="services/service-com-amazonaws-trustedadvisor-trustedadvisor/smithy-model/com-amazonaws-trustedadvisor-trustedadvisor.json")`),
/// so one reader serves all seven rows and no row has to name its own member.
fn entries(case: &str, body: &Value) -> Vec<Value> {
    let object = body
        .as_object()
        .unwrap_or_else(|| panic!("case {case}: expected a JSON object, got {body}"));
    let arrays: Vec<&Value> = object
        .iter()
        .filter(|(_, value)| value.is_array())
        .map(|(_, value)| value)
        .collect();
    assert_eq!(
        arrays.len(),
        1,
        "case {case}: expected one list member in the page, got {} in {body}",
        arrays.len()
    );
    arrays[0]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: expected an array, got {body}"))
        .clone()
}

/// The `nextToken` a page carries, or `None` when it names no next page.
fn next_token(body: &Value) -> Option<String> {
    body["nextToken"].as_str().map(str::to_string)
}

#[tokio::test]
async fn no_paginated_read_discloses_the_stored_name_its_cursor_points_at() {
    let (router, store_key) = emulator_with_two_entries_in_every_read();
    let account = engine::EMULATOR_ACCOUNT_ID;

    for (operation, base) in paginated_reads() {
        // This read's own first page, truncated to one entry so it hands back a
        // cursor that points at the stored record the page ended on.
        let (status, page) = call(&router, "GET", &format!("{base}?maxResults=1"), None).await;
        assert_eq!(
            status, 200,
            "case {operation}: expected 200 from the issuing read, got {status} with {page}"
        );
        let issued = next_token(&page).unwrap_or_else(|| {
            panic!("case {operation}: expected a nextToken on a truncated page, got {page}")
        });

        // The ISSUING store still reads its own position back: a sealed cursor is
        // a cursor, so the token names the scope of this read and the key it
        // ended on.
        let cursor = sealed_page_cursor(&store_key, &issued).unwrap_or_else(|| {
            panic!(
                "case {operation}: expected the issuing store's key to unseal the token \
                 {issued:?}, got no cursor"
            )
        });
        let (digest, key) = cursor.split_once(CURSOR_SEPARATOR).unwrap_or_else(|| {
            panic!("case {operation}: expected a cursor of a scope and a key, got {cursor:?}")
        });
        assert_eq!(
            digest.chars().count(),
            DIGEST_CHARS,
            "case {operation}: expected a scope digest of {DIGEST_CHARS} characters, got \
             {digest:?}"
        );
        // And the key really is the NAME of a stored record — a name the page that
        // ended on it reports, or an ARN of this service, which carries the owning
        // account's id as a segment of itself — which is why it may not travel in
        // the clear.
        assert!(
            !key.is_empty(),
            "case {operation}: expected the cursor to name the record the page ended on, got \
             {cursor:?}"
        );
        assert!(
            page.to_string().contains(key) || key.starts_with(ARN_PREFIX),
            "case {operation}: expected the cursor's key {key:?} to be the name of a stored \
             record — one the page itself reports, or an ARN of this service — got {page}"
        );

        // Nothing of that name is readable in the token a caller was handed, in
        // the string on the wire or in the bytes it renders: not the key, not the
        // account id an ARN carries, and not the ARN form itself.
        let bytes = ::aws_smithy_types::base64::decode(&issued).unwrap_or_else(|error| {
            panic!("case {operation}: expected an issued token to be base64 ({error})")
        });
        for secret in [key, account, ARN_PREFIX] {
            assert!(
                !issued.contains(secret),
                "case {operation}: expected {secret:?} not to be readable in the token \
                 {issued:?}"
            );
            assert!(
                bytes.len() >= secret.len()
                    && !bytes
                        .windows(secret.len())
                        .any(|window| window == secret.as_bytes()),
                "case {operation}: expected {secret:?} not to be readable in the token's bytes"
            );
        }

        // One position of one listing still travels as ONE token: a read repeated
        // answers the same way, which is what a reporting operation owes a client.
        let (status, again) = call(&router, "GET", &format!("{base}?maxResults=1"), None).await;
        assert_eq!(
            status, 200,
            "case {operation}: expected 200 from the repeated read, got {status} with {again}"
        );
        assert_eq!(
            next_token(&again).as_deref(),
            Some(issued.as_str()),
            "case {operation}: expected the repeated read to answer with the same token, got \
             {again}"
        );
    }
}

#[tokio::test]
async fn following_the_sealed_cursors_walks_every_entry_exactly_once() {
    let (router, _store_key) = emulator_with_two_entries_in_every_read();

    for (operation, base) in paginated_reads() {
        // The whole sequence in one page, which the walk below must reproduce
        // entry for entry and in order.
        let (status, whole) = call(
            &router,
            "GET",
            &format!("{base}?maxResults={WHOLE_SEQUENCE}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {operation}: expected 200 from the whole-sequence read, got {status} with \
             {whole}"
        );
        assert_eq!(
            next_token(&whole),
            None,
            "case {operation}: expected the whole sequence to name no next page, got {whole}"
        );
        let expected = entries(operation, &whole);
        assert!(
            expected.len() > 1,
            "case {operation}: expected a sequence of more than one entry to page, got \
             {expected:?}"
        );

        // The same sequence walked one entry at a time, each page resumed from the
        // sealed cursor the page before it handed back.
        let mut walked: Vec<Value> = Vec::new();
        let mut token: Option<String> = None;
        for page_number in 1..=PAGES_AT_MOST {
            let path = match &token {
                Some(token) => format!("{base}?maxResults=1&nextToken={}", label(token)),
                None => format!("{base}?maxResults=1"),
            };
            let (status, page) = call(&router, "GET", &path, None).await;
            assert_eq!(
                status, 200,
                "case {operation}: expected 200 from page {page_number}, got {status} with {page}"
            );
            walked.extend(entries(operation, &page));
            token = next_token(&page);
            if token.is_none() {
                break;
            }
            assert!(
                page_number < PAGES_AT_MOST,
                "case {operation}: expected the walk to reach the end of the sequence within \
                 {PAGES_AT_MOST} pages, got {} entries so far",
                walked.len()
            );
        }
        assert_eq!(
            walked, expected,
            "case {operation}: expected following the cursors to report the whole sequence once \
             and in order, got {walked:?}"
        );
    }
}
