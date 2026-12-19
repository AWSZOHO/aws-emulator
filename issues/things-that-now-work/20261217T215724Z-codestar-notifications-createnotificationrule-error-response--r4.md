Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.codestarnotifications#CodeStarNotifications_20191015
Issue-Commit: 91e7a3052e12c0d14e3a6918bc531596cfd3042b

# state::enum_violation states an enum-value refusal in a second dialect, though the crate declares ONE formatter for every constrained member and pins the enum clause itself

_Filed: 2026-12-17T21:57:24Z_
_Operation: CreateNotificationRule | Class: error-response_

> _Note: this issue was identified against the code base at commit `91e7a3052e12c0d14e3a6918bc531596cfd3042b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate declares exactly one wording for a request that violates a modelled input constraint — `src/service/validation.rs`, documented as "ONE formatter, so no operation can state a refusal its own way" — and that module's own unit test pins the clause an ENUM-VALUE violation earns: `Value '<value>' at '<member path>' failed to satisfy constraint: Member must satisfy enum value set: [A, B]`, naming the member by its WIRE path (`filters.1.member.name`) and quoting the submitted value in the AWS envelope.

`crate::state::enum_violation` is a second, independent statement of that same condition. It renders `format!("{member} must be one of {allowed:?}, got {value:?}")` — Rust `{:?}` debug formatting, no envelope, no wire member path — and three handlers answer a `ValidationException` with it:

* `CreateNotificationRule` for `DetailType` and `Status` (`src/ops/create_notification_rule.rs:221-234`), producing e.g. `DetailType must be one of ["BASIC", "FULL"], got "LOW"` where the declared dialect would produce `Value 'LOW' at 'detailType' failed to satisfy constraint: Member must satisfy enum value set: [BASIC, FULL]`;
* `UpdateNotificationRule` for the same two members (`src/ops/update_notification_rule.rs:183-195`);
* every paginated listing, through `grouped_filters`, for `Filters[].Name` (`src/state.rs:1145`) — the very member path whose clause `validation.rs` pins, so one and the same violation has two different texts in this crate depending on which layer sees it first.

The member slot is not even a member name of the wire: `"DetailType"`/`"Status"` are the Smithy member names (the dialect uses the lowerCamel JSON path, as its own test rows `name`, `targetAddress`, `target.targetAddress`, `filters.1.member.name` show), and `"Filters name"` is not an identifier of any kind. So if one of these checks ever fires, the caller gets a sentence this crate's declared formatter forbids; if the framework walk always refuses these members first (which `validation.rs`'s `ViolationKind::EnumValue` rows imply it does), the checks are dead code carrying a forbidden wording. Either way the crate holds two statements of one refusal, which is exactly what `validation.rs` says it must not.

## Evidence

The crate's declaration of ONE formatter — `src/service/validation.rs:5-10`:
```
//! The framework walks the modelled input constraints and hands [`Refusal`] to
//! `service.rs` STRUCTURALLY — one [`Violation`] per offending value, carrying the path
//! it sits at, what it failed and what it held — and leaves the words to the service,
//! because no model records them. This module is that wording for every constrained
//! member of every operation of this service: ONE formatter, so no operation can state a
//! refusal its own way.
```
and `src/service/validation.rs:36-39`:
```
//! Nothing here is keyed to an operation or to a submitted value: the rule is applied to
//! whatever [`Violation`] the walk produces, so it holds for every constrained member of
//! every operation — a `Name`'s `@pattern` and `@length`, a `TargetAddress`'s `@length`
//! wherever it is nested, a `Resource`'s or a `ClientRequestToken`'s `@pattern` alike.
```

The enum clause this crate PINS for that condition — `src/service/validation.rs:306-318`:
```
            (
                "a plain filter-name enum, which this model also calls Name",
                violation(
                    "filters.1.member.name",
                    ViolationKind::EnumValue(vec![
                        "RESOURCE_TYPE".to_string(),
                        "SERVICE_NAME".to_string(),
                    ]),
                    Some("SERVICE"),
                ),
                "Value 'SERVICE' at 'filters.1.member.name' failed to satisfy constraint: Member \
                 must satisfy enum value set: [RESOURCE_TYPE, SERVICE_NAME]",
            ),
