Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 56fecc6c8fc3f195d065c0b0e92f10170e4ba8bf

# Suggest composes its response under the catalog lock the sibling handlers deliberately release

_Filed: 2026-12-12T22:46:54Z_
_Operation: Suggest | Class: maintainability_

> _Note: this issue was identified against the code base at commit `56fecc6c8fc3f195d065c0b0e92f10170e4ba8bf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Two handlers in this crate implement the same rule by hand: the part of a handler whose cost is driven by the LENGTH of the caller's query must run OUTSIDE the catalog guard, so the page's records are cloned out, `drop(state)` is called, and only then are the items composed. `Autocomplete` does it (autocomplete.rs:318-327) and `Geocode` does it (geocode.rs:356-379), each with its own copy of the copy-out-then-drop sequence.

`Suggest` does exactly the same kind of query-length-driven composition and never releases the guard: `suggest.rs:226` takes `state.lock()` and the file contains no `drop(state)` at all (a grep over `src/ops` finds `drop(state)` only in autocomplete.rs:327 and geocode.rs:379). Under that held guard Suggest

* computes per-result `highlights(&title, &label, &query_tokens)` for every item (suggest.rs:396, inside the `map` at suggest.rs:360-401) — the same per-result highlight scan that Autocomplete moved out from under the lock,
* walks every candidate's category and business-chain vocabulary, normalizing each term against the query tokens, in `state.query_terms(query_text, &candidates)` (suggest.rs:403),
* builds the refinement vocabulary over every candidate and compares each typed word against it in `state.query_refinements(query_text, &candidates, ...)` (suggest.rs:428).

So the one rule the crate states twice is absent in the third handler that needs it: a single Suggest request with a long `QueryText` (up to the modelled `len 1..200`) holds the shared catalog against every other geo-places request while its own response is assembled — precisely what the sibling comments say must not happen. The fix is to express that rule once (clone the page out and release the guard before composing) and have Suggest use it; every response field and every existing test stays byte-for-byte identical, because the composition reads only cloned records and the request's own tokens.

## Evidence

The rule, implemented copy #1 — `src/ops/autocomplete.rs:318-327`:
```
        // Composing the items is the one part of this handler driven by the LENGTH
        // of the caller's query, so it runs OUTSIDE the catalog lock: the records it
        // reports (at most `AUTOCOMPLETE_MAX_RESULTS_CEILING` of them) are copied
        // out and the guard released, so no caller's query can hold the catalog
        // against the others while its own response is assembled.
        let page: Vec<(crate::state::PlaceRecord, crate::state::Scored)> = candidates
            .iter()
            .map(|candidate| (state.places[candidate.index].clone(), *candidate))
            .collect();
        drop(state);
```

The rule, implemented copy #2 — `src/ops/geocode.rs:356-379`:
```
        // Composing the items is the one part of this handler driven by the LENGTH
        // of the caller's query, so it runs OUTSIDE the catalog lock: the page's
        // records (at most `MAX_RESULTS_CEILING` of them), and the names the
        // catalog answers for their address components, are copied out and the
        // guard released, so no caller's query can hold the catalog against the
        // others while its own response is assembled.
        ...
        drop(state);
```

The handler that skips it — `src/ops/suggest.rs:226`:
```
        let state = state.lock();
```
and the query-length-driven work that then runs with that guard still held:
`src/ops/suggest.rs:396`
```
                    highlights: highlights(&title, &label, &query_tokens),
```
`src/ops/suggest.rs:403`
```
        for term in state.query_terms(query_text, &candidates) {
```
`src/ops/suggest.rs:428-432`
```
        let refinements = state.query_refinements(
            query_text,
            &candidates,
            crate::state::SUGGEST_MAX_QUERY_REFINEMENTS.page_size(input.max_query_refinements),
        );
```
There is no `drop(state)` in `src/ops/suggest.rs`; a grep for `drop\(state\)` across `src/ops` matches only `autocomplete.rs:327` and `geocode.rs:379`.

That the cost is query-driven is stated by Suggest itself — `src/ops/suggest.rs:312-318`: "The query is tokenized ONCE for the whole response, not once per item ... The sections a suggestion marks are the sections of ITS OWN text that these same tokens accounted for."

Test coverage that must stay unchanged by the fix: `tests/all/suggest_suggestions.rs`, `tests/all/suggest_query_id_retained_context.rs`, `tests/all/shared_search_area.rs` (its `SUGGEST` rows, shared_search_area.rs:74-80), `tests/all/catalog_coverage_and_position_resolution.rs` (the Suggest rows of the area table at lines 1636-1649).

## Steps to Reproduce

1. Open `services/service-com-amazonaws-geoplaces-placesservice/src/ops/autocomplete.rs` and read lines 318-327: the page's records are cloned out of the catalog and `drop(state)` releases the guard before any item is composed, with the comment stating the rule ("so no caller's query can hold the catalog against the others while its own response is assembled").
2. Open `src/ops/geocode.rs` lines 356-379 and see the same rule implemented a second time, ending in `drop(state)`.
3. Open `src/ops/suggest.rs`: line 226 takes `state.lock()`; grep the file for `drop(state)` — there is none, so the guard is held to the end of `handle` (line 449).
4. Observe that lines 360-401 (per-item `highlights(&title, &label, &query_tokens)` at line 396), line 403 (`state.query_terms(query_text, &candidates)`) and lines 428-432 (`state.query_refinements(...)`) all run with that guard held, i.e. the query-length-driven composition the two sibling handlers deliberately moved outside the lock.
5. Confirm the fix is response-neutral: the composition reads only `state.places[...]` records and the request's own `query_tokens`/`retained` context, so cloning the page out before composing leaves every emitted field — and every assertion in `tests/all/suggest_suggestions.rs` and `tests/all/suggest_query_id_retained_context.rs` — unchanged.
