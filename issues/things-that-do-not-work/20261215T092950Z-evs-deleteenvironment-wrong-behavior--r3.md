Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: e189f88038fc0e9171b2ca280673da0c44d8b54c

# The environment-deletion cascade raw-assigns each connector's modifiedAt, skipping the applied_change_at_ms guard the per-connector delete applies to the identical change

_Filed: 2026-12-15T09:29:50Z_
_Operation: DeleteEnvironment | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e189f88038fc0e9171b2ca280673da0c44d8b54c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

When `DeleteEnvironment` accepts a deletion it cascades to every live connector of the environment through `StoredEnvironment::start_dependent_deletions`, which moves the connector to `DELETING` and dates it by PLAIN ASSIGNMENT of the instant the deletion was accepted:

    connector.state = CONNECTOR_DELETING.to_string();
    connector.modified_at_ms = now_ms;

The sibling handler that applies the *same* state change to the *same* field — `DeleteEnvironmentConnector`, moving one connector from a live state to `DELETING` at an instant the handler read with the store lock held — writes it through the guard this crate single-homes for exactly that case:

    connector.state = crate::state::CONNECTOR_DELETING.to_string();
    connector.modified_at_ms =
        crate::state::applied_change_at_ms(connector.modified_at_ms, modified_at_ms);

`applied_change_at_ms` exists precisely because the raw instant "alone does not always say" that the record moved, and because it "keeps it from ever moving backwards". The cascade is the one remaining writer of a child record's stamp that is driven by a handler-applied change and skips it (state.rs:2144 is the settle counterpart of the clock materialisation at state.rs:928/1398, which the crate explicitly sanctions writing `pending.due_at_ms` raw).

Two observable consequences, both of which the guard is documented to prevent:

1. **The change is reported as no change at all.** A connector whose own pending transition (`CREATING`/`UPDATING` -> `ACTIVE`) came due inside the millisecond the deletion was accepted carries `modified_at_ms == pending.due_at_ms`, and `accepted_at_ms` lands in that same millisecond. The raw assignment leaves the stamp untouched, so `ListEnvironmentConnectors` / `DeleteEnvironmentConnector` report the connector as `DELETING` with the very `modifiedAt` it carried while it was `ACTIVE` — "the record would then report the change it has just served as no change at all" (the sentence `applied_change_at_ms` is written for).

2. **The stamp moves backwards.** `UpdateEnvironmentConnector` dates its change through `applied_change_at_ms`, so a no-op-millisecond update leaves `connector.modified_at_ms = previous_ms + 1` — one millisecond AHEAD of the wall clock at that instant. A `DeleteEnvironment` accepted in that same millisecond then raw-assigns `accepted_at_ms`, which is strictly less, so the connector's `modifiedAt` goes backwards while its state advances from `UPDATING` to `DELETING`.

This is not the gap the two already-fixed stamp issues close: 20261029T102144Z-evs-deleteenvironment-wrong-behavior--r2 names the ENVIRONMENT's own stamp and its VLANs' in `DeleteEnvironment`, and 20261028T204138Z-evs-deleteenvironmentconnector-wrong-behavior--r2 names the connector/host stamps written by the per-child delete HANDLERS. Neither reaches `start_dependent_deletions`, which is the cascade path inside the state module.

## Evidence

The guard, and the exact failure mode it is written for — services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs:410-427:
```
/// Date one stored record's `modifiedAt` at a change a handler has just APPLIED to it at
/// `at_ms`: the LATER of that instant and the millisecond after the one the record already
/// carries.
///
/// A change applied to a record is a LATER change than whatever the record was last
/// stamped for, so the stamp it leaves states it: a reader compares the two stamps to see
/// that the record moved. `at_ms` alone does not always say so. It is read from the wall
/// clock with the store lock held, after the materialisation of whatever transition the
/// record was owed ([`due_after_transition_delay`] states why that reading is never
/// EARLIER than the stamp that materialisation wrote), so the two land in the same
/// millisecond whenever a transition came due inside the millisecond the change was
/// applied in — and the record would then report the change it has just served as no
/// change at all. The stamp then takes the next millisecond, the earliest instant that
/// states the change, which is also what keeps it from ever moving backwards
/// ([`note_modified_at`] is that guard where a record shares one stamp with another).
pub fn applied_change_at_ms(previous_ms: i64, at_ms: i64) -> i64 {
    at_ms.max(previous_ms.saturating_add(1))
}
```

The cascade that skips it — src/state.rs:2100-2115:
```
    pub fn start_dependent_deletions(&mut self, deletion: &PendingTransition, now_ms: i64) {
        for connector in self.connectors.values_mut() {
            // The same one predicate every reader and writer of a connector resolves
            // records by ([`StoredConnector::is_live`]): a record whose teardown has
            // already started is left exactly as it stands.
            if !connector.is_live() {
                continue;
            }
            connector.state = CONNECTOR_DELETING.to_string();
            connector.modified_at_ms = now_ms;
```

