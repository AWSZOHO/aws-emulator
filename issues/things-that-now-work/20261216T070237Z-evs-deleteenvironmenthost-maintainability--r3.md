Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: 8880fa55248b6af7747f8f3d4989fcb6511910ae

# The "this host is already going away" predicate is open-coded in DeleteEnvironmentHost, while the sibling delete asks the state module's single-homed predicate

_Filed: 2026-12-16T07:02:37Z_
_Operation: DeleteEnvironmentHost | Class: maintainability_

> _Note: this issue was identified against the code base at commit `8880fa55248b6af7747f8f3d4989fcb6511910ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Both child-record deletes of this crate need the same branch: "is the record this call addresses already on its way out, so the @idempotent repeat reports it as it stands rather than restarting the teardown?".

`DeleteEnvironmentConnector` asks that question through the predicate the state module single-homes (`StoredConnector::is_live`), and its own comment says in so many words WHY it must be asked there rather than spelled out: "asking it here keeps this delete and every reader of a connector on ONE definition of the line, so a `ConnectorState` moved to either side of it moves for all of them."

`DeleteEnvironmentHost` spells the same branch out inline instead, as a two-way comparison against `HOST_DELETING` / `HOST_DELETED` (src/ops/delete_environment_host.rs:258-259). `StoredHost` single-homes only the OTHER line it needs (`FinishedRecord::is_finished`, `state == HOST_DELETED`, src/state.rs:2954, read by `StoredEnvironment::live_hosts` at :2295 and by `StoredHost::to_wire` at :1439), so the handler's copy is the one reading of a host's lifecycle that lives outside the record it is about and can drift from the other two: `HostState` declares seven values (src/state.rs:142-143 — `CREATING | CREATED | UPDATING | DELETING | DELETED | CREATE_FAILED | UPDATE_FAILED`), so a change to which of them counts as "going away" has to be made in the handler as well as on the record, with nothing tying the two together.

This is the gap the already-FIXED 20261121T094725Z-evs-deleteenvironmentconnector-maintainability closed on the CONNECTOR side ("The 'this connector is already going away' predicate is spelled out in DeleteEnvironmentConnector instead of the StoredConnector::is_live the crate single-homes"); the host side was never brought onto the same footing.

The fix is behaviour-preserving: give `StoredHost` the same `is_live()` the connector record carries (`state != HOST_DELETING && state != HOST_DELETED`) and let the handler ask `!host.is_live()`. Every response and every existing test stays exactly as it is.

## Evidence

The sibling that asks the single-homed predicate, and the reason it states for doing so — services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/delete_environment_connector.rs:266-276:
```
        // `@idempotent`: a connector whose teardown has already started is reported as it
        // stands, so a repeated call neither restarts the teardown nor moves
        // `modifiedAt` — and its precondition is not re-judged, having been judged when
        // the delete that started the teardown was accepted.
        //
        // "Already going away" is exactly the negation of the predicate the state module
        // single-homes ([`crate::state::StoredConnector::is_live`]), which is what
        // `live_connector` and `live_connector_mut` resolve records by: asking it here
        // keeps this delete and every reader of a connector on ONE definition of the
        // line, so a `ConnectorState` moved to either side of it moves for all of them.
        let already_going_away = !connector.is_live();
```

The predicate it names — src/state.rs:937-952:
```
    /// Whether this record is still a connector a request can USE: one whose teardown
    /// has not started.
...
    /// The one predicate behind [`live_connector`] and [`live_connector_mut`], so a
    /// reader and a writer resolve exactly the same records.
    pub fn is_live(&self) -> bool {
        self.state != CONNECTOR_DELETING && self.state != CONNECTOR_DELETED
    }
```

The host delete, which writes the same branch out instead — src/ops/delete_environment_host.rs:256-259:
```
        // `@idempotent`: a host that is already DELETING or DELETED is reported as it
        // stands, so a repeated call neither restarts the removal nor moves `modifiedAt`.
        let already_going_away =
            host.state == crate::state::HOST_DELETING || host.state == crate::state::HOST_DELETED;
```

The only host-lifecycle line the record itself states, which is a DIFFERENT one (DELETED alone) and so does not cover the handler's branch — src/state.rs:2953-2955:
```
    fn is_finished(&self) -> bool {
        self.state == HOST_DELETED
```
read by `StoredEnvironment::live_hosts` (src/state.rs:2292-2296: `self.hosts.values().filter(|host| !host.is_finished())`) and by `StoredHost::to_wire` (src/state.rs:1439: `let gone = self.is_finished();`).

The value set a drift would have to be kept in step across both copies — src/state.rs:140-156:
```
/// The `HostState` values a stored host moves through.
///
/// The model declares `CREATING | CREATED | UPDATING | DELETING | DELETED |
/// CREATE_FAILED | UPDATE_FAILED` (`smithy_query(query="shape", shape="HostState")`).
```
(confirmed by `smithy_query(query="shape", shape="HostState")`: `["CREATING","CREATED","UPDATING","DELETING","DELETED","CREATE_FAILED","UPDATE_FAILED"]`).

Test coverage that pins the behaviour a refactor must leave untouched: `tests/all/host_deletion.rs` drives the first delete to `DELETING` (:190-191 `"DELETING", "case {case:?}: expected DELETING, got {}"`), the repeat while `DELETING` (:296 `"DELETING",`), the settle to `DELETED` (:257 `"DELETED"`), and the repeat of a delete of a `DELETED` host (:315-327, `"the delete of a DELETED host: expected HTTP 200"` and `"a delete of a DELETED host must not move modifiedAt"`). `tests/all/connector_deletion.rs` is the connector counterpart already running through `is_live`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/delete_environment_connector.rs and read lines 266-276: the "already going away" branch is `!connector.is_live()`, with a comment stating that asking the state module's predicate is what keeps "every reader of a connector on ONE definition of the line".
2. Open src/state.rs:950-952 and confirm that predicate is `self.state != CONNECTOR_DELETING && self.state != CONNECTOR_DELETED` — the rule stated once, on the record.
3. Open src/ops/delete_environment_host.rs:256-259 and confirm the equivalent branch for a host is written out in the handler as `host.state == crate::state::HOST_DELETING || host.state == crate::state::HOST_DELETED`, with no predicate on `StoredHost` behind it.
4. Grep the crate for the host lifecycle readings: `rg 'HOST_DELETING|HOST_DELETED|is_finished\(\)|is_live\(\)' services/service-com-amazonaws-evs-amazonelasticvmwareservice/src`. `StoredHost` offers only `is_finished()` (src/state.rs:2954, DELETED alone, used at :1439 and :2295); delete_environment_host.rs:259 is the single remaining open-coded child-record lifecycle comparison in a handler.
5. Confirm the convention this departs from is the crate's own: the FIXED issue 20261121T094725Z-evs-deleteenvironmentconnector-maintainability closed the identical gap for the connector delete.
6. Confirm a fix is behaviour-preserving: add `StoredHost::is_live()` (`state != HOST_DELETING && state != HOST_DELETED`) beside `StoredHost::is_finished`, have the handler call `!host.is_live()`, and re-run `tests/all/host_deletion.rs`, `tests/all/deleted_host_reporting.rs` and `tests/all/hosts.rs` — every assertion holds unchanged.
