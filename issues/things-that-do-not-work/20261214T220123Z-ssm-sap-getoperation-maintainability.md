Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: f55c3bea97ba82df7af22abf58122dcb1a0ca95c

# Collapse the duplicated "record's terminal status has fallen due" rule onto the RetainedRecord trait

_Filed: 2026-12-14T22:01:23Z_
_Operation: GetOperation | Class: maintainability_

> _Note: this issue was identified against the code base at commit `f55c3bea97ba82df7af22abf58122dcb1a0ca95c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate holds two retained record kinds — `StoredOperation` (what `GetOperation`/`ListOperations`/`ListOperationEvents` read) and `StoredConfigurationCheckOperation` (what `GetConfigurationCheckOperation`/`ListConfigurationCheckOperations`/`ListSubCheckResults` read) — and both decide the SAME rule for when the clock owes a record its terminal status: the record is still `INPROGRESS` and `now` has reached its `terminal_due_at`. The rule is written twice: once inlined as a guard inside `StoredOperation::settle`, once factored out as `StoredConfigurationCheckOperation::terminal_due`. The two copies can drift — a change to one (say, making the comparison strict, or adding a second non-terminal status) silently leaves the other kind of record settling by the old rule, so `GetOperation` and `GetConfigurationCheckOperation` would disagree about when work the clock already finished is reported as finished. The crate ALREADY has the one place both kinds share: `state/retention.rs` defines the `RetainedRecord` trait over exactly these two types and already reads `status()` and `terminal_due_at`-adjacent readings (`status()`, `start_time()`) off them for the eviction order. Hoisting the due test onto that trait (and having `StoredOperation::settle` call it, as the configuration-check half already does) leaves every response and every existing test byte-identical: it is the same boolean, computed in one place instead of two.

## Evidence

Copy 1 — inlined in `StoredOperation::settle`, services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:1835-1838:
```rust
    pub fn settle(&mut self, now: SystemTime) {
        if self.status != OPERATION_STATUS_INPROGRESS || now < self.terminal_due_at {
            return;
        }
```

Copy 2 — factored out for the other retained record, services/service-com-amazonaws-ssmsap-ssmsap/src/state/configuration_checks.rs:881-885:
```rust
    /// Whether the terminal status of this run has fallen due by `now` and has not been
    /// materialised yet — which is when [`Self::settle`] has something to do.
    pub fn terminal_due(&self, now: SystemTime) -> bool {
        self.status == OPERATION_STATUS_INPROGRESS && now >= self.terminal_due_at
    }
```

The shared home that already exists for exactly these two types, services/service-com-amazonaws-ssmsap-ssmsap/src/state/retention.rs:24-60:
```rust
pub(super) trait RetainedRecord {
    /// This record's `OperationStatus` — see the `OPERATION_STATUS_*` constants.
    fn status(&self) -> &str;
...
impl RetainedRecord for StoredOperation { ... }
impl RetainedRecord for StoredConfigurationCheckOperation { ... }
```
and its module doc states the intent that one rule serve both kinds (retention.rs:11-15): "That order is stated here, once, as [`RetainedRecord::eviction_rank`] ... so no caller can bound one by a rule of its own."

The duplicated rule is also what the two settle call sites in `RegionState::settle` are driven by — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2163 (`.filter(|(_, run)| run.terminal_due(now))`) and state.rs:2208-2210 (`for operation in self.operations.values_mut() { operation.settle(now); }`) — so the two copies are reached on every request.

Test coverage that pins the behaviour and must stay unchanged: tests/all/record_retention_policy.rs, tests/all/operation_record_reachability.rs, tests/all/operation_milestone_status.rs, tests/all/configuration_check_evaluation_instant.rs, tests/all/configuration_checks_in_flight.rs, tests/all/list_operations.rs, tests/all/list_operation_events.rs.

## Steps to Reproduce

1. Open services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs and read `StoredOperation::settle` at line 1835: the due test is the inlined guard `self.status != OPERATION_STATUS_INPROGRESS || now < self.terminal_due_at`.
2. Open services/service-com-amazonaws-ssmsap-ssmsap/src/state/configuration_checks.rs and read `StoredConfigurationCheckOperation::terminal_due` at line 883: the same test, written as `self.status == OPERATION_STATUS_INPROGRESS && now >= self.terminal_due_at`.
3. Open services/service-com-amazonaws-ssmsap-ssmsap/src/state/retention.rs and observe the `RetainedRecord` trait is already implemented for BOTH of those types (lines 42-60), so a single `terminal_due` on that trait would serve both.
4. Change one copy only (for example make the comparison in state.rs:1836 strict) and observe that `GetOperation` and `GetConfigurationCheckOperation` now materialise terminal status at different instants, with no test or type-check forcing the other copy to follow.
