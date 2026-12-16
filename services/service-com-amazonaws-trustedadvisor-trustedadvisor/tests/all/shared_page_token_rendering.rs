// SPDX-License-Identifier: CC0-1.0

//! Every paginated read of this service renders its cursor as a `nextToken`, and
//! reads one back, through the WORKSPACE's one rendering of a SEALED cursor.
//!
//! What this service states for itself is the CURSOR — the digest of the read's
//! scope, the separator and the key the page ended on — while how that cursor
//! becomes the opaque string on the wire, and how such a string becomes a cursor
//! again, is `service_common::page_tokens::sealed_page_token` /
//! `sealed_page_cursor`, shared
//! with every other paginated read of this workspace. So the rule pinned here is
//! that the two halves meet: **a token this service issues is exactly the shared
//! rendering of the cursor it carries, and a token the shared rendering produces
//! for a position of the read's own sequence resumes that read — while one the
//! shared rendering produces under another store's key names no position at
//! all.**
//!
//! The sealed half of that pair is the one these reads take, because the position
//! every one of them pages on is the NAME of a stored record; that nothing of
//! that name is readable in a token is pinned in
//! `tests/all/sealed_cursor_discloses_no_stored_name.rs`.
//!
//! The rows span the operations that mint and read a cursor through that one
//! path, at the account level and at the organization level alike, including the
//! lists taken under a parent resource — so a second rendering appearing in any
//! one of them has nowhere to hide.
//!
//! Every call is made as an account whose support plan includes the Trusted
//! Advisor API; the gate ahead of every handler is pinned in
//! `tests/all/support_level_gate.rs`.

use service_com_amazonaws_trustedadvisor_trustedadvisor::state::{
    scope_digest, service_state, PageTokenKey, SupportPlan,
};
use service_common::page_tokens::{sealed_page_cursor, sealed_page_token};
use smithy_server_runtime::MultiServiceRouter;

use crate::organization_recommendation_lifecycle::organization_recommendation_arn;
use crate::recommendation_loop::{
    call, emulator_on_plan, error_code, label, recommendation_arn, PRIORITIZED_CHECK_IDS,
};

/// What separates the digest of a cursor's scope from the key it points at.
/// Written out here rather than shared with `src/state.rs`: this suite reads the
/// halves of a cursor a token it was handed carries, as a caller can, and is not
/// a second copy of the crate's encoding.
const CURSOR_SEPARATOR: char = '\u{1f}';

/// How many characters the fixed-width stand-in a cursor carries for its scope is
/// written in — `service_common::page_tokens::scope_digest` is a hexadecimal
/// SHA-256 digest.
const DIGEST_CHARS: usize = 64;

/// A page size wider than any seeded sequence below, so a read taken with it
/// reports its whole sequence and hands back no cursor.
const WHOLE_SEQUENCE: i32 = 50;

/// A mounted emulator on a support plan that includes the Trusted Advisor API.
fn emulator() -> (MultiServiceRouter, std::sync::Arc<engine::InMemoryEngine>) {
    emulator_on_plan(SupportPlan::Business)
}

/// The reads driven below, as (operation, the URI with no query string): the
/// account-level listings, the organization-level listings, and one of each taken
/// under a parent resource. Every path label names a SEEDED resource whose
/// sequence holds more than one entry, so each row truncates at `maxResults=1`
/// and hands back a cursor of its own.
fn paginated_reads() -> Vec<(&'static str, String)> {
    // The prioritized check whose seeded resources are three, so both resource
    // listings have a sequence to page (source: the `SEED` table in
    // `src/state.rs`).
    let check = PRIORITIZED_CHECK_IDS[0];
    vec![
        ("ListChecks", "/v1/checks".to_string()),
        ("ListRecommendations", "/v1/recommendations".to_string()),
        (
            "ListRecommendationResources",
            format!(
                "/v1/recommendations/{}/resources",
                label(&recommendation_arn(check))
            ),
        ),
        (
            "ListOrganizationRecommendations",
            "/v1/organization-recommendations".to_string(),
        ),
        (
            "ListOrganizationRecommendationResources",
            format!(
                "/v1/organization-recommendations/{}/resources",
                label(&organization_recommendation_arn(check))
            ),
        ),
    ]
}