The sibling that applies the identical change through the guard — src/ops/delete_environment_connector.rs:299-312:
```
        // Tearing the connection to the appliance down has started but is not finished:
        // the connector is DELETING and the clock owes it DELETED.
        let due_at = if already_going_away {
            None
        } else {
            let pending =
                crate::state::PendingConnectorState::starting_now(crate::state::CONNECTOR_DELETED);
            let due_at = pending.due_at;
            connector.state = crate::state::CONNECTOR_DELETING.to_string();
            connector.modified_at_ms =
                crate::state::applied_change_at_ms(connector.modified_at_ms, modified_at_ms);
            connector.pending = Some(pending);
            Some(due_at)
        };
```

The other guarded writer of the same field, whose stamp can be one millisecond ahead of the wall clock — src/ops/update_environment_connector.rs:390-392:
```
            connector.state = crate::state::CONNECTOR_UPDATING.to_string();
            connector.modified_at_ms =
                crate::state::applied_change_at_ms(connector.modified_at_ms, modified_at_ms);
```

The caller that hands the cascade its raw instant — src/ops/delete_environment.rs:251-297:
```
            // The instant the deletion was accepted, read once so the environment and
            // every resource of it that goes away with it carry one stamp.
            let accepted_at_ms = crate::state::now_ms();
...
            environment.start_dependent_deletions(&deletion, accepted_at_ms);
```
(the environment's own stamp two lines above goes through `crate::state::note_modified_at`, src/ops/delete_environment.rs:259, and each VLAN's at :268 — only the connectors are written raw.)

That the raw form at state.rs:2144 (`connector.modified_at_ms = settled_at_ms;` in `finish_dependent_deletions`) is NOT the same case: it mirrors the clock materialisation, which the crate sanctions — src/state.rs:922-929:
```
    /// instant and never the reading instant, so two reads report one `modifiedAt`.
    pub fn materialise_due_transition(&mut self, now: Instant) {
        let Some(pending) = self.pending.clone().filter(|pending| now >= pending.due_at) else {
            return;
        };
        self.state = pending.state.to_string();
        self.modified_at_ms = pending.due_at_ms;
```

Test coverage: `tests/all/record_stamp_backwards_guard.rs` drives the `DeleteEnvironment` row but asserts only the ENVIRONMENT's stamp and its VLANs' — `Change::DeleteEnvironment => Some(("environment", "environmentState", "DELETING"))` (tests/all/record_stamp_backwards_guard.rs:331) and the VLAN assertion at :602-609 (`if matches!(change, Change::DeleteEnvironment) { let vlan_ms = earliest_vlan_stamp(...) }`). No row reads the cascaded CONNECTOR's `modifiedAt` back after a `DeleteEnvironment`, and `tests/all/record_stamp_monotonicity.rs`'s `Change::DeleteEnvironment` subject (:201, :362-390) is likewise `Some("environment")`. The cascade's stamp is therefore uncovered.

## Steps to Reproduce

1. Mount Amazon EVS (with EC2, Secrets Manager and Premium Support seeded as tests/all/connectors.rs does) and CreateEnvironment with a VCF version Amazon EVS installs; let the CREATING -> CREATED transition settle.
2. CreateEnvironmentConnector for type VCENTER and let its CREATING -> ACTIVE transition settle. Read the connector back with ListEnvironmentConnectors and record its `modifiedAt` (= the instant that transition came due, `pending.due_at_ms`).
3. Delete every ESX host of the environment and let the deletions settle, so the environment is enabled for deletion (DeleteEnvironment refuses while `live_host_count() > 0`).
4. Reproduce consequence 1 deterministically: take this service's store lock from a thread (as tests/all/record_stamp_backwards_guard.rs does), issue DeleteEnvironment while it is held so the call is applied in the same millisecond that `materialise_due_transitions()` dates a still-pending connector transition at, then release it. Read the connector back with ListEnvironmentConnectors: it reports `state: "DELETING"` carrying exactly the `modifiedAt` it carried in its previous state — the cascade applied a change and left the stamp unmoved.
5. Reproduce consequence 2: on a freshly created, settled environment with a settled connector, call UpdateEnvironmentConnector with a new `applianceFqdn` in the same millisecond the connector's own transition came due, so `applied_change_at_ms` stores `previous_ms + 1` (one millisecond ahead of the wall clock); record that `modifiedAt`. In that same millisecond call DeleteEnvironment. Read the connector back: `state` has advanced to `DELETING` while `modifiedAt` has moved BACKWARDS to the deletion instant.
6. Contrast: run step 4/5 against DeleteEnvironmentConnector instead of DeleteEnvironment — the stamp advances, because that handler writes the same field through `crate::state::applied_change_at_ms` (src/ops/delete_environment_connector.rs:308-309).
