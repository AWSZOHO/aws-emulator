Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 47cb512a999f5d38cbbe29e83725bfac7ab642de

# UpdateScope decides a target's Region against the CALLER's credential scope and never against the Region the addressed scope lives in

_Filed: 2026-12-13T03:41:33Z_
_Operation: UpdateScope | Class: validation_

> _Note: this issue was identified against the code base at commit `47cb512a999f5d38cbbe29e83725bfac7ab642de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

A scope is a per-account/Region record in this crate: `CreateScope` stores the Region its request was made in on the record (`Scope::region`), counts the one-scope quota per that Region (`scopes_in_region`), and mints the scope's ARN with that Region segment.

`UpdateScope` ignores that field completely. It resolves the scope out of the global `scopes` map by `scopeId` alone, and then enforces its Region rule — "a target this request would ADD has to name the Region the request is made in" — against `request_region(ctx.parts())`, i.e. the SigV4 credential scope of whoever is calling, not against the Region of the scope being edited. Two wrong outcomes follow for a scope addressed from another Region:

1. Every target naming the scope's OWN Region is refused 400 "The target region must match the service region" — including the account/Region pairs the scope already holds, so a pair the create stored is un-re-addable and the `already_present` refusal below it is unreachable.
2. Every target naming the CALLER's Region is accepted and written into the record — so the stored scope ends up holding Region/account pairs for a Region it does not live in, while the `scopeArn` the same response echoes back still carries the create's Region. Signing the next update for yet another Region grows the same record again with that Region's pairs.

So the rule the handler's own comment appeals to ("Network Flow Monitor generates metrics for the Region it runs in") is applied to a Region the record never names, and one scope's target set is partitioned by whichever credential scope each caller happens to sign with. The crate either has to resolve the scope per Region or decide the rule from `scope.region`; it does neither.

This is distinct from the open issue 20261207T153047Z-networkflowmonitor-createscope-validation, which is that `CreateScope` applies NONE of UpdateScope's target checks. Here the check runs, on the UpdateScope path, against the wrong Region.

## Evidence

The Region UpdateScope decides with, services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/ops/update_scope.rs:201-203:
```
        // The Region this request is made in: the "service region" every target it
        // adds has to name, and the Region the missing-scope ARN is rendered in.
        let region = crate::state::request_region(ctx.parts());
```
The scope is then resolved with no Region at all, src/ops/update_scope.rs:213:
```
        let Some(scope) = state.scopes.get_mut(&input.scope_id) else {
```
and the rule is enforced against the caller's Region, src/ops/update_scope.rs:220-226:
```
        // Network Flow Monitor generates metrics for the Region it runs in, so a
        // target this request would ADD has to name the Region the request is made
        // in. ...
        if to_add.iter().any(|target| target.region != region) {
            return Err(UpdateScopeErrorModeled::ValidationException(cross_region_target()).into());
        }
```
with the sentence src/ops/update_scope.rs:302-309: `"invalid input -> (invalid targets -> (The target region must match the service region -> (for the specified target resource)))"`.

The record the crate holds, and what it says the Region means — src/state.rs:293-297:
```
    /// The Region this scope lives in: the one the create request was made in,
    /// which is also its ARN's Region segment. A scope is a per-account/Region
    /// resource, so this is what [`SCOPE_QUOTA`] is counted per
    /// ([`ComAmazonawsNetworkflowmonitorNetworkflowmonitorState::scopes_in_region`]).
    pub region: String,
```
The create side that does honour it — src/ops/create_scope.rs:219 `if state.scopes_in_region(&region) >= crate::state::SCOPE_QUOTA {` and src/ops/create_scope.rs:255 `region: region.clone(),` — over src/state.rs:1145-1153:
```
    /// How many scopes this account holds in `region` — what [`SCOPE_QUOTA`] is
    /// counted against, so a create claims a slot in the Region its request was
    /// made in and leaves every other Region's slot alone.
    pub fn scopes_in_region(&self, region: &str) -> usize {
```
And the answer UpdateScope returns for the record it just edited still reports the create's ARN, src/ops/update_scope.rs:349-355: `scope_arn: scope.scope_arn.clone(),`.

Test coverage, and the gap in it: tests/all/control_plane_updates.rs:339-347 is the only suite for this rule and it builds every row's scope IN the signed Region, so no row has a scope whose own Region differs from the request's:
```
async fn update_scope_refuses_a_target_from_another_region() {
    // RULE B is about the Region the REQUEST is made in, not about a constant: the
    // same target is accepted under one credential scope and refused under
    // another.
    for signed in ["us-west-2", "eu-central-1", "ap-northeast-1"] {
        let emulator = Emulator::new_in(signed);
        let held = OTHER_ACCOUNTS[0];
        let scope_id = scope_with(&emulator, &[(held, signed)]).await;
```
The stated reason there is "the Region the REQUEST is made in, not ... a constant" — it pins that the rule is not hardcoded, not that a scope of another Region is edited by the caller's Region. tests/all/scope_quota.rs:251 ("RULE Q's two complements: the quota is per REGION — each Region's slot is its own") is the complement that establishes a scope belongs to one Region.

## Steps to Reproduce

1. Sign requests for us-west-2 and CreateScope with targets=[{region:'us-west-2', targetIdentifier:{targetId:{accountId:'111111111111'}, targetType:'ACCOUNT'}}] — 200; the record stores region='us-west-2' and the scopeArn carries us-west-2.
2. Re-sign for us-east-1 (the harness supports this: `Emulator::new_in("us-east-1")`, tests/all/control_plane_updates.rs:345) and call UpdateScope(scopeId=<that scope>, {"resourcesToAdd":[{region:'us-west-2', targetIdentifier:{targetId:{accountId:'222222222222'}, targetType:'ACCOUNT'}}]}) — refused 400 "The target region must match the service region", although us-west-2 is the Region the scope lives in and the Region of every target it already holds.
3. Same credential scope, now add a target for the CALLER's Region: UpdateScope(scopeId=<that scope>, {"resourcesToAdd":[{region:'us-east-1', targetIdentifier:{targetId:{accountId:'222222222222'}, targetType:'ACCOUNT'}}]}) — accepted 200 and stored; GetScope reports a scope whose scopeArn is us-west-2 holding a us-east-1 pair.
4. Sign for us-west-2 again and replay step 3's request — refused with the same cross-region sentence, so the pair now in the record cannot be re-added (and cannot reach the "already in scope" refusal of tests/all/scope_quota.rs:452) from the Region the scope belongs to.
5. Repeat step 3 under a third credential scope (eu-central-1) — accepted again, so one scope accumulates Region/account pairs for every Region a caller signs with.
