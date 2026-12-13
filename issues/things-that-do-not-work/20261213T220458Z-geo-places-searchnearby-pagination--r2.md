Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 51a26568b789c07e28d5b5394cdf61b9ec0e968e

# SearchNearby page-token fingerprint collapses distinct filters, so a NextToken resumes a query that never issued it

_Filed: 2026-12-13T22:04:57Z_
_Operation: SearchNearby | Class: pagination_

> _Note: this issue was identified against the code base at commit `51a26568b789c07e28d5b5394cdf61b9ec0e968e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

SearchNearby canonicalizes the request `Filter` into the page-token fingerprint by joining each list dimension's entries with a comma (`filter_fingerprint`). The model lets a `FilterCategoryList`/`FilterBusinessChainList`/`FilterFoodTypeList` entry be any 1..100-character string, commas included, so two DIFFERENT filters canonicalize to the same dimension text: `IncludeCategories: ["restaurant","hotel"]` and `IncludeCategories: ["restaurant,hotel"]` both render as `restaurant,hotel`. The two requests therefore share one fingerprint, so `decode_page_token` accepts a `NextToken` minted by one when it is replayed against the other and `take_page` serves an offset into a candidate list the token does not belong to — a 200 answered from the wrong sequence instead of the refusal the crate documents and tests for.

## Evidence

The rule the crate states for itself, services/service-com-amazonaws-geoplaces-placesservice/src/state.rs:3367-3370: "A `NextToken` is only meaningful for the query that produced it: replaying it against a different query would resume in a sequence its offset does not belong to. The fingerprint travels inside the token so such a replay is refused instead of being answered from the wrong sequence." The handler restates it, services/service-com-amazonaws-geoplaces-placesservice/src/ops/search_nearby.rs:280-281: "// A `NextToken` belongs to the query that issued it, so the query travels // inside the token as a fingerprint." The encoding that breaks it, services/service-com-amazonaws-geoplaces-placesservice/src/ops/search_nearby.rs:394-396: "fn filter_fingerprint(filter: &SearchNearbyFilter) -> String {\n    let dimension = |values: Option<&Vec<String>>| values.cloned().unwrap_or_default().join(\",\");" — `["restaurant","hotel"].join(",") == "restaurant,hotel"` and `["restaurant,hotel"].join(",") == "restaurant,hotel"`. The model permits the colliding value: smithy_query(shape="FilterCategoryList") -> {"type": "list", "length": {"min": 1, "max": 10}, "member": {"target": "SensitiveString", "length": {"min": 1, "max": 100}}} — no `pattern`, so a comma is legal. Existing coverage asserts the rule but never crosses a separator-carrying filter value: services/service-com-amazonaws-geoplaces-placesservice/tests/all/places_catalog.rs:999-1001 "/// A `NextToken` belongs to the query that issued it: replayed against a different /// query, or against the other operation, it is refused rather than answered from /// the wrong sequence." — its replay rows only vary `QueryText` and the operation (places_catalog.rs:1018-1039).

## Steps to Reproduce

1. POST /v2/search-nearby with {"QueryPosition":[-122.330062,47.603832],"QueryRadius":20000,"MaxResults":1,"Filter":{"IncludeCategories":["restaurant","hotel"]}} and keep the returned NextToken.
2. POST /v2/search-nearby with the same QueryPosition/QueryRadius/MaxResults but {"Filter":{"IncludeCategories":["restaurant,hotel"]}} plus "NextToken": <the token from step 1>.
3. Expected (per state.rs:3367-3370 and search_nearby.rs:280-281): the token belongs to a different query, so it is refused with ValidationException "'NextToken' must be a valid token."
4. Actual: `filter_fingerprint` renders both filters as "restaurant,hotel", the fingerprints match, `decode_page_token` returns the offset and the request is answered 200 from the second query's candidate list.
