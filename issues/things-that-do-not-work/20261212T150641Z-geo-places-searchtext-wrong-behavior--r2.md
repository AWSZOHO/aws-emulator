Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: e5e9447f28e9fd89d7f9b20d1e3826d2cb3a37f3

# SearchText discards the QueryType a QueryId carries and runs the term as a free-text search

_Filed: 2026-12-12T15:06:41Z_
_Operation: SearchText | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e5e9447f28e9fd89d7f9b20d1e3826d2cb3a37f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

A `QueryId` minted by Suggest stands for a follow-on query of a declared KIND — `Category` or `BusinessChain` — and the model states what each kind searches. `crate::state::decode_query_id` faithfully decodes that kind into `SuggestedQuery::query_type`, but `SearchText`'s handler reads only `resumed.term` and then runs it through `state.text_candidates(..)`, the same free-form text index a plain `QueryText` goes through. `query_type` is never read anywhere in `src/ops/search_text.rs` (nor anywhere else outside the mint side in `suggest.rs`), so a `Category` id does not search "places which have an entry matching the given category": it answers with every record whose indexed text contains the term's words — a title, an alternate name, an address component, a food type or a business chain (see `index_terms`/`text_terms`, state.rs:2656-2708) — and a `BusinessChain` id likewise answers by text rather than by chain membership.

This is not a feature the crate never attempts: the crate already owns the two predicates this path needs, `PlaceRecord::has_category` and `PlaceRecord::has_business_chain`, and `SearchNearby`'s handler already calls both for its `IncludeCategories` / `IncludeBusinessChains` filters. The resumed-query path simply skips the helpers the crate has.

Secondly, `decode_query_id` holds every OTHER decoded field to its modeled constraint — the term to `QUERY_TEXT_MAX`, a retained country list to `CountryCodeList`'s length/pattern/uniqueness, a retained coordinate to the coordinate contract, a retained language to `LanguageTag`'s length, a retained view to ISO 3166-1 — but accepts any string at all as `query_type`, including one the modeled `QueryType` enum does not declare. So a well-formed id carrying `query_type="banana"` is resolved and answered instead of being refused as an id this service never minted.

## Evidence

Smithy, `SuggestQueryResult$QueryType` (smithy_query query="shape" shape="SuggestQueryResult"):
  "The query type. Category queries will search for places which have an entry matching the given category, for example \"doctor office\". BusinessChain queries will search for instances of a given business."
Smithy, `SearchTextRequest$QueryId`:
  "The query Id returned by the suggest API. If passed in the request, the SearchText API will preform a SearchText query with the improved query terms for the original query made to the suggest API"

The kind IS decoded and then dropped —
`services/service-com-amazonaws-geoplaces-placesservice/src/state/query_id.rs:245-247`:
    /// The kind of term the id was minted for
    /// (`SuggestQueryResult$QueryType`).
    pub query_type: String,
`.../src/state/query_id.rs:290-294`:
    Some(SuggestedQuery {
        query_type: query_type.to_string(),
        term: term.to_string(),
        context: decode_context(context)?,
    })

— but `SearchText` reads only the term and searches text:
`.../src/ops/search_text.rs:355-357`:
        let query_text = match (&resumed, request_text) {
            (Some(resumed), _) => resumed.term.as_str(),
`.../src/ops/search_text.rs:426`:
        let mut candidates = state.text_candidates(query_text);
(`grep -n query_type src/ops/search_text.rs` → no matches: the decoded kind is never consulted.)

The helpers the path skips already exist in this crate and a sibling handler calls them —
`.../src/state.rs:2464`: `pub fn has_category(&self, categories: &[String]) -> bool {`
`.../src/state.rs:2490`: `pub fn has_business_chain(&self, chains: &[String]) -> bool {`
`.../src/ops/search_nearby.rs:245-246`:
                candidates
                    .retain(|candidate| state.places[candidate.index].has_category(categories));
`.../src/ops/search_nearby.rs:257-258`:
                candidates
                    .retain(|candidate| state.places[candidate.index].has_business_chain(chains));

Unvalidated `query_type`, beside the fields the same function DOES validate —
`.../src/state/query_id.rs:188-197` (country list): "A retained list is the list a request could have sent: no longer than `CountryCodeList` allows, with no repeated code ... and every code satisfying the modeled `CountryCode` pattern." → `return None;`
`.../src/state/query_id.rs:229-233` (language): "A tag outside the modeled `LanguageTag` length is one no request could have asked for." → `check_language(Some(value)).ok()?;`
`.../src/state/query_id.rs:287`:
    if kind != QUERY_ID_KIND || term.is_empty() || term.chars().count() > QUERY_TEXT_MAX {
— no comparison against the modeled enum, whose values the crate already lists:
`.../src/ops/types/shared_types.rs:363`: `pub const QUERY_TYPE_VALUES: &[&str] = &["BusinessChain", "Category"];`

Test coverage: `tests/all/suggest_suggestions.rs:911-955` (`suggest_query_suggestions_resolve_through_search_text`) asserts the documented property — "expected every result of the suggested query to carry {expected_mark:?}" — but only for two seeded terms ("coffee shop", "Starb") where the free-text index happens to coincide with the category/chain membership; nothing exercises a term whose words also occur in an unrelated record's name or address, and nothing rejects an id carrying a `QueryType` the enum does not declare.

## Steps to Reproduce

1. POST /v2/suggest with {"QueryText": "coffee shop"} and take the `QueryId` of the result item whose `Query.QueryType` is `Category`.
2. POST /v2/search-text with {"QueryId": <that id>}: the handler takes `resumed.term` ("Coffee Shop") and calls `state.text_candidates(..)` (search_text.rs:355-357, 426), so the answer is every record whose indexed text contains both "coffee" and "shop" — names, alternate names, address components, food types and chains included — not only records that carry the `coffee_shop` category, which is what `SuggestQueryResult$QueryType` documents a Category query to search for. `PlaceRecord::has_category` (state.rs:2464), which SearchNearby already uses for exactly this predicate (search_nearby.rs:246), is never called on this path.
3. Mint an id in-process with `crate::state::encode_query_id("banana", "Coffee Shop", &QueryContext::default())` and POST it as `QueryId`: `decode_query_id` (query_id.rs:272-295) accepts it — it checks `kind`, the term length and every retained context entry, but never the `query_type` against `QUERY_TYPE_VALUES` (shared_types.rs:363) — so the request is answered 200 instead of being refused as an id this service never minted.
