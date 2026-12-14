Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 930df5165e72f78ffb242a658aab8c41fcd638eb

# QueryRadius re-implements the bound-check rule LimitMemberRule already states once for every other bounded numeric member

_Filed: 2026-12-14T15:46:27Z_
_Operation: ReverseGeocode | Class: maintainability_

> _Note: this issue was identified against the code base at commit `930df5165e72f78ffb242a658aab8c41fcd638eb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states the "a bounded numeric request member is refused outside its own modeled range, naming the member and the bound it broke" rule once, in `crate::state::LimitMemberRule`: a triple of (member name, documented default, modeled ceiling) whose `check` refuses a value outside `1..=ceiling` with `must_not_be_less_than` / `must_not_be_greater_than` under `REASON_FIELD_VALIDATION_FAILED`. An earlier fix (issue 20261212T070126Z-geo-places-suggest-maintainability, "MaxQueryRefinements re-implements the bound-check and default-then-clamp rule MaxResultsRule already states once") exists precisely to pull a second limit member into that one statement, which is why the struct is now member-named rather than `MaxResults`-named.

`QueryRadius` — the third bounded numeric member this service declares (`ReverseGeocodeRequest$QueryRadius` and `SearchNearbyRequest$QueryRadius`, both `@range 1..21000000`) — is the copy that fix left behind. `crate::state::check_query_radius` re-implements `LimitMemberRule::check` branch for branch: the same `None => Ok(())` guard, the same `< min` / `> max` branches, the same two message builders, the same reason and the same `validation_exception` call, with only the member name and the two bound constants changed. So the same rule now lives in two independent places and the copies can drift: a change to how this service refuses an out-of-range numeric member (the wording, the reason, which bound is reported first) has to be made twice, and nothing ties the second copy to the first.

The only real difference between the two is the integer width — `QueryRadius` targets `DistanceMeters` (a `long`, read as `Option<i64>`) while `LimitMemberRule` holds `i32` — so the consolidation is either a rule generic over the member's integer type or a shared `check_range(member, value, min, max)` body both call. Both produce the identical message for identical input, so every response and every existing test stays unchanged. Note the floor is also duplicated: `LimitMemberRule::check` hardcodes `requested < 1` and reports the literal `"1"`, while `check_query_radius` reads it from the named `QUERY_RADIUS_MIN`; an extracted rule should carry the floor rather than assume it.

## Evidence

The single statement of the rule — `services/service-com-amazonaws-geoplaces-placesservice/src/state.rs:346-356`:

  "/// One limit member's contract: the member a refusal names, the default its\n/// request shape documents and the inclusive maximum its modeled `range`\n/// declares.\n///\n/// Both halves of that contract are served from the same triple — [`check`]\n/// refuses a value outside `1..=ceiling`, and [`page_size`] sizes the answer a\n/// request is served — so a limit member states its name, its default and its\n/// ceiling once and cannot validate against one bound while sizing by another."

and its body, `src/state.rs:390-412`:

    pub fn check(self, requested: Option<i32>) -> Result<(), ValidationException> {
        let Some(requested) = requested else { return Ok(()); };
        let broken = if requested < 1 {
            Some(must_not_be_less_than(self.member, "1"))
        } else if requested > self.ceiling {
            Some(must_not_be_greater_than(self.member, &self.ceiling.to_string()))
        } else { None };
        match broken {
            Some(message) => Err(validation_exception(REASON_FIELD_VALIDATION_FAILED, self.member, message)),
            None => Ok(()),
        }
    }

The copy, `src/state.rs:3134-3161`:

    /// Refuse a `QueryRadius` outside the modeled `DistanceMeters` range
    /// (`range 1..21000000`).
    pub fn check_query_radius(radius: Option<i64>) -> Result<(), ValidationException> {
        let Some(requested) = radius else { return Ok(()); };
        let broken = if requested < QUERY_RADIUS_MIN {
            Some(must_not_be_less_than("QueryRadius", &QUERY_RADIUS_MIN.to_string()))
        } else if requested > QUERY_RADIUS_MAX {
            Some(must_not_be_greater_than("QueryRadius", &QUERY_RADIUS_MAX.to_string()))
        } else { None };
        match broken {
            Some(message) => Err(validation_exception(REASON_FIELD_VALIDATION_FAILED, "QueryRadius", message)),
            None => Ok(()),
        }
    }

The two sides are called side by side in the same validation loop, `src/ops/reverse_geocode.rs:212-217`:

        for invalid in [
            crate::state::REVERSE_GEOCODE_MAX_RESULTS.check(input.max_results),
            crate::state::check_query_radius(input.query_radius),
            crate::state::check_language(input.language.as_deref()),

(the same pair at `src/ops/search_nearby.rs:197-198`), so one member of the pair reads the shared rule and the other its own copy.

That the crate means this to be ONE rule, `tests/all/limit_member_rule.rs:3-13`:

  "//! The ONE limit-member rule, driven through both kinds of limit member this\n//! service declares.\n//!\n//! A limit member is answered the same way whichever member it is: the value the\n//! caller named, that member's documented default where the caller named none,\n//! held inside the modelled `range` of the member itself — and a value outside\n//! that range is refused with a `ValidationException` NAMING that member and the\n//! bound it broke."

Test coverage that pins the QueryRadius copy's exact responses, so a consolidation is verifiable without changing any of them:
- `tests/all/limit_member_rule.rs:186-209` — `every_limit_member_is_refused_outside_its_own_modelled_range`, asserting `"'{member}' must not be greater than {ceiling}"` and `"'{member}' must not be less than 1"` over the members that DO go through the rule.
- `tests/all/catalog_coverage_and_position_resolution.rs:1124-1144` — rows `reverse-geocode-radius-below-range` (`"QueryRadius": 0`) expecting `"'QueryRadius' must not be less than 1"` and `reverse-geocode-radius-above-range` (`21_000_001_i64`) expecting `"'QueryRadius' must not be greater than 21000000"`, with the comment "`QueryRadius` is `DistanceMeters`, `@range 1..21000000`".
- `tests/all/catalog_coverage_and_position_resolution.rs:1488-1498` and `tests/all/places_catalog.rs:1531-1546` — the same two bounds on the SearchNearby/ReverseGeocode pair, with `fields: &["QueryRadius"]`.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-geoplaces-placesservice/src/state.rs:346-422`: `LimitMemberRule` states the bounded-member contract once — `check` refuses outside `1..=ceiling` with `must_not_be_less_than`/`must_not_be_greater_than` under `REASON_FIELD_VALIDATION_FAILED`, naming `self.member`.
2. Read `src/state.rs:3134-3161`: `check_query_radius` repeats that guard, those two branches, those two message builders, the same reason and the same `validation_exception` call for a third bounded numeric member, changing only the member name and the bound constants.
3. Read `src/ops/reverse_geocode.rs:212-217` and `src/ops/search_nearby.rs:196-201`: the two checks sit in the same loop, one reading the shared rule and the other its own copy.
4. Observe that a change to how this service refuses an out-of-range numeric member must now be made in two unrelated places, with nothing tying the second to the first — the same drift the already-fixed MaxQueryRefinements consolidation (20261212T070126Z-geo-places-suggest-maintainability) was filed to remove.
5. Confirm the responses are pinned by `tests/all/catalog_coverage_and_position_resolution.rs:1124-1144` (`"'QueryRadius' must not be less than 1"` / `"'QueryRadius' must not be greater than 21000000"`) and `tests/all/limit_member_rule.rs:186-209`, so folding `QueryRadius` into the one rule (carrying its own floor, ceiling and integer width) can be verified to change no response.
