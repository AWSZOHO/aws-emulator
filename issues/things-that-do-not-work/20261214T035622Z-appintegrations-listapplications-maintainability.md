Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: af2eab6926c17f1ba3068dd92fe20a13336bcd69

# The MaxResults-to-page-size conversion is copied verbatim into all six List handlers instead of living beside the cursor codec in state.rs

_Filed: 2026-12-14T03:56:22Z_
_Operation: ListApplications | Class: maintainability_

> _Note: this issue was identified against the code base at commit `af2eab6926c17f1ba3068dd92fe20a13336bcd69`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state.rs` exists precisely so the list handlers share one implementation of the paging primitives, and it already owns the cursor codec (`encode_cursor`/`decode_cursor`) and the `DEFAULT_MAX_RESULTS` constant for that reason. The conversion of the modelled `MaxResults` into the page size the handler actually uses is NOT there: the identical four-line expression is pasted into each of the six List handlers, so the six copies can drift apart (a change to the no-`MaxResults` behaviour or to the `i32 -> usize` fallback has to be made six times, and a missed copy silently gives one listing a different page size from the others).

Moving the expression to a single `state.rs` helper (the module where `DEFAULT_MAX_RESULTS`, `encode_cursor` and `decode_cursor` already live) changes no response and no existing test: every call site computes the same value from the same input.

## Evidence

`src/state.rs:3-10` states the rule this duplication breaks:

    //! Besides the state struct itself this module holds the few helpers the
    //! application, event-integration and data-integration handlers share — ARN
    //! construction, identifier resolution, the request's region, the not-found wording,
    //! the record-to-modelled-shape conversions and the list cursor codec — so the
    //! operation files agree on one implementation of each instead of carrying a copy
    //! apiece that can drift apart.

The same expression, six times, byte-for-byte:

- `src/ops/list_applications.rs:173-177`
- `src/ops/list_event_integrations.rs:170-174`
- `src/ops/list_data_integrations.rs:173-177`
- `src/ops/list_application_associations.rs:190-194`
- `src/ops/list_event_integration_associations.rs:178-182`
- `src/ops/list_data_integration_associations.rs:186-190`

each reading:

    let page_size = input
        .max_results
        .map_or(crate::state::DEFAULT_MAX_RESULTS, |max| {
            usize::try_from(max).unwrap_or(crate::state::DEFAULT_MAX_RESULTS)
        });

while the constant it depends on, and the cursor functions it is used with, are already centralized at `src/state.rs:35` (`pub const DEFAULT_MAX_RESULTS: usize = 50;`), `src/state.rs:1346` (`pub fn encode_cursor`) and `src/state.rs:1352` (`pub fn decode_cursor`).

Tests that cover the behaviour and must stay unchanged: `tests/all/applications.rs:857`, `tests/all/event_integrations.rs:596` / `:1036 the_page_controls_of_the_association_listing_follow_their_published_bounds`, `tests/all/data_integrations.rs:747`, `tests/all/data_integration_associations.rs:871`, `tests/all/application_associations.rs:243`, `tests/all/request_body_rejection.rs:143-151`.

## Steps to Reproduce

1. grep -n 'map_or(crate::state::DEFAULT_MAX_RESULTS' services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/ops/ — six identical hits across the six List handlers.
2. Read services/service-com-amazonaws-appintegrations-amazonappintegrationservice/src/state.rs:3-10 — the module doc says the shared list helpers live there so the operation files do not carry a copy apiece.
3. Observe that `encode_cursor`/`decode_cursor`/`DEFAULT_MAX_RESULTS` are centralized there but the page-size conversion that uses them is not.
