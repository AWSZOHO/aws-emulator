Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: 37db05d02cd6155664fa121baea6cf84d66a365b

# The 400-family "this Region holds no application of that id" refusal is open-coded in three handlers, although the crate states that rule is decided in one place

_Filed: 2026-12-16T08:00:50Z_
_Operation: GetDatabase | Class: maintainability_

> _Note: this issue was identified against the code base at commit `37db05d02cd6155664fa121baea6cf84d66a365b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate declares, in so many words, that a refusal shared by several handlers is decided and worded ONCE in `state.rs` and only lifted into each operation's own error variant at the handler. `RegionState::listed_applications` holds exactly that for the 404 family of "the `ApplicationId` names no application registered here", and its doc names the convention and the two other gates that follow it (`validate_filters`, `application_control_available`).

The 400 family of the identical rule is not hoisted. Three handlers open-code the same decision — look the `ApplicationId` up in this Region's `applications` map and, when it is absent, answer `ValidationException(no_registered_application(id))` — once each: `deregister_application.rs`, `get_component.rs` and `get_database.rs`. (`get_application.rs` reaches the same refusal through `resolve_application_id`, so it is the one site that goes through a state-module resolver.) The three copies are the same branch written three times, so one can be reworded, re-ordered relative to the other preconditions, or left behind when the rule changes, while the other two keep the old behaviour — which is precisely what the crate hoisted `listed_applications` to prevent (a fixed issue already collapsed the 404 copies of this rule out of `ListComponents` and `ListDatabases`).

The fix is the same shape as the one already taken: a `RegionState` method beside `listed_applications` that resolves an `ApplicationId` of this Region or hands back the `ValidationException` the three handlers lift into their own modelled variant. Every response stays byte-identical (the message helper `no_registered_application` is already the one construction site) and every existing test keeps passing.

## Evidence

The convention the crate states, `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2425-2458`:
```rust
    /// The applications of this Region a listing whose `ApplicationId` is OPTIONAL reports
    /// over: the ONE application the request names, or every application registered here
    /// when the request names none — and the modelled `ResourceNotFoundException`
    /// (HTTP 404, [`application_not_found_message`]) when the id the request names is
    /// registered in this Region for no application.
    ///
    /// This is the scoping every optionally-application-scoped listing of this service
    /// shares ... so ONE rule decides which
    /// applications such a listing reaches and how it refuses an id that reaches none,
    /// and each handler lifts the refusal into its own modelled error variant. The same
    /// convention [`validate_filters`] holds for the filter rule and
    /// [`application_control_available`] for the control gate: the rule lives here, the
    /// error channel stays the handler's.
    pub fn listed_applications(
```

Copy 1 — `src/ops/deregister_application.rs:158-173`:
```rust
        if !state
            .region(&region)
            .applications
            .contains_key(&input.application_id)
        {
            ...
            return Err(DeregisterApplicationErrorModeled::ValidationException(
                crate::state::no_registered_application(&input.application_id),
            )
            .into());
        }
```

Copy 2 — `src/ops/get_component.rs:167-172`:
```rust
        let Some(application) = region_state.applications.get(&input.application_id) else {
            return Err(GetComponentErrorModeled::ValidationException(
                crate::state::no_registered_application(&input.application_id),
            )
            .into());
        };
```

Copy 3 — `src/ops/get_database.rs:180-187`:
```rust
        if let Some(application_id) = input.application_id.as_deref() {
            if !region_state.applications.contains_key(application_id) {
                return Err(GetDatabaseErrorModeled::ValidationException(
                    crate::state::no_registered_application(application_id),
                )
                .into());
            }
        }
```

The shared message helper that is already a single site (so the duplication is the branch, not the wording), `src/state.rs:3976-3981`:
```rust
pub fn no_registered_application(reference: &str) -> ValidationException {
    validation(format!(
        "No registered application found for account: {}, and application: {reference}",
        ::engine::emulator_account_id()
    ))
}
```

Tests that pin all three copies' responses and must stay unchanged: `tests/all/deregistration_window.rs:114-139` (rows for `/get-application`, `/deregister-application` and `/get-component`, all asserting `no_registered_application` at 400 `ValidationException`); `tests/all/application_reference_refusals.rs:164-181` (DeregisterApplication and GetApplication rows); `tests/all/database_reference_rule.rs:298-329` (the "an application nothing registered" row for `/get-database`); `tests/all/region_scoping.rs:80`.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2425-2458`: the crate states that the "an `ApplicationId` that names no application registered here" rule is decided in one place and that each handler only lifts the refusal into its own error variant — and holds the 404-family version there as `RegionState::listed_applications`.
2. Grep the handlers for the 400-family version: `rg -n 'no_registered_application' services/service-com-amazonaws-ssmsap-ssmsap/src/ops` — `deregister_application.rs:170`, `get_component.rs:169`, `get_database.rs:183` (plus `get_application.rs:184`, which reaches it through the state-module resolver `resolve_application_id`).
3. Compare the three: each repeats the same `applications.contains_key`/`applications.get` lookup against this Region's partition and the same `ValidationException(no_registered_application(id))`, so the branch is written three times while the message has one construction site.
4. Confirm the precedent: the fixed issue `20261125T212446Z-ssm-sap-listcomponents-maintainability` collapsed exactly this duplication for the 404 family (ListComponents/ListDatabases) into `listed_applications`; the 400 family was left with three copies.
