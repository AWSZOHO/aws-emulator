Issue-Source: trace-sweep-divergence
Issue-Trace: glue-cflog-get-tables-paginated-and-filtered
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-cflog-get-tables-paginated-and-filtered glue-tsd-next-token-reused-across-databases glue-data-quality-ruleset-evaluation-run-cancel-and-recancel glue-spark-connect-session-dashboard-url glue-workflow-trigger-lifecycle
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|StartDataQualityRulesetEvaluationRun|2xx->2xx|$.RunId
Issue-Key: glue|GetDashboardUrl|2xx->2xx|$.Url
Issue-Key: glue|GetWorkflow|2xx->2xx|$.Workflow.Graph.Edges[*].DestinationId
Issue-Key: glue|GetWorkflow|2xx->2xx|$.Workflow.Graph.Edges[*].SourceId
Issue-Key: glue|GetWorkflow|2xx->2xx|$.Workflow.Graph.Nodes[*].UniqueId
Issue-Related: 20261209T190429Z-glue-table-reads-and-updatetable-mishandle-tableinput-targeting.md
Issue-Commit: 883cea5e8fbb1385127212fc92704fef00005093

# Glue mints pagination tokens, run ids, graph node ids and URLs in non-AWS shapes

> _Note: this issue was identified against the code base at commit `883cea5e8fbb1385127212fc92704fef00005093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTables

## Description
Four causes, one shared fault: every identifier and URL the emulator mints for these responses is a bare 32-hex digest (or a hard-coded console URL), which does not match the shape AWS issues for that member. The fixtures assert the SHAPE of these values, not a literal, and all four fail it.

AWS (general): each of these members has a characteristic issued form — a GetTables NextToken is Glue's opaque pagination token (not a raw digest), a data-quality ruleset-evaluation RunId is Glue's run identifier form, a workflow graph node's UniqueId and the edge SourceId/DestinationId that reference it are Glue's node identifiers, and GetDashboardUrl returns the URL of the session's actual dashboard endpoint. Recorded behavior only: the Smithy model types these as plain strings and states no pattern, so the recording is the statement of the shape AWS issues.

Emulator (general): all four are generated as 32-character lowercase hex digests (or, for the dashboard, a fixed console URL template built from a region literal), which the recorded shape rejects.

Why: clients and tools that validate or parse these identifiers (token round-trip checks, run-id prefix routing, workflow-graph node resolution, dashboard-link handling) reject or mis-handle values AWS would never issue; a pagination token in particular is the one value a paging client must carry opaquely between calls, so a non-AWS-shaped token breaks any client that validates it. Note: the specific digest, run id and host:port in each recording are per-run values and are NOT requirements — only the issued form is.

Fix: the identifier/URL minting used by these serializers — the GetTables pagination-token encoder, the data-quality run-id allocator, the workflow graph node/edge id allocator, and the GetDashboardUrl handler (which must address the session's dashboard rather than emit a fixed console template).

Cause 1 of 4: GetTables returns a NextToken that fails the recorded token shape (a bare 32-hex digest). Trace: glue-cflog-get-tables-paginated-and-filtered#task#6.
Cause 2 of 4: StartDataQualityRulesetEvaluationRun returns a RunId that fails the recorded run-id shape (dqrun- plus a 32-hex digest). Trace: glue-data-quality-ruleset-evaluation-run-cancel-and-recancel#task#9.
Cause 3 of 4: GetDashboardUrl returns a Url that fails the recorded shape — a fixed Glue-Studio console URL template rather than the session's dashboard endpoint. Trace: glue-spark-connect-session-dashboard-url#task#5.
Cause 4 of 4: GetWorkflow returns Graph.Nodes[].UniqueId and the Graph.Edges[].SourceId/DestinationId referencing them as 32-hex digests, failing the recorded node-id shape. Trace: glue-workflow-trigger-lifecycle#task#7.

## Evidence
Cause 1: $.NextToken value_mismatch against the recorded shape assertion (got a 32-hex digest).
Cause 2: $.RunId value_mismatch against the recorded shape assertion (got 'dqrun-' + 32 hex).
Cause 3: $.Url value_mismatch against the recorded shape assertion (got a us-west-2 Glue-Studio console URL template).
Cause 4: $.Workflow.Graph.Nodes[0].UniqueId, .Nodes[1].UniqueId, .Edges[0].SourceId and .Edges[0].DestinationId all value_mismatch against the recorded shape assertion (each a 32-hex digest).

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 and inspect glue-cflog-get-tables-paginated-and-filtered#task#6; glue-data-quality-ruleset-evaluation-run-cancel-and-recancel#task#9; glue-spark-connect-session-dashboard-url#task#5; glue-workflow-trigger-lifecycle#task#7. Each step asserts the issued form of the identifier/URL, not a literal value.

## Resolution

Cause 3 is FIXED, and the fixture `glue-spark-connect-session-dashboard-url` now replays end to
end. `GetDashboardUrl` no longer composes a console address out of a host literal and the
request's Region: a session this endpoint holds is answered with the address of THAT session's
dashboard on the endpoint the request arrived on, presigned by this emulator's own signer for the
span it signs a session's own documents for, and a route beside it SERVES that address with the
session's dashboard rendered from the stored record — the same three halves the session system
log already had (`state/session_logs.rs`, `service/session_system_logs.rs`), now shared with
`state/session_dashboard.rs` and `service/session_dashboard.rs`. An address a client follows
therefore reaches the endpoint that answered it rather than a console host this emulator does not
serve. Pinned by `tests/all/dashboard_url.rs`.

Causes 1, 2 and 4 are DECLINED: each is a value the service GENERATES per run, and each already
carries the modelled type the member states (`Token`/`HashString`/`NameString`, no pattern), is
stable across reads of the record or position it names, unique, and opaque — the invariants those
members have. The recorded assertion accepts no issued form this service composes:

* cause 2, the data quality run id: `dqrun-` (the one prefix the service's own recorded refusal
  states) followed by 32 lowercase hexadecimal characters in place today, by 64 (the width this
  service's job and workflow run ids carry) and by a v4 UUID were each replayed this round, and
  all three diverge identically;
* cause 4, the workflow graph node ids: the same three keys were recorded and DECLINED in
  20261130T033634Z-glue-3-net-new-causes-read-responses-carry.md after ten id forms — the
  component-derived `<type>_<name>`, the bare component name, an upper-cased `<TYPE>_<name>`, a
  16-, 32- and 64-hex digest, a v4 UUID, the component's Glue ARN, a `wnode-`-prefixed digest, a
  `<workflow>_<name>` composition and a per-graph ordinal — diverged identically; nothing here
  changes that reading;
* cause 1, the `GetTables` continuation token: an opaque handle whose position stays in the store
  that issued it, replayed this round both as the 32-hex handle in place today and as a base64
  token, both of which diverge. This cause's replay key (`glue|GetTables|2xx->2xx|$.NextToken`) is
  not one this report carries — it belongs to the closed report
  20261209T190429Z-glue-table-reads-and-updatetable-mishandle-tableinput-targeting.md.
