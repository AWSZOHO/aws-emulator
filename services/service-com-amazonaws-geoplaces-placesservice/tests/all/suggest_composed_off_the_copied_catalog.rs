// SPDX-License-Identifier: CC0-1.0

//! Suggest's query-driven suggestions are composed from a COPY of the catalog.
//!
//! The part of a search handler whose cost is driven by the LENGTH of the caller's
//! query runs with the catalog guard RELEASED: the handler copies out everything its
//! response is composed from and drops the guard
//! ([`service_com_amazonaws_geoplaces_placesservice::state::copied_out`]) before
//! composing anything. For Suggest that copy is the page's records AND the
//! vocabulary its candidates carry — the categories and business chains a `Query`
//! suggestion stands for, and the words a partially typed one is completed to —
//! because matching that vocabulary against the words a caller typed, and
//! completing a partially typed word to one of them, is query-driven work.
//!
//! What this suite pins is that the copy is SUFFICIENT, which is what makes
//! composing off the guard emit what composing under it emitted: the `Query`
//! suggestions and the `QueryRefinements` a served response carries are exactly the
//! ones that same copy composes while ANOTHER caller owns the catalog for the whole
//! composition. That copy-sufficiency is all an out-of-process caller can observe of
//! the rule — the span of a handler's own guard is not visible from the wire — so it
//! is what is asserted here; the guard RELEASE itself is pinned where it is written,
//! on `copied_out` in `src/state/page.rs`.
//! `response_composed_off_the_catalog_lock` pins the rule for the place
//! items of all three query-driven handlers; the vocabulary copy is Suggest's own
//! half of it.
//!
//! The rows differ along the cost driver the rule is about: how much of a word the
//! query typed, how many words it typed, and the modeled ceiling of `QueryText`.

use std::sync::mpsc;
use std::time::Duration;

use serde_json::json;
use service_com_amazonaws_geoplaces_placesservice::state::{
    copied_out, QUERY_TEXT_MAX, SUGGEST_MAX_QUERY_REFINEMENTS, SUGGEST_MAX_RESULTS,
};
use service_com_amazonaws_geoplaces_placesservice::ComAmazonawsGeoplacesPlacesserviceState as Catalog;

use crate::places_catalog::Emulator;
use crate::suggest_suggestions::{of_kind, query_terms, refinements, ITEM_PLACE};

/// Suggest's route (`POST /v2/suggest`, this crate's `OPERATIONS.md`).
const SUGGEST: &str = "/v2/suggest";

/// How long waiting for the catalog to be taken by another caller may last before
/// the test gives up. Generous on purpose: what is waited for is the CONDITION that
/// the catalog is free, not an amount of time, so only a guard that is never
/// released makes this deadline matter.
const DEADLINE: Duration = Duration::from_secs(60);

/// Every `Query` suggestion and every `QueryRefinement` a Suggest response carries
/// is what the copy its handler took out of the catalog composes with the catalog
/// owned by another caller — however long the query is, because that composition
/// reads the copied vocabulary and the request's own text and nothing else.
#[tokio::test]
async fn suggest_terms_and_refinements_are_composed_off_the_copied_catalog() {
    let emulator = Emulator::new();
    // `QueryText` is modeled `len 1..200` ([`QUERY_TEXT_MAX`]), so the last row is
    // the most query-driven composition one request can ask for.
    let longest: String = std::iter::repeat("coffee Starb ")
        .flat_map(str::chars)
        .take(QUERY_TEXT_MAX)
        .collect();
    let rows: [(&str, &str); 5] = [
        ("one-partial-word", "Starb"),
        ("one-whole-word", "coffee"),
        ("two-words", "coffee shop"),
        ("three-words", "1600 Pennsylvania Ave"),
        ("longest-query-text", longest.as_str()),
    ];

    let mut reported_a_term = false;
    let mut reported_a_refinement = false;

    for (case, query) in rows {
        let body = emulator
            .post_ok(case, SUGGEST, &json!({"QueryText": query}))
            .await;

        // The copy the handler composes from: the vocabulary this query's candidates
        // carry, gathered under the guard — the walk is bounded by the CATALOG — and
        // the guard then released. This request names no area and no country filter,
        // so nothing narrows the candidates the catalog scored.
        let catalog = emulator.engine().state::<Catalog>();
        let vocabulary = {
            let state = catalog.lock();
            let mut candidates = state.text_candidates(query);
            state.order_by_relevance(&mut candidates);
            copied_out(state, |state| state.query_vocabulary(&candidates))
        };

        // Another caller takes the catalog and OWNS it for the whole composition
        // below, which is what releasing the guard is for.
        let (taken, took) = mpsc::channel();
        let (composed, compose) = mpsc::channel();
        let other = catalog.clone();
        let holder = std::thread::spawn(move || {
            let held = other.lock();
            taken.send(held.places.len()).expect("the waiting receiver");
            // Hold it until the composition has finished, then release it.
            let _ = compose.recv_timeout(DEADLINE);
            drop(held);
        });
        let held_places = took.recv_timeout(DEADLINE).unwrap_or_else(|_| {
            panic!(
                "case {case}: expected the catalog to be free once the copy was taken, \
                 it was still held"
            )
        });

        let composed_terms: Vec<(String, String)> = vocabulary
            .terms(query)
            .into_iter()
            .map(|term| (term.query_type.to_string(), term.term))
            .collect();
        let composed_refinements: Vec<(String, String, i64, i64)> = vocabulary
            .refinements(query, SUGGEST_MAX_QUERY_REFINEMENTS.page_size(None))
            .into_iter()
            .map(|refinement| {
                (
                    refinement.original_term,
                    refinement.refined_term,
                    i64::from(refinement.start_index),
                    i64::from(refinement.end_index),
                )
            })
            .collect();

        let _ = composed.send(());
        holder.join().expect("the catalog-holding thread");

        assert!(
            held_places > 0,
            "case {case}: expected the catalog the other caller took to hold records, \
             got {held_places}"
        );

        // The served response carries those same suggestions: the places the query
        // names first, then as many query terms as the `MaxResults`-bounded list
        // still has room for ("Default value: 20", `SuggestRequest$MaxResults`).
        let room = SUGGEST_MAX_RESULTS
            .page_size(None)
            .saturating_sub(of_kind(&body, ITEM_PLACE).len());
        let expected_terms: Vec<(String, String)> =
            composed_terms.iter().take(room).cloned().collect();
        let served = query_terms(&body);
        assert_eq!(
            served, expected_terms,
            "case {case}: expected the query suggestions composed off the copied \
             vocabulary, {expected_terms:?}, got {served:?}"
        );

        let served_refinements = refinements(&body);
        assert_eq!(
            served_refinements, composed_refinements,
            "case {case}: expected the refinements composed off the copied vocabulary, \
             {composed_refinements:?}, got {served_refinements:?}"
        );

        reported_a_term |= !served.is_empty();
        reported_a_refinement |= !served_refinements.is_empty();
    }

    assert!(
        reported_a_term,
        "case query-terms: expected the rows to report at least one query suggestion, \
         got none"
    );
    assert!(
        reported_a_refinement,
        "case refinements: expected the rows to report at least one refinement, got none"
    );
}