```

The second dialect — `src/state.rs:1201-1207`:
```
/// Refuse a value a modelled enum does not list, returning the reason each handler then
/// words in its own modelled error. `allowed` is the generated `*_VALUES` slice, which
/// is the enum's own member list.
pub fn enum_violation(member: &str, value: &str, allowed: &[&str]) -> Option<String> {
    (!allowed.contains(&value))
        .then(|| format!("{member} must be one of {allowed:?}, got {value:?}"))
}
```

The three call sites that answer a modelled `ValidationException` with it —
`src/ops/create_notification_rule.rs:221-234`:
```
        if let Some(reason) =
            st::enum_violation("DetailType", &input.detail_type, DETAIL_TYPE_VALUES)
        {
            return Err(invalid(reason));
        }
        let status = input
            .status
            .clone()
            .unwrap_or_else(|| st::DEFAULT_RULE_STATUS.to_string());
        if let Some(reason) =
            st::enum_violation("Status", &status, NOTIFICATION_RULE_STATUS_VALUES)
        {
            return Err(invalid(reason));
        }
```
`src/ops/update_notification_rule.rs:183-195`:
```
        if let Some(detail_type) = input.detail_type.as_deref() {
            if let Some(reason) = st::enum_violation("DetailType", detail_type, DETAIL_TYPE_VALUES)
            {
                return Err(invalid(reason));
            }
        }
        if let Some(status) = input.status.as_deref() {
            if let Some(reason) =
                st::enum_violation("Status", status, NOTIFICATION_RULE_STATUS_VALUES)
            {
                return Err(invalid(reason));
            }
        }
```
`src/state.rs:1144-1147` (reached by `ListEventTypes`, `ListNotificationRules` and `ListTargets` through `grouped_filters`):
```
    for (name, value) in filters {
        if let Some(reason) = enum_violation("Filters name", name, allowed_names) {
            return Err(reason);
        }
```
with the handlers wrapping that reason in their own `ValidationException` (`src/ops/list_targets.rs:156-161`, `src/ops/list_notification_rules.rs:150-155`, `src/ops/list_event_types.rs:172-173`).

The generated value slices the second dialect debug-prints — `src/ops/types/shared_types.rs:84,96,100`:
```
pub const DETAIL_TYPE_VALUES: &[&str] = &["BASIC", "FULL"];
pub const LIST_TARGETS_FILTER_NAME_VALUES: &[&str] = &["TARGET_ADDRESS", "TARGET_STATUS", "TARGET_TYPE"];
pub const NOTIFICATION_RULE_STATUS_VALUES: &[&str] = &["DISABLED", "ENABLED"];
```

Test coverage: the declared dialect's enum clause is pinned by `src/service/validation.rs:263-353` (`a_sensitive_members_value_is_withheld_and_nothing_else_is`, rows "a plain filter-name enum, which this model also calls Name" and "a plain filter-name enum of another listing") and by the envelope test at `src/service/validation.rs:357-393`. No test anywhere in `tests/all/` or in `src/` asserts the text `enum_violation` produces — grepping the crate for `must be one of` finds only `src/state.rs:1206` — so the second dialect is entirely unpinned.

## Steps to Reproduce

1. Read `src/service/validation.rs:5-10` and `:36-39`: the crate states that this module is the wording for "every constrained member of every operation of this service: ONE formatter, so no operation can state a refusal its own way".
2. Read `src/service/validation.rs:306-318`: the clause this crate pins for an enum-value violation is `Value '<value>' at '<wire member path>' failed to satisfy constraint: Member must satisfy enum value set: [A, B]`.
3. Read `src/state.rs:1204-1207`: `enum_violation` renders `format!("{member} must be one of {allowed:?}, got {value:?}")` for the same condition — Rust debug formatting, no `N validation error(s) detected:` envelope, and no wire member path.
4. Read the three call sites that return that string inside a modelled `ValidationException`: `src/ops/create_notification_rule.rs:221-234`, `src/ops/update_notification_rule.rs:183-195`, and `src/state.rs:1145` (reached from all three listing handlers).
5. Grep the crate for the sentence `enum_violation` emits: `rg 'must be one of' services/service-com-amazonaws-codestarnotifications-codestarnotifications-20191015` matches only `src/state.rs:1206` — no test pins it, while the declared dialect's enum clause is pinned twice in `src/service/validation.rs`.
6. Compare the two renderings for one and the same member path the crate names in both places, `filters.1.member.name`: the declared formatter answers `Value 'SERVICE' at 'filters.1.member.name' failed to satisfy constraint: Member must satisfy enum value set: [RESOURCE_TYPE, SERVICE_NAME]`, while `grouped_filters` answers `Filters name must be one of ["RESOURCE_TYPE", "SERVICE_NAME"], got "SERVICE"`.
