Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 444a9ca9d3b0e5b02739704e25ab5b6715a17c47

# Suggest assembles its query-length-driven response while still holding the catalog lock

_Filed: 2026-12-13T16:52:24Z_
_Operation: Suggest | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `444a9ca9d3b0e5b02739704e25ab5b6715a17c47`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Autocomplete and Geocode state — and implement — a rule for this crate: the part of a handler whose work is driven by the LENGTH of the caller's query is composed OUTSIDE the catalog lock, by copying the page's records out of the guard and dropping it, so that no caller's query can hold the catalog against other callers while its own response is assembled.

Suggest does exactly the same kind of query-length-driven composition — it calls `highlights(&title, &label, &query_tokens)` once per result item, which runs `modeled_highlights`/`highlight_matches` over each item's text against every query token, the same per-item work Autocomplete does — but it does it with the guard still held: `suggest.rs` takes `state.lock()` at line 226 and never drops it; the guard lives to the end of `handle` (line 454). `drop(state)` appears nowhere in `suggest.rs` (grep for `drop(state)` in `src/ops` matches only `geocode.rs:384` and `autocomplete.rs:327`).

Suggest is the only handler in the crate that composes query-length-driven output under the lock: the other handlers that hold the guard through composition (GetPlace, ReverseGeocode, SearchNearby, SearchText) compose nothing from the query — none of them reports `Highlights` — so the rule has nothing to apply to there. Suggest is the one handler the stated rule applies to and the one that skips it.

## Evidence

The rule, stated and applied by a sibling — services/service-com-amazonaws-geoplaces-placesservice/src/ops/autocomplete.rs:318-327:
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
The same rule in Geocode — src/ops/geocode.rs:361-366, 384:
```
// Composing the items is the one part of this handler driven by the LENGTH
// of the caller's query, so it runs OUTSIDE the catalog lock: the page's
// records (at most `MAX_RESULTS_CEILING` of them) ... are copied out and the
// guard released, so no caller's query can hold the catalog against the
// others while its own response is assembled.
...
drop(state);
```
Suggest skips it — src/ops/suggest.rs:226 `let state = state.lock();` and then, still under that guard, src/ops/suggest.rs:365-406:
```
let mut result_items: Vec<SuggestResultItem> = candidates
    .iter()
    .take(limit)
    .map(|candidate| {
        let place = &state.places[candidate.index];
        ...
        highlights: highlights(&title, &label, &query_tokens),
```
where `highlights` (src/ops/suggest.rs:462-469) calls `crate::state::modeled_highlights(title, query_tokens)` — the same per-item, per-query-token scan Autocomplete deliberately moved out of the lock (src/ops/autocomplete.rs:397-399). `grep -n 'drop(state)' src/ops` returns only geocode.rs:384 and autocomplete.rs:327, so suggest.rs holds the guard to the end of `handle` (line 454).

Test coverage: tests/all/suggest_suggestions.rs and tests/all/completion_display_line.rs exercise Suggest's highlights; no test pins that the guard is held across composition.

## Steps to Reproduce

1. Open services/service-com-amazonaws-geoplaces-placesservice/src/ops/autocomplete.rs and read lines 318-327: the comment states the rule (query-length-driven composition runs outside the catalog lock) and `drop(state)` applies it.
2. Open src/ops/geocode.rs lines 361-366 and 384: the same rule, restated and applied.
3. Open src/ops/suggest.rs line 226 (`let state = state.lock();`) and lines 365-406: per-item `highlights(&title, &label, &query_tokens)` is computed with `&state.places[candidate.index]` still borrowed from the live guard.
4. grep -n 'drop(state)' services/service-com-amazonaws-geoplaces-placesservice/src/ops — only geocode.rs:384 and autocomplete.rs:327 match, confirming suggest.rs never releases the guard before composing.
