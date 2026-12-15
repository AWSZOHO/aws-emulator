Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codeguruprofiler.batch-get-frame-metric-data-mixed-batch-answers-every-entry-in-order
Issue-Shape-Id: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Key: codeguruprofiler.batch-get-frame-metric-data-mixed-batch-answers-every-entry-in-order|run#19|AssertionError|assert len(steps) == 5 and gaps == {300.0}, (
Issue-Finder-Service: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Trace-Services: com.amazonaws.codeguruprofiler#CodeGuruProfiler
Issue-Commit: b19f83f365394b0707732ccb779dab0a1cd4fcd2

# BatchGetFrameMetricData drops the final time step: endTimes excludes the instant at the requested period's end

> _Note: this issue was identified against the code base at commit `b19f83f365394b0707732ccb779dab0a1cd4fcd2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetFrameMetricData

## Description
Cause 1 of 1: the BatchGetFrameMetricData time-step series is one instant short, because the emulator treats the requested period as half-open and refuses to open a step for the aggregation window that begins exactly at the period's end instant. Failing check: codeguruprofiler.batch-get-frame-metric-data-mixed-batch-answers-every-entry-in-order.

AWS: Smithy model services/service-com-amazonaws-codeguruprofiler-codeguruprofiler — BatchGetFrameMetricData (POST /profilingGroups/{profilingGroupName}/frames/-/metrics, 200) returns required members endTimes (ListOfTimestamps), resolution (AggregationPeriod), unprocessedEndTimes and frameMetricData. The model documents endTimes only as "List of instances, or time steps, in the time series" that are one resolution apart, so the exact boundary rule is recorded behavior only: with targetResolution PT5M and a period spanning 20 minutes whose start and end are both aligned to the 5-minute UTC aggregation grid, real AWS returns FIVE instants 300 s apart — the instant the period starts on, each intermediate 5-minute boundary, and the instant the period ENDS on. In general, for a period aligned to the reported resolution, AWS returns (endTime - startTime) / resolution + 1 instants, i.e. both boundary instants are present.

Emulator: for the same request it returns FOUR instants — the period's start instant through the last window that closes at or before the period's end — and omits the instant equal to endTime. Observed series for a 20-minute aligned range at PT5M: ['2026-12-15 11:10:00+00:00', '2026-12-15 11:15:00+00:00', '2026-12-15 11:20:00+00:00', '2026-12-15 11:25:00+00:00'] for a request whose startTime was 11:10:00Z and endTime 11:30:00Z; the 11:30:00Z step is missing. The rule is deliberate and documented in the handler's own prose ("a window is a step when it CLOSES at or before the period's end", "four steps 300 seconds apart for a twenty-minute period at the five-minute resolution"), so it is a wrong rule rather than an off-by-one slip in a loop bound. unprocessedEndTimes, resolution, request ordering of frameMetricData and the per-step values all matched; only the length and the last element of the series diverge.

Why: a client reads the time series positionally — endTimes[i] labels frameMetricData[*].values[i]. A series one instant shorter than AWS's silently discards the newest bucket of every requested frame metric, so a dashboard or alarm that reads the last point of a window gets the second-to-last point instead, and any client that pre-sizes a buffer from (endTime-startTime)/resolution+1, or that asserts the series covers its requested endTime, disagrees with the emulator for every aligned range. Because the drop is at the recent end of the series it is exactly the bucket a polling client cares about.

Fix: the time-step enumeration in the BatchGetFrameMetricData handler — `time_steps()`, which must keep stepping while the window START is at or before the period's end instead of stopping at the last window that closes at or before it, so an aligned period yields its length over the resolution plus one instant (the start instant and the end instant both reported). The per-step value lookup, unprocessed-step reporting and serializer need no change; only the set of steps does.

Traces: codeguruprofiler.batch-get-frame-metric-data-mixed-batch-answers-every-entry-in-order (assertion "expected 5 time steps 300 s apart over a 20-minute range"). Handler and rule: services/service-com-amazonaws-codeguruprofiler-codeguruprofiler/src/ops/batch_get_frame_metric_data.rs lines 324-396 (doc comment lines 329-339; the `if !steps.is_empty() && instant_key(step_end) > end_key { break; }` bound at lines 389-391).

## Evidence
Request: BatchGetFrameMetricData(profilingGroupName=<group>, startTime=<aligned 5-min instant T>, endTime=T+20min, targetResolution="PT5M", frameMetrics=[{frameName: shop.Checkout.handle, type: AggregatedRelativeTotalTime, threadStates:[RUNNABLE]}, {frameName: shop.Inventory.reserve, ... [RUNNABLE]}, {frameName: shop.Checkout.priceCart, ... [WALL_TIME]}]).

Expected (real AWS, HTTP 200): endTimes holds 5 instants 300 s apart — T, T+5m, T+10m, T+15m, T+20m — and each frameMetricData entry carries 5 values.

Actual (emulator, HTTP 200): endTimes holds 4 instants — T, T+5m, T+10m, T+15m — the instant equal to endTime is absent. Replay output:
  AssertionError: expected 5 time steps 300 s apart over a 20-minute range, got ['2026-12-15 11:10:00+00:00', '2026-12-15 11:15:00+00:00', '2026-12-15 11:20:00+00:00', '2026-12-15 11:25:00+00:00']
(The dates/instants above are this run's values; the requirement is the COUNT and boundary rule — both boundary instants present, consecutive instants one resolution apart — not these literal timestamps.)

No error code or status is involved: the call succeeds with 200 in both AWS and the emulator; the divergence is in the length and last element of the required endTimes member.

## Steps to Reproduce
1. CreateProfilingGroup(profilingGroupName=<group>) and ConfigureAgent for it.
2. Compute T = the current epoch truncated to a 5-minute UTC boundary, minus 5 minutes; PostAgentProfile a JSON profile covering [T, T+5m) and wait until GetProfile(period=PT5M) returns the aggregated profile.
3. Call BatchGetFrameMetricData(profilingGroupName=<group>, startTime=T-10min, endTime=T+10min, targetResolution="PT5M", frameMetrics=[...]) — a 20-minute period whose both boundaries sit on the 5-minute grid.
4. Inspect endTimes: the emulator returns 4 instants (T-10m .. T+5m) while AWS returns 5 (T-10m .. T+10m, inclusive of the endTime instant). Each frameMetricData entry likewise carries 4 values instead of 5.
