Issue-Source: trace-sweep-divergence
Issue-Trace: monitoring-dashboard-tags-and-not-found-boundary
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: monitoring-dashboard-tags-and-not-found-boundary
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|ListDashboards|2xx->2xx|$.DashboardEntries[*].Size
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 788ed120e5574d7a53fa1d8ea5b49a131478576c

# CloudWatch ListDashboards reports a dashboard Size smaller than the stored dashboard document

> _Note: this issue was identified against the code base at commit `788ed120e5574d7a53fa1d8ea5b49a131478576c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDashboards

## Description
Cause 1 of 1: `DashboardEntry$Size` returned by ListDashboards undercounts the dashboard document the service holds.

AWS: Smithy: `DashboardEntry$Size` targets `com.amazonaws.cloudwatch#Size` (long) and is documented only as "The size of the dashboard, in bytes." The model states no rule for how those bytes are counted, so recorded behavior only: for the dashboard the fixture creates with PutDashboard, the recorded ListDashboards response (HTTP 200) reports `DashboardEntries[0].Size` = 323 for a body whose submitted text plus the single top-level default this emulator fills in is 130 bytes. The recording therefore shows that the document AWS stores for a dashboard — the one Size measures — is materially larger than the request's `DashboardBody` string: AWS stores a normalized dashboard document, not the request text, and Size is the length of that stored document. Hypothesis: the extra bytes are the remaining top-level members and the per-widget `properties` members (position/size, view, stacked, region, period, stat and the like) that the "Dashboard Body Structure and Syntax" reference gives defaults to, which AWS writes into the document when the body omits them. Note the requirement is only the general one: Size is the byte length of the completed/normalized dashboard document AWS persists, not the byte length of the submitted body; 323 and 130 are this one recording's values, not the rule.

Emulator: PutDashboard completes the submitted body with exactly ONE defaulted top-level member — `"periodOverride":"auto"` — and records the length of the resulting string as the dashboard's size; ListDashboards serializes that stored count straight into `DashboardEntry$Size`. Status and every other member of the entry match; only Size diverges (replay: `$.DashboardEntries[0].Size: value_mismatch (expected 323, got 130)`).

Why: a client that reads Size to report a dashboard's storage footprint, to decide whether a dashboard is approaching the dashboard-body size limit, or to detect that a put actually changed a dashboard, reads a number far below what AWS reports for the same dashboard — a dashboard the real service would flag as large looks small, and size-based comparisons between a recorded AWS value and the emulator's never agree.

Fix: the dashboard document builder in this service's state — the single function that constructs the stored document and counts it — and, through it, the Size ListDashboards (and any other dashboard read that reports a size) serializes. The completion step currently defaults only one top-level member; it must build the normalized document AWS persists, so that the byte count follows from that one document rather than from the request string.

Traces: monitoring-dashboard-tags-and-not-found-boundary#task#2 (ListDashboards, status 200 both sides, Size only).

## Evidence
Fixture `monitoring-dashboard-tags-and-not-found-boundary`, step `task#2`, operation ListDashboards, service `monitoring`.

Expected (recorded AWS): HTTP 200, `$.DashboardEntries[0].Size` = 323.
Actual (emulator):       HTTP 200, `$.DashboardEntries[0].Size` = 130.
Replay detail: `$.DashboardEntries[0].Size: value_mismatch (expected 323, got 130)` — no status, error code or other member diverges in this step.

Code the value comes from, for reference:
- services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/src/ops/list_dashboards.rs:211-220 — `size: Some(i64::try_from(stored.document_bytes)...)`.
- services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/src/ops/put_dashboard.rs:254-256 — `document_bytes: crate::state::stored_dashboard_document_bytes(&input.dashboard_body)`.
- services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/src/state/dashboard_document.rs:29 — `DEFAULTED_MEMBERS: &[(&str, &str)] = &[("periodOverride", "\"auto\"")]`, and :43-74, which appends only that member and returns `.len()`.

No open issue covers this: the open monitoring issues concern alarm writes/refusal wording, ValidationException message text, metric data query definitions, composite alarm tag propagation, PutMetricData entity validation, alarm state-reason data, anomaly detector ids and pagination — none touches dashboards or DashboardEntry$Size.

## Steps to Reproduce
1. Replay fixture `monitoring-dashboard-tags-and-not-found-boundary` against the emulator (step `task#2`).
2. Earlier in the fixture, PutDashboard stores a dashboard with a widget-bearing `DashboardBody`.
3. Call ListDashboards (CloudWatch/`monitoring`, Query protocol) with the dashboard's name prefix.
4. Read `DashboardEntries[0].Size` from the 200 response: the emulator returns the byte length of the submitted body plus `"periodOverride":"auto"` (130 in this recording), while AWS returns the byte length of the normalized stored dashboard document (323 in this recording).
