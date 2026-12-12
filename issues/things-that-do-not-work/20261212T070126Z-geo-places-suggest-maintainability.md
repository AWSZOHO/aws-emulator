Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 525c8a17b5a659a7b21320096c894bc1b36dde2e

# MaxQueryRefinements re-implements the bound-check and default-then-clamp rule MaxResultsRule already states once

_Filed: 2026-12-12T07:01:26Z_
_Operation: Suggest | Class: maintainability_

> _Note: this issue was identified against the code base at commit `525c8a17b5a659a7b21320096c894bc1b36dde2e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states the "limit member" contract once, in `crate::state::MaxResultsRule`: one struct carrying a documented default and a modeled ceiling, with `check` refusing a value outside `1..=ceiling` and `page_size` sizing the answer as `unwrap_or(default).clamp(1, ceiling)`. Every operation that declares `MaxResults` is served through it, and an earlier fix (issue 20261209T070633Z-geo-places-autocomplete-maintainability--r2, "The 'default then clamp to this operation's MaxResults ceiling' page-size rule is written out in all six handlers") exists precisely to keep that rule in one place.

Suggest's second limit member, `MaxQueryRefinements`, is the one copy that fix left behind. Its two halves are written out again: `crate::state::check_max_query_refinements` re-implements `MaxResultsRule::check` line for line (same `< 1` / `> ceiling` branches, same message builders, same reason, same exception builder) with only the member name and the ceiling constant changed, and `ops/suggest.rs` re-implements `MaxResultsRule::page_size` inline as `unwrap_or(CEILING).clamp(1, CEILING) as usize`.

So the same rule now lives in two independent places and the copies can drift: a change to how this service refuses an out-of-range limit, or to how it sizes an answer when the caller named none, has to be made twice, and nothing makes the second copy follow the first. A `MaxResultsRule`-shaped rule that also carries the member name its refusal names (`MaxResultsRule::new(QUERY_REFINEMENTS_CEILING, QUERY_REFINEMENTS_CEILING)` for `MaxQueryRefinements`) reproduces both halves exactly — default 10, ceiling 10, same two messages — so every response and every existing test stays unchanged.

## Evidence

The single statement of the rule, state.rs:344-350 and :374-405:

  "/// One operation's `MaxResults` contract: the default its request shape documents\n/// and the inclusive maximum its modeled `range` declares.\n///\n/// Both halves of that contract are served from the same pair — [`check`] refuses\n/// a value outside `1..=ceiling`, and [`page_size`] sizes the page a request is\n/// answered at — so an operation states its default and its ceiling once and\n/// cannot validate against one bound while sizing a page by another."

    pub fn check(self, max_results: Option<i32>) -> Result<(), ValidationException> {
        let Some(requested) = max_results else { return Ok(()); };
        let broken = if requested < 1 {
            Some(must_not_be_less_than("MaxResults", "1"))
        } else if requested > self.ceiling {
            Some(must_not_be_greater_than("MaxResults", &self.ceiling.to_string()))
        } else { None };
        match broken {
            Some(message) => Err(validation_exception(REASON_FIELD_VALIDATION_FAILED, "MaxResults", message)),
            None => Ok(()),
        }
    }
    ...
    pub fn page_size(self, max_results: Option<i32>) -> usize {
        max_results.unwrap_or(self.default).clamp(1, self.ceiling) as usize
    }

Copy #1 of the check half, state.rs:3094-3118:

    pub fn check_max_query_refinements(
        max_query_refinements: Option<i32>,
    ) -> Result<(), ValidationException> {
        let Some(requested) = max_query_refinements else { return Ok(()); };
        let broken = if requested < 1 {
            Some(must_not_be_less_than("MaxQueryRefinements", "1"))
        } else if requested > QUERY_REFINEMENTS_CEILING {
            Some(must_not_be_greater_than("MaxQueryRefinements", &QUERY_REFINEMENTS_CEILING.to_string()))
        } else { None };
        match broken {
            Some(message) => Err(validation_exception(REASON_FIELD_VALIDATION_FAILED, "MaxQueryRefinements", message)),
            None => Ok(()),
        }
    }

Copy #2 of the page-size half, ops/suggest.rs:428-435:

        let refinements = state.query_refinements(
            query_text,
            &candidates,
            input
                .max_query_refinements
                .unwrap_or(crate::state::QUERY_REFINEMENTS_CEILING)
                .clamp(1, crate::state::QUERY_REFINEMENTS_CEILING) as usize,
        );

That the crate means this to be ONE rule, tests/all/max_results_page_size_rule.rs:3-10:

  "//! The ONE page-size rule every operation that takes `MaxResults` serves.\n//!\n//! Autocomplete, Geocode, ReverseGeocode, SearchNearby, SearchText and Suggest all\n//! size a page the same way: the `MaxResults` the caller named, that operation's\n//! documented \"Default value\" where the caller named none, held inside the modelled\n//! `range` of its own `MaxResults` member — which is also the bound a value outside\n//! it is REFUSED against"

Test coverage that pins both halves of the MaxQueryRefinements copy, so a consolidation is verifiable without changing any response:
- tests/all/suggest_suggestions.rs:479-486 — "`MaxResults` bounds the whole suggestion list, and a value outside the modeled range — as does a `MaxQueryRefinements` outside its own — is refused with the modeled `ValidationException` rather than silently clamped" (`suggest_bounds_the_number_of_suggestions_it_reports`), with rows `json!({"MaxQueryRefinements": MAX_REFINEMENTS_MIN - 1})` and `MAX_REFINEMENTS_MAX + 1` at :528-532.
- tests/all/suggest_suggestions.rs:420-447 — refinement rows driving `MaxQueryRefinements` set (`Some(MAX_REFINEMENTS_MAX)`) and absent (`None`), which pins the default-then-clamp half.
- tests/all/catalog_coverage_and_position_resolution.rs:1405-1412 — "`SuggestRequest$MaxQueryRefinements` is `@range 1..10`", expecting "'MaxQueryRefinements' must not be greater than 10" with `fields: &["MaxQueryRefinements"]`.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-geoplaces-placesservice/src/state.rs:344-405`: `MaxResultsRule` states the limit contract once — `check` refuses outside `1..=ceiling`, `page_size` is `unwrap_or(default).clamp(1, ceiling) as usize`.
2. Read `src/state.rs:3094-3118`: `check_max_query_refinements` repeats the `check` branches, messages, reason and exception builder for a second limit member.
3. Read `src/ops/suggest.rs:428-435`: the handler repeats `page_size`'s `unwrap_or(...).clamp(1, ...) as usize` inline for `MaxQueryRefinements`.
4. Observe that a change to either half (refusal wording, how an absent limit is defaulted, how an out-of-range value is handled) must now be made in two unrelated places, with nothing tying the second to the first.
5. Confirm the behaviour is pinned by `tests/all/suggest_suggestions.rs:486` and `tests/all/catalog_coverage_and_position_resolution.rs:1405-1412`, so folding `MaxQueryRefinements` into a member-named `MaxResultsRule` (default 10, ceiling 10) can be verified to change no response.
