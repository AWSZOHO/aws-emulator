Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.codestarnotifications#CodeStarNotifications_20191015
Issue-Commit: 94bdcd078805ad4f5b26fd070f85363fde16c49b

# The Filters-count bound is the one bound in this crate whose refusal is rendered inline and interpolates the request, breaking the rule the crate states for every bound refusal

_Filed: 2026-12-18T14:51:24Z_
_Operation: ListNotificationRules | Class: error-response_

> _Note: this issue was identified against the code base at commit `94bdcd078805ad4f5b26fd070f85363fde16c49b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states ONE rule for how a bound-limit refusal is worded: the sentence is declared beside the bound itself, it interpolates the bound and NOTHING of the request, and no handler (or helper) words a bound refusal of its own. Four of the five bounds this crate keeps follow that rule — `MAX_RULES_PER_REGION` has `over_region_rule_limit`, `MAX_RULES_TOTAL` has `over_total_rule_limit`, `MAX_TARGETS_PER_RULE` has `over_target_limit`, `MAX_TAGS_PER_RULE` has `over_tag_limit`, each a named function declared immediately beside its constant and each interpolating only the bound (`over_region_rule_limit` additionally names the region, which is the key the bound is counted per).

`MAX_FILTERS` is the exception. Its refusal is not declared beside the constant at all: it is `format!`-ed inline inside `grouped_filters` (`src/state.rs:1138-1141`), and it interpolates `filters.len()` — a property of the SUBMITTED request — which is exactly what the stated rule forbids. The result is that the one bound refusal all three paginated listings of this service can emit (`ListNotificationRules`, `ListTargets`, `ListEventTypes` all reach it through `grouped_filters`) is the only one whose text varies with the request, and the only one with no single declared text a second path could be held to.

This is the same defect that was already corrected for `MAX_TARGETS_PER_RULE` (which now has `state::over_target_limit()` declared beside the bound, pinned by `tests/all/error_message_rules.rs`); `MAX_FILTERS` was left behind, and it is the only bound in the crate with neither a declared text nor any test pinning the text it emits.

## Evidence

The rule the crate states, `tests/all/error_message_rules.rs:19-21`:
```
//! * a refusal that states a bound this service keeps carries the ONE sentence declared
//!   beside that bound, which interpolates the bound and nothing of the request, so every
//!   path refusing a given bound states it identically;
```
and the suite that asserts it, `tests/all/error_message_rules.rs:777-780`:
```
/// RULE: a refusal that states a bound this service keeps carries the ONE sentence declared
/// beside that bound, which interpolates the bound itself and nothing of the request — so
/// every path refusing a given bound states it identically, and no handler words a bound
/// refusal of its own.
```

The code that breaks it, `src/state.rs:1137-1142`:
```
    if filters.len() > MAX_FILTERS {
        return Err(format!(
            "Filters carries at most {MAX_FILTERS} entries, got {}",
            filters.len()
        ));
    }
```
The bound it refuses carries no declared text beside it, `src/state.rs:1102-1107`:
```
/// The most `Filters` entries one listing request may carry. `Filters` carries no
/// modelled length, and the filter count is the one request-chosen factor the per-item
/// matching work multiplies by, so this service caps it: the cap is CHOSEN, ...
pub const MAX_FILTERS: usize = 32;
```

Every other bound of this crate DOES declare its text beside itself, interpolating nothing of the request —
`src/state.rs:189-198`:
```
/// How this service states that the account already holds as many notification rules as
/// one region keeps ([`MAX_RULES_PER_REGION`]): ONE text for the class, beside the bound
/// it states, so every path refusing that bound words it the same way. It interpolates
/// the bound and the region the request was signed for, and nothing else of the request.
pub fn over_region_rule_limit(region: &str) -> String {
```
`src/state.rs:1213-1219`:
```
/// How this service states that a request would take a notification rule past
/// [`MAX_TARGETS_PER_RULE`]: ONE text for the class, beside the bound it states, so every
/// path refusing that bound words it the same way. It interpolates the bound itself and
/// nothing of the request ...
pub fn over_target_limit() -> String {
    format!("A notification rule carries at most {MAX_TARGETS_PER_RULE} targets")
```
`src/state.rs:1231-1236`:
```
/// How this service states that a request would take a notification rule past
/// [`MAX_TAGS_PER_RULE`] ...: ONE text for the class, so every tagging path states the bound
/// the same way. It interpolates the bound itself and nothing of the request.
pub fn over_tag_limit() -> String {
```

The three handlers that answer this inline text as their modelled `ValidationException`:
`src/ops/list_notification_rules.rs:150-155`:
```
        let grouped = st::grouped_filters(&pairs, LIST_NOTIFICATION_RULES_FILTER_NAME_VALUES)
            .map_err(|reason| {
                ListNotificationRulesErrorModeled::ValidationException(ValidationException {
                    message: Some(reason),
                })
            })?;
```
`src/ops/list_targets.rs:156-161` and `src/ops/list_event_types.rs:172-173` do the same.

Test coverage: `tests/all/error_message_rules.rs:789-799` (`a_bound_refusal_states_the_one_text_declared_beside_the_bound`) builds its expectations from `codestar::state::over_target_limit()` and `over_tag_limit()` — the two bounds that have a declared text — so the rule is pinned for those and unpinned for `MAX_FILTERS`. Grepping the crate for the sentence `grouped_filters` emits finds only the single inline site: `rg 'Filters carries at most' services/service-com-amazonaws-codestarnotifications-codestarnotifications-20191015` matches only `src/state.rs:1139`.

## Steps to Reproduce

1. Read `tests/all/error_message_rules.rs:19-21` and `:777-780`: this crate states that a refusal naming a bound carries the ONE sentence declared beside that bound and interpolates "the bound itself and nothing of the request".
2. Read `src/state.rs:1102-1107`: `MAX_FILTERS` is declared with no refusal text beside it, unlike `MAX_RULES_PER_REGION` (`src/state.rs:193`), `MAX_RULES_TOTAL` (`src/state.rs:203`), `MAX_TARGETS_PER_RULE` (`src/state.rs:1218`) and `MAX_TAGS_PER_RULE` (`src/state.rs:1235`), each of which declares an `over_*` function immediately beside the constant.
3. Read `src/state.rs:1137-1142`: the `MAX_FILTERS` refusal is `format!`-ed inline inside `grouped_filters` and interpolates `filters.len()`, a value taken from the submitted request.
4. POST `/listNotificationRules` (or `/listTargets`, or `/listEventTypes`) with 33 `Filters` entries, then again with 40: both are refused 400 `ValidationException`, but with two DIFFERENT messages (`... got 33` vs `... got 40`), where every other bound of this service answers one fixed sentence however the request reached the bound.
5. Grep the crate for the emitted sentence: `rg 'Filters carries at most' services/service-com-amazonaws-codestarnotifications-codestarnotifications-20191015` — only `src/state.rs:1139` matches, so no test pins it, while `tests/all/error_message_rules.rs:789-799` pins the declared text of the other two bounds through `codestar::state::over_target_limit()` / `over_tag_limit()`.