#[tokio::test]
async fn every_paginated_read_mints_and_reads_its_cursor_through_the_shared_rendering() {
    let (router, engine) = emulator();
    let store_key = service_state(&*engine)
        .expect("the engine carries this service's state")
        .lock()
        .page_token_key();
    // The key of another store — another emulator process, a restarted one —
    // whose rendering of this very cursor names no position here.
    let another_store = PageTokenKey::new();

    for (operation, base) in paginated_reads() {
        // This read's own first page, truncated to one entry so it hands back a
        // cursor.
        let (status, page) = call(&router, "GET", &format!("{base}?maxResults=1"), None).await;
        assert_eq!(
            status, 200,
            "case {operation}: expected 200 from the issuing read, got {status} with {page}"
        );
        let issued = page["nextToken"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {operation}: expected a nextToken on a truncated page, got {page}")
            })
            .to_string();

        // The shared READING answers the cursor the token carries: a scope digest
        // and the key the page ended on.
        let cursor = sealed_page_cursor(&store_key, &issued).unwrap_or_else(|| {
            panic!(
                "case {operation}: expected the shared rendering to read the issued token \
                 {issued:?}, got no cursor"
            )
        });
        let (digest, resumed_key) = cursor.split_once(CURSOR_SEPARATOR).unwrap_or_else(|| {
            panic!("case {operation}: expected a cursor of a scope and a key, got {cursor:?}")
        });
        assert_eq!(
            digest.chars().count(),
            DIGEST_CHARS,
            "case {operation}: expected a scope digest of {DIGEST_CHARS} characters, got \
             {digest:?}"
        );
        assert!(
            !resumed_key.is_empty(),
            "case {operation}: expected the cursor to name the key the page ended on, got \
             {cursor:?}"
        );

        // And the issued token IS the shared RENDERING of that cursor, byte for
        // byte: nothing of this service's own stands between the cursor it builds
        // and the string on the wire.
        assert_eq!(
            sealed_page_token(&store_key, &cursor),
            issued,
            "case {operation}: expected the issued token to be the shared rendering of \
             {cursor:?}, got {issued:?}"
        );

        // A token the SHARED rendering mints for a position of this read's own
        // sequence — the position before every entry, which no page of the read
        // ever ends on, so the value cannot have come from the read itself —
        // resumes it, and reports the whole sequence the unpaginated read does.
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
        let before_every_entry =
            sealed_page_token(&store_key, &format!("{digest}{CURSOR_SEPARATOR}"));
        let (status, resumed) = call(
            &router,
            "GET",
            &format!(
                "{base}?maxResults={WHOLE_SEQUENCE}&nextToken={}",
                label(&before_every_entry)
            ),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {operation}: expected a token the shared rendering minted to resume the \
             read, got {status} with {resumed}"
        );
        assert_eq!(
            resumed, whole,
            "case {operation}: expected the resumed read to report the whole sequence, got \
             {resumed}"
        );

        // The rendering authenticates: the same cursor rendered under another
        // store's key names no position, so the read refuses it rather than
        // seeking to it.
        let foreign = sealed_page_token(&another_store, &cursor);
        let (status, refused) = call(
            &router,
            "GET",
            &format!("{base}?maxResults=1&nextToken={}", label(&foreign)),
            None,
        )
        .await;
        assert_eq!(
            status, 400,
            "case {operation}: expected a cursor another store rendered to be refused, got \
             {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {operation}: expected ValidationException, got {refused}"
        );
    }
}

#[tokio::test]
async fn a_cursor_of_another_read_is_refused_although_the_rendering_is_shared() {
    let (router, engine) = emulator();
    let store_key = service_state(&*engine)
        .expect("the engine carries this service's state")
        .lock()
        .page_token_key();

    // The scope digest each read's own issued cursor carries, so a row can render
    // one read's scope for another read with the SHARED rendering: the form is
    // shared across the service's listings, the SEQUENCE a cursor names is not.
    let mut scopes: Vec<(&'static str, String, String)> = Vec::new();
    for (operation, base) in paginated_reads() {
        let (status, page) = call(&router, "GET", &format!("{base}?maxResults=1"), None).await;
        assert_eq!(
            status, 200,
            "case {operation}: expected 200 from the issuing read, got {status} with {page}"
        );
        let issued = page["nextToken"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {operation}: expected a nextToken on a truncated page, got {page}")
            })
            .to_string();
        let cursor = sealed_page_cursor(&store_key, &issued)
            .unwrap_or_else(|| panic!("case {operation}: expected a readable cursor in {issued:?}"));
        let (digest, _) = cursor.split_once(CURSOR_SEPARATOR).unwrap_or_else(|| {
            panic!("case {operation}: expected a cursor of a scope and a key, got {cursor:?}")
        });
        scopes.push((operation, base, digest.to_string()));
    }

    for (operation, base, _) in &scopes {
        for (other_operation, _, other_digest) in &scopes {
            if other_operation == operation {
                continue;
            }
            let case = format!("{operation} handed a cursor of {other_operation}");
            let token = sealed_page_token(&store_key, &format!("{other_digest}{CURSOR_SEPARATOR}"));
            let (status, body) = call(
                &router,
                "GET",
                &format!("{base}?maxResults=1&nextToken={}", label(&token)),
                None,
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case}: expected HTTP 400, got {status} with {body}"
            );
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case}: expected ValidationException, got {body}"
            );
        }
    }

    // The scope a read digests is its own: no two of these reads share one, which
    // is why the refusals above are refusals and not pages.
    for (operation, _, digest) in &scopes {
        assert!(
            scopes
                .iter()
                .filter(|(_, _, other)| other == digest)
                .count()
                == 1,
            "case {operation}: expected a scope digest no other read carries, got {digest:?}"
        );
        // And the digest really is this crate's stand-in for a scope, not some
        // other fixed-width value: the digest of the empty scope is one no read's
        // scope digests to.
        assert_ne!(
            *digest,
            scope_digest(""),
            "case {operation}: expected the digest of a read's own scope, got the digest of \
             the empty scope"
        );
    }
}
