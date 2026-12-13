Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 97c5a701c0e8f51407943927177a3a799659b562

# The update replay fingerprint is order- and duplicate-sensitive, so a retry of the very change a clientToken applied is refused as "a different update"

_Filed: 2026-12-12T19:14:55Z_
_Operation: UpdateMonitor | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `97c5a701c0e8f51407943927177a3a799659b562`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every `@idempotent` update of this crate decides "is this a replay?" by hashing the request's resource lists AS THE REQUEST ORDERED THEM (`state::update_fingerprint` -> `hash_list`, and the performance-monitor twin `state::target_update_fingerprint`). But the same handler interprets those very lists as SETS: `Monitor::apply_update` merges them keyed by an entry's identity, so entry order and repeated entries make no difference to what is stored. The two views disagree, and the disagreement turns a retry into an error: two requests that the crate itself applies to exactly the same stored record — the same entries in a different order, or the same entries with a duplicate dropped — hash differently, so the second is classified `UpdateReplay::Mismatch` and REFUSED (`UpdateMonitor`: 400 `ValidationException` "clientToken: this token already applied a different update to this monitor"; `UpdatePerformanceMonitor`: 409 `ConflictException` via `update_token_conflict`), even though applying it again would change nothing.

This is not a rule the crate never attempts: the CREATE replay of this same service deliberately normalizes the comparison to the form the record stores — `Monitor::matches_create` and `Scope::matches_create` compare `deduped_resources(...)` / `deduped_targets(...)` precisely "so a replay of a request carrying a duplicate entry still matches its monitor", and the suite pins that a `CreateScope` replay whose repeat is dropped or MOVED is still a replay. The update path skips the same normalization even though its own merge is set-based, so one half of the service recognises the same ask after reordering and the other half calls it a different one.

The three mismatch shapes the suite does pin are all genuinely different asks (another member, another resource, one extra entry), so normalizing the fingerprint (hash the entries' identities as a set rather than in request order) keeps every one of them refused and keeps the byte-identical replay a replay.

## Evidence

The order-sensitive digest, services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state.rs:895-906:
```
/// What an `UpdateMonitor` request asks for, as ONE fixed-size value a later
/// replay can be compared against: the SHA-256 digest, hex encoded, of the
/// identities of its four resource lists in request order.
...
pub fn update_fingerprint(input: &UpdateMonitorInput) -> String {
```
and what it feeds in, src/state.rs:936-947:
```
fn hash_list<T: MonitorResource>(hasher: &mut ::sha2::Sha256, list: &[T]) {
    hasher.update(list.len().to_le_bytes());
    for entry in list {
        let (resource_type, identifier) = identity_ref(entry);
```
(the length and then each entry positionally, so `[A, B]`, `[B, A]` and `[A, A]` are three different fingerprints).

The SAME lists are applied as sets — src/state.rs:406-410 (`Monitor::apply_update`'s own doc): "Each list is edited as a SET keyed by an entry's identity (`type` + `identifier`): the removals land first and then the additions, so repeating either is a no-op rather than a duplicate or an error." (the merge is `merged_resources`, src/state.rs:790-808, which inserts an addition only `if present.insert(identity(addition))`).

The refusal that order difference produces, src/ops/update_monitor.rs:248-259:
```
        let fingerprint = crate::state::update_fingerprint(&input);
        match monitor.update_replay(input.client_token.as_deref(), &fingerprint) {
            crate::state::UpdateReplay::Replay => return Ok(output(monitor)),
            crate::state::UpdateReplay::Mismatch => {
                return Err(UpdateMonitorErrorModeled::ValidationException(
                    crate::state::field_validation(
                        "clientToken",
                        "this token already applied a different update to this monitor",
```
and the rule that classification is supposed to express, src/state/update_tokens.rs:28-31: "The token already applied a DIFFERENT change (\"Don't reuse the same client token for other API requests\"), so the request is refused rather than answered with a success for a write that was discarded." — here the change is not different.

The sibling comparison that IS normalized, src/state.rs:457-472 (`Monitor::matches_create`): "The request's lists are compared in the form a create STORES them (deduped), so a replay of a request carrying a duplicate entry still matches its monitor." / `same_resources(&self.local_resources, &deduped_resources(&input.local_resources))`; and src/state.rs:334-341 (`Scope::matches_create`): "The request's `targets` are compared in the form a create STORES them (deduped, the way [`Monitor::matches_create`] compares a monitor's lists), so a replay of a request naming one pair twice still matches the scope it minted."

The performance-monitor twin has the identical shape — src/state/performance_monitors.rs:271-286 (`target_update_fingerprint`: "the identities of its two target lists in request order") feeding src/ops/update_performance_monitor.rs:231-242, where the mismatch is the modelled 409 `update_token_conflict`.

Test coverage, which a normalizing fix leaves green:
- tests/all/monitor_update.rs:498-544 pins the three mismatch shapes — "the same resource moved to the other member", "another resource under the same token", "the same resource plus one more" — all of which are different identity SETS and stay refused.
- tests/all/monitor_update.rs:428-478 pins the byte-identical replay answering 200 after an intervening change.
- tests/all/scope_target_set.rs:306-336 pins the contrasting create rule, including the row "the same pairs with the repeat moved" -> 200 replay: "The request compared in the form a create STORES it, so each of these is the same ask as the one that minted the scope."
No test reorders or de-duplicates an UPDATE's list under a replayed token, so nothing pins the refusal.

## Steps to Reproduce

1. CreateScope (targets = one Region/account pair in the request's Region) and keep its `scopeArn`.
2. CreateMonitor {"monitorName":"m1","scopeArn":"<that scope>","localResources":[{"type":"AWS::EC2::VPC","identifier":"vpc-1"}]} -> 200.
3. UpdateMonitor(m1, {"clientToken":"<uuid T>","remoteResourcesToAdd":[{"type":"AWS::AWSService","identifier":"S3"},{"type":"AWS::Region","identifier":"us-east-2"}]}) -> 200; GetMonitor shows both remote resources.
4. Retry the SAME change with the two entries swapped: UpdateMonitor(m1, {"clientToken":"<uuid T>","remoteResourcesToAdd":[{"type":"AWS::Region","identifier":"us-east-2"},{"type":"AWS::AWSService","identifier":"S3"}]}). Expected: the replay the token exists for (200, the record as it stands — applying it is a no-op for the set-based merge). Actual: 400 ValidationException "clientToken: this token already applied a different update to this monitor".
5. Duplicate variant: CreateMonitor m2, then UpdateMonitor(m2, {"clientToken":"<uuid U>","localResourcesToAdd":[{"type":"AWS::Region","identifier":"eu-west-1"},{"type":"AWS::Region","identifier":"eu-west-1"}]}) -> 200 and the entry is stored ONCE (merged_resources dedupes); retry with the single entry [{"type":"AWS::Region","identifier":"eu-west-1"}] under token U -> 400 with the same sentence.
6. Contrast the create path on the same store: CreateScope with clientToken V and targets [p1, p2, p1] -> 200, then CreateScope with clientToken V and targets [p1, p2] -> 200 replay answering with the scope V minted (tests/all/scope_target_set.rs:306-336).
7. Performance-monitor twin: CreatePerformanceMonitor with two VPC targets, UpdatePerformanceMonitor(..., {"clientToken":"<uuid W>","targetsToAdd":[X,Y]}) -> 200, then the same call with [Y,X] -> 409 ConflictException "the clientToken of this request already applied a different update to performance-monitor ...".
