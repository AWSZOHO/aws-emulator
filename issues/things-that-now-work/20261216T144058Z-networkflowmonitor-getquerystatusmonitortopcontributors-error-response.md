Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 0bb11821677d36ad01fdea1872d3af33735e4a59

# The query-owner census in state.rs claims every GetQueryStatus*/StopQuery* of the top-contributors families refuses an unresolvable owner with 400, while four of those handlers deliberately resolve no owner at all

_Filed: 2026-12-16T14:40:58Z_
_Operation: GetQueryStatusMonitorTopContributors | Class: error-response_

> _Note: this issue was identified against the code base at commit `0bb11821677d36ad01fdea1872d3af33735e4a59`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::query_owner_missing` carries the crate's statement of WHICH query-interface operations resolve the query's owner before anything else, and what they answer when that owner is not in the store. The census it states spans four operation families (`StartQuery*`, `GetQueryStatus*`, `GetQueryResults*`, `StopQuery*`) of the top-contributors planes and asserts that every one of them refuses an unresolvable owner with `ValidationException` (400) "including the ones whose model declares no `ResourceNotFoundException` at all".

Four of the twelve handlers that census claims to span do the exact opposite, and say so in their own comments:

* `GetQueryStatusMonitorTopContributors` resolves neither the monitor nor the query id and answers 200 with `status: SUCCEEDED` for a `monitorName` the store holds no monitor under.
* `StopQueryMonitorTopContributors`, `StopQueryWorkloadInsightsTopContributors` and `StopQueryWorkloadInsightsTopContributorsData` resolve no owner either and answer the modelled empty 200 whatever the owner identifier is.

The two sibling status readers of the SAME shape (`GetQueryStatusWorkloadInsightsTopContributors` / `...Data`, likewise `status`-@required with no `ResourceNotFoundException`) DO run the gate and call `query_owner_missing`, so the census cannot be read as describing them all. The defect is the false census, not the handler behaviour: the behaviour of the four handlers is pinned by fixed issues 20261127T093619Z-networkflowmonitor-stop-query-and-status-query-calls-are and 20261128T005410Z-networkflowmonitor-query-interface-owner-gate-also-diverges-on, both of which removed exactly the owner gate the doc still prescribes. A reader or fixer following the doc in `state.rs` would reinstate that gate and reopen both fixed issues. The doc has to name the operations that actually run the gate.

## Evidence

The census, services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state.rs:1989-1996:
```
/// Resolving that owner is the first thing every `StartQuery*` / `GetQueryStatus*` /
/// `GetQueryResults*` / `StopQuery*` of the top-contributors families does, before
/// any `queryId` is looked at: an identifier that resolves to no owner is therefore a
/// fault in what the CALLER supplied — not an authorization decision about a
/// principal, and not the absence of the resource the call addresses — so it is
/// refused with the `ValidationException` (HTTP 400) every one of those operations
/// models, including the ones whose model declares no `ResourceNotFoundException` at
/// all.
```

The handler under it that does the opposite, src/ops/get_query_status_monitor_top_contributors.rs:181-189:
```
        // Neither the monitor nor the query id gates this read: the operation models
        // no `ResourceNotFoundException` and its `status` is `@required`, so an
        // identifier the store cannot resolve is reported as the terminal status of
        // work nobody is running rather than as a refusal.
        let status = state.reported_query_status(
            crate::state::QueryKind::MonitorTopContributors,
            &input.monitor_name,
            &input.query_id,
        );
```
and the state helper it reads through, src/state.rs:1403-1411: `self.query(kind, owner, query_id).map_or(QueryStatus::Succeeded, |query| query.status)`.

The three stops the same census claims, src/ops/stop_query_monitor_top_contributors.rs:185-190:
```
        // Nothing here resolves the monitor or the query id: this operation models
        // no `ResourceNotFoundException`, its output shape is EMPTY, and the stop
        // asks only that the query not go on running — ...
```
(verbatim counterparts at src/ops/stop_query_workload_insights_top_contributors.rs:199-205 and src/ops/stop_query_workload_insights_top_contributors_data.rs:199-205), and the state helper src/state.rs:1417-1423: "These stops have an EMPTY output shape and model no `ResourceNotFoundException`, so they have neither an absence to report nor anything of their own to answer with".

The siblings that DO run the gate, src/ops/get_query_status_workload_insights_top_contributors.rs:205-212:
```
        if !state.scopes.contains_key(&input.scope_id) {
            return Err(
                GetQueryStatusWorkloadInsightsTopContributorsErrorModeled::ValidationException(
                    crate::state::query_owner_missing(crate::state::SCOPE_RESOURCE),
                )
                .into(),
            );
        }
```

Test coverage of the behaviour the census contradicts: tests/all/wire_status_and_error_classes.rs:41-45 states the opposite census correctly — "The query operations that RESOLVE no reference at all are outside this rule and are pinned by `query_lifecycle.rs` instead: the three top-contributors `StopQuery*`, whose output shape is empty, and `GetQueryStatusMonitorTopContributors`, which has a `@required` status to report and so nothing to refuse with." Two censuses in one crate, one of them false.

## Steps to Reproduce

1. Read services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state.rs:1989-1996 and list the operations the census names: every StartQuery*, GetQueryStatus*, GetQueryResults* and StopQuery* of the top-contributors families.
2. Open src/ops/get_query_status_monitor_top_contributors.rs and confirm the handler contains no `state.monitors.contains_key` check and no `query_owner_missing` call — it answers 200 with the status from `reported_query_status`.
3. Open the three src/ops/stop_query_*top_contributors*.rs handlers and confirm none of them resolves its owner either; each answers the modelled empty 200.
4. Grep the crate for `query_owner_missing`: the call sites are StartQuery* (3), GetQueryResults* (2 of the top-contributors families) and GetQueryStatusWorkloadInsights* (2) — four of the twelve operations the census claims never call it.
5. Compare with tests/all/wire_status_and_error_classes.rs:41-45, which states the correct, narrower census for the same four handlers.
