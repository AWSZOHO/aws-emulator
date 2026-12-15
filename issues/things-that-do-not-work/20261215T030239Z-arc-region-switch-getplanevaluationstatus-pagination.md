Issue-Severity: LOW
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 32c6794071f1028f8d0425ffa0309b9e6493de8e

# A non-canonical nextToken ("+1", "01") is accepted as a page position the service never issued

_Filed: 2026-12-15T03:02:39Z_
_Operation: GetPlanEvaluationStatus | Class: pagination_

> _Note: this issue was identified against the code base at commit `32c6794071f1028f8d0425ffa0309b9e6493de8e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every paginated operation of this crate resolves `nextToken` through the one shared helper `crate::state::next_token_offset`, which decodes it with `token.parse::<usize>()`. Rust's unsigned integer `FromStr` accepts a leading `+` sign and leading zeros, so `"+1"` and `"01"` both decode to position 1 — yet the only tokens this service ever hands out are the canonical decimal strings produced by `end.to_string()` (e.g. `src/ops/get_plan_evaluation_status.rs:261`, `src/state.rs:1526`). The result is a 200 that resumes a walk from a token the service never issued, which is exactly what the helper's own documentation and the crate's own test-suite rule say must be refused with 400 `Failed to decrypt or deserialize the token: <token>`.

The gap is visible as an inconsistency inside the refusal set the crate already implements: a space-padded position (`" 1"`) IS refused, because `parse` rejects surrounding whitespace, while a `+`-signed or zero-padded position of the same list is silently honoured. Both are "a value of another form" by the crate's own definition. Because `next_token_offset` is the single reading of that rule, the same hole is present in all eight paginated operations (`GetPlanEvaluationStatus`, `GetPlanExecution`, `ListPlanExecutionEvents`, `ListPlanExecutions`, `ListPlans`, `ListPlansInRegion`, `ListRoute53HealthChecks`, `ListRoute53HealthChecksInRegion`); it is filed once against the first checklist operation whose handler calls the helper.

## Evidence

The rule the crate states for itself — `services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/state.rs:566`-`574`:
```
/// The position in the selected list a `nextToken` resumes at, or
/// [`undecodable_next_token_message`] for a value this service could not have issued.
///
/// An absent token starts at the first item. A present one is a position this service
/// serialised, so a value that is not one is refused rather than silently read as the
/// first page — a caller replaying a stale or forged token is told so instead of being
/// handed results it did not ask for.
```

The code under that doc — `src/state.rs:575`-`582`:
```
pub fn next_token_offset(next_token: Option<&str>) -> Result<usize, String> {
    match next_token {
        None => Ok(0),
        Some(token) => token
            .parse::<usize>()
            .map_err(|_| undecodable_next_token_message(token)),
    }
}
```
`"+1".parse::<usize>()` and `"01".parse::<usize>()` are both `Ok(1)`: Rust's unsigned `FromStr` accepts an optional `+` prefix and arbitrary leading zeros, rejecting only `-` and surrounding whitespace.

The handler that calls it — `src/ops/get_plan_evaluation_status.rs:194`-`198`:
```
        // The token is a position in the plan's warning list; the only ones this service
        // hands out are positions strictly inside it. This operation models no
        // client-input error, so a token it never issued is the 400 the wrapper carries.
        let offset = crate::state::next_token_offset(input.next_token.as_deref())
            .map_err(crate::scaffolded::Scaffolded::validation)?;
```

The same rule as the test suite states it — `tests/all/pagination_token_refusal.rs:3`-`13`:
```
//! How every paginated operation of this service refuses a `nextToken` it did not issue.
//!
//! The rule under test, asserted over a SET of refused values and over EVERY operation
//! that pages rather than one recorded call: a pagination token of this service is an
//! opaque value the service itself serialises and protects, so a `nextToken` the service
//! cannot recover a page position from — a value of another form, or a position no page
//! of this list ever handed out — is refused as a client error ...
```
Its value table (`tests/all/pagination_token_refusal.rs:225`-`246`) covers `"-1"`, `"1.5"`, `" 1"` ("a position padded with a space"), `"0x1"` and `"99999"` — but not `"+1"` or `"01"`, the two non-canonical forms that pass `parse::<usize>()`.

## Steps to Reproduce

1. Create a plan whose stored configuration raises at least two evaluation warnings (e.g. `CreatePlan` with `regions: ["us-east-1","us-west-2"]`, an `executionRole` no IAM role exists for, and an `activate` workflow whose steps configure a resource in only one of the two Regions).
2. Call `GetPlanEvaluationStatus` with `{"planArn": <arn>, "nextToken": " 1"}` — observe HTTP 400 `ValidationException` with `Failed to decrypt or deserialize the token:  1`, as the crate's rule requires.
3. Call `GetPlanEvaluationStatus` with `{"planArn": <arn>, "nextToken": "+1"}` — observe HTTP 200 with the warning list resumed at position 1, a token the service never issued.
4. Call the same with `{"nextToken": "01"}` — observe HTTP 200 again.
5. Repeat steps 3-4 against any other paginated operation (`ListPlans`, `ListPlanExecutions`, `ListRoute53HealthChecks`, …) — same result, because all of them resolve the token through `crate::state::next_token_offset`.
