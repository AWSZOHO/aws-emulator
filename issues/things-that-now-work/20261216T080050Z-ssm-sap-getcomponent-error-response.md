Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: 37db05d02cd6155664fa121baea6cf84d66a365b

# The "unregistered ApplicationId" refusal census claims to span every operation that takes one, while its sibling census in the same crate lists four more

_Filed: 2026-12-16T08:00:50Z_
_Operation: GetComponent | Class: error-response_

> _Note: this issue was identified against the code base at commit `37db05d02cd6155664fa121baea6cf84d66a365b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/application_reference_refusals.rs` holds a table, `id_refusals()`, whose doc declares it to be the complete census of this service's "names no registered application" refusals: "The rows: every implemented operation that takes an `ApplicationId` and refuses one that names no registered application." The module doc above it spells out BOTH error families the census is supposed to span (the 404 `ResourceNotFoundException` control calls and the 400 `ValidationException` calls that model no not-found error), and where the module DOES delegate a dimension to another suite it says so explicitly ("References arriving as an `ApplicationArn` or an `AppRegistryArn` are pinned by [`crate::application_lifecycle`] and are not restated here").

The rows under that claim cover six operations: StartApplication, StopApplication (twice, differing only in optional members), StartApplicationRefresh, DeregisterApplication, GetApplication, ListOperations. A sibling census in the SAME crate — `REFUSALS` in `tests/all/deregistration_window.rs` — asks the very same condition of four MORE operations: GetComponent, UpdateApplicationSettings, StartConfigurationChecks and ListConfigurationCheckOperations. Three further handlers refuse the same condition and appear in neither table: GetDatabase (`ValidationException`, `no_registered_application`), ListComponents and ListDatabases (`ResourceNotFoundException`, `application_not_found_message`, via `RegionState::listed_applications`).

So the two censuses of one crate disagree about what "every implemented operation that takes an `ApplicationId`" is, and the one that claims completeness is the shorter of the two. A reader who trusts the claim will conclude that GetComponent's and GetDatabase's 400-family wording, and StartConfigurationChecks'/UpdateApplicationSettings'/ListConfigurationCheckOperations' 404-family wording, are covered by the stated rule when that table pins none of them — and a handler added or reworded later is checked against a census that does not contain it. Either the sentence has to be narrowed (as the ApplicationArn/AppRegistryArn delegation already is) or the missing rows added.

## Evidence

The completeness claim, `services/service-com-amazonaws-ssmsap-ssmsap/tests/all/application_reference_refusals.rs:119-123`:
```rust
/// The rows: every implemented operation that takes an `ApplicationId` and refuses one
/// that names no registered application. The two `StopApplication` rows differ in the
/// optional members they carry, so the refusal is shown to be the reference's and not the
/// switches'.
fn id_refusals() -> Vec<Refusal> {
```
and the module doc that says the census spans both error families, `tests/all/application_reference_refusals.rs:8-16`:
```rust
//! 1. A request naming an application this account and Region holds no registration for
//!    is refused with a message BUILT FROM THE REQUEST, at the status and error shape
//!    that operation models ... An
//!    application-CONTROL call ... models
//!    `ResourceNotFoundException` ... an operation that models no not-found error answers the same
//!    condition with a `ValidationException` (400)
```
with the explicit delegation note that shows the module marks what it leaves out, `tests/all/application_reference_refusals.rs:25-27`:
```rust
//! ... References
//! arriving as an `ApplicationArn` or an `AppRegistryArn` are pinned by
//! [`crate::application_lifecycle`] and are not restated here.
```
The rows actually under that claim, `tests/all/application_reference_refusals.rs:124-192` — StartApplication (:126), StopApplication (:134), StartApplicationRefresh (:142), "StopApplication with every switch set" (:150), DeregisterApplication (:167), "GetApplication by ApplicationId" (:175), ListOperations (:185).

The sibling census in the same crate that lists four more, `tests/all/deregistration_window.rs:111-200`:
```rust
/// Every call this suite asks for the deregistered id: the read the recording shows
/// refused, the mutating calls on the other error family, and the application-scoped
/// listings.
const REFUSALS: &[Refusal] = &[
```
with rows `path: "/get-component"` (:134), `path: "/update-application-settings"` (:171), `path: "/start-configuration-checks"` (:187) and `path: "/list-configuration-check-operations"` (:194).

The handlers that refuse the condition and appear in NEITHER table:
- `src/ops/get_database.rs:180-187`:
```rust
        if let Some(application_id) = input.application_id.as_deref() {
            if !region_state.applications.contains_key(application_id) {
                return Err(GetDatabaseErrorModeled::ValidationException(
                    crate::state::no_registered_application(application_id),
                )
```
- `src/ops/list_components.rs:178-180` and `src/ops/list_databases.rs:171-173`, both lifting `RegionState::listed_applications`' refusal (`src/state.rs:2444-2453`, `not_found(application_not_found_message(application_id))`).

Test coverage of the omitted behaviour (so the gap is the claim, not the behaviour): `tests/all/deregistration_window.rs:114-200` covers GetComponent/UpdateApplicationSettings/StartConfigurationChecks/ListConfigurationCheckOperations; `tests/all/database_reference_rule.rs:298-306` ("an application nothing registered") covers GetDatabase; `tests/all/component_listing.rs:573` and `tests/all/application_scoped_listing.rs:67` cover the listings.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-ssmsap-ssmsap/tests/all/application_reference_refusals.rs:119-123` — the doc declares `id_refusals()` to hold "every implemented operation that takes an `ApplicationId` and refuses one that names no registered application".
2. Enumerate the rows at lines 124-192: six distinct operations (StartApplication, StopApplication, StartApplicationRefresh, DeregisterApplication, GetApplication, ListOperations).
3. Read the sibling census `REFUSALS` at `tests/all/deregistration_window.rs:114-200`: it asks the same condition of `/get-component` (:134), `/update-application-settings` (:171), `/start-configuration-checks` (:187) and `/list-configuration-check-operations` (:194) — four operations the first table claims do not exist.
4. Grep the handlers for the same refusal: `src/ops/get_database.rs:180-187` (`no_registered_application`), `src/ops/list_components.rs:178-180` and `src/ops/list_databases.rs:171-173` (`listed_applications` -> `application_not_found_message`) — three more, in neither table.
5. Note that the module marks its other omission explicitly (lines 25-27, ApplicationArn/AppRegistryArn delegated to `application_lifecycle`) but marks none for these seven, so the claim and the rows under it contradict each other.
