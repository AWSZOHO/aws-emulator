Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 0bb11821677d36ad01fdea1872d3af33735e4a59

# The scopeId wire-status/error-code table excludes UpdateScope on the ground that it "is still a 501 stub", which it is not

_Filed: 2026-12-16T14:40:58Z_
_Operation: UpdateScope | Class: error-response_

> _Note: this issue was identified against the code base at commit `0bb11821677d36ad01fdea1872d3af33735e4a59`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/wire_status_and_error_classes.rs` declares its `SCOPE_OPS` table to be "Every implemented operation of this service whose input carries a `scopeId`" and asserts, over it, both of this service's scope-identifier wire rules: a malformed `scopeId` answers 400 with `state::INVALID_SCOPE_ID`, and an absent one answers the operation's own modelled resolution status/code.

`UpdateScope` (`PATCH /scopes/{scopeId}`) is left out of that table, twice on the stated ground that it "is still a 501 scaffold — it has its own issue". That ground is false in this checkout: `src/ops/update_scope.rs` carries no `//! SCAFFOLDED, NOT IMPLEMENTED:` header and no `Scaffolded::not_implemented` return, and it implements exactly the two rules the table asserts — the malformed-form refusal through `crate::state::invalid_scope_id()` and the absent-scope 404 through `crate::state::scope_not_found()`. Its own stub issue (20261022T213607Z-...-updatemonitor-stub and the UpdateScope cause of 20261022T213607Z-networkflowmonitor-control-plane-...) is closed/fixed.

So the one table that pins the STATUS and the CODE this service puts on the wire for a scope identifier covers two of the three scope-resource operations and claims to cover all the implemented ones. The exclusion is not a reasoned carve-out for a differently-behaving operation (`UpdateScope` behaves exactly like `GetScope` and `DeleteScope` here); it is a stale census that survived the implementation of the operation it excludes, so a regression in `UpdateScope`'s 400/404 wire classes is unpinned while the suite still reports the rule as fully covered.

## Evidence

The suite's own census, services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/tests/all/wire_status_and_error_classes.rs:19-20:
```
//! value can fail that form (not hex, no groups, a group short or long, a group too
//! few or too many, trailing text) and every operation of this service that carries a
//! `scopeId` label — `UpdateScope` excepted, which is still a 501 stub.
```
and the table it heads, tests/all/wire_status_and_error_classes.rs:179-185:
```
/// Every implemented operation of this service whose input carries a `scopeId`, with
/// what it answers for a scope the store does not hold: the resolution error its model
/// declares, or — for the two `StopQuery*` of this plane, whose output shape is empty
/// and which therefore report no resolution at all — the modelled 200. `UpdateScope`
/// (`PATCH /scopes/{scopeId}`) is absent because it is still a 501 scaffold — it has
/// its own issue.
const SCOPE_OPS: &[ScopeOp] = &[
```
(the rows that follow are GetScope, DeleteScope and the eight `/workloadInsights/{scopeId}/…` operations — no `PATCH /scopes/{scopeId}` row.)

The operation it calls a 501 scaffold, src/ops/update_scope.rs:167-170 — the very rule the table asserts:
```
        if !crate::state::is_scope_id(&input.scope_id) {
            return Err(
                UpdateScopeErrorModeled::ValidationException(crate::state::invalid_scope_id())
```
and src/ops/update_scope.rs:214-219, the absent-scope half:
```
        let Some(scope) = state.scopes.get_mut(&input.scope_id) else {
            return Err(UpdateScopeErrorModeled::ResourceNotFoundException(
                crate::state::scope_not_found(&region, &input.scope_id),
            )
            .into());
        };
```

Sibling rows that ARE in the table and assert the identical pair, tests/all/wire_status_and_error_classes.rs:186-204 (`GetScope` and `DeleteScope`, both `malformed_sentence: nfm::state::INVALID_SCOPE_ID`, `absent_status: NOT_FOUND`, `absent_code: Some(RESOURCE_NOT_FOUND)`).

Other suites in the same crate already treat `UpdateScope` as implemented: tests/all/surfaced_refusal_envelope.rs:259 (`case: format!("UpdateScope / {fault}")`), tests/all/error_message_rules.rs:1675 (same), tests/all/control_plane_updates.rs:10 ("RULE A (an update edits a list as a SET): `UpdateScope` applies …") — so the crate contradicts itself about whether the operation exists.

## Steps to Reproduce

1. grep -n 'SCAFFOLDED, NOT IMPLEMENTED' services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/ops/update_scope.rs — no match; the operation is implemented.
2. Read src/ops/update_scope.rs:167-170 and :214-219: both scope-identifier wire rules the table asserts are implemented there.
3. Read tests/all/wire_status_and_error_classes.rs:19-20 and :179-185: the suite excludes UpdateScope from SCOPE_OPS because it "is still a 501 stub" / "still a 501 scaffold".
4. Scan the SCOPE_OPS rows (tests/all/wire_status_and_error_classes.rs:185-290): GetScope, DeleteScope and the eight /workloadInsights/{scopeId}/… operations are present; PATCH /scopes/{scopeId} is not.
5. Cross-check that the crate elsewhere drives UpdateScope as an implemented operation: tests/all/surfaced_refusal_envelope.rs:259, tests/all/error_message_rules.rs:1675, tests/all/control_plane_updates.rs:10.
