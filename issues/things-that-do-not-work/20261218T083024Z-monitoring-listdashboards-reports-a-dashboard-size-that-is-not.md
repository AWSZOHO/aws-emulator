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
Issue-Commit: 712a3f38ae99d556d40c071c6e89224a5f30d287

# ListDashboards reports a dashboard Size that is not the body byte length

> _Note: this issue was identified against the code base at commit `712a3f38ae99d556d40c071c6e89224a5f30d287`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDashboards

## Description
1 cause.

Cause 1 of 1: ListDashboards after a PutDashboard reports DashboardEntry.Size far smaller than the size of the dashboard body that was stored. AWS: 200 with DashboardEntry.Size equal to the size, in bytes, of the dashboard body as stored — Smithy: DashboardEntry.Size is a long documented as 'The size of the dashboard, in bytes.' For the recorded dashboard the body stored by PutDashboard is 323 bytes and AWS reports Size 323; the number is not a constant but a function of the submitted DashboardBody, so the requirement is Size == byte length of the body that GetDashboard would return. Emulator: 200 with Size 130 for the same body. Hypothesis: the emulator measures a re-serialized or compacted form of the body (whitespace stripped, or only a subset of the body's members retained) rather than the stored bytes. Why: console and tooling that budget against the 100 KB dashboard-body limit, or that detect drift by comparing Size before fetching, read a size that disagrees with the body they then fetch — a dashboard near the limit looks small and an unchanged dashboard looks changed. Fix: the ListDashboards handler / dashboard state — report the byte length of the dashboard body exactly as persisted by PutDashboard rather than recomputing it from a normalized document. Traces: monitoring-dashboard-tags-and-not-found-boundary#task#2.

## Evidence
Replay (simparity-wire-aws-v1), 1 cluster, status 200 -> 200.
1. ListDashboards, monitoring-dashboard-tags-and-not-found-boundary#task#2: $.DashboardEntries[0].Size value_mismatch — expected 323, got 130. The other DashboardEntry members (DashboardName, DashboardArn, LastModified) matched, so only the size computation diverges. 323 and 130 are this fixture's body; the requirement is the byte length of the stored body, whatever that body is.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. PutDashboard with the fixture's dashboard body (monitoring-dashboard-tags-and-not-found-boundary), then call ListDashboards (task#2).
3. Compare $.DashboardEntries[0].Size against the byte length of the body returned by GetDashboard for that dashboard — observe 130 reported for a 323-byte body.
