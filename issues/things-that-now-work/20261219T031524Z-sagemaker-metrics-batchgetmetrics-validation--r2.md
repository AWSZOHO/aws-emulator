Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.sagemakermetrics#SageMakerMetricsService
Issue-Commit: 37045f7d673de6811d35b608f1e1c3922e4a583d

# MetricQuery.MetricName's modelled @length/@pattern is taken off the boundary for BatchGetMetrics and then judged by nobody

_Filed: 2026-12-19T03:15:24Z_
_Operation: BatchGetMetrics | Class: validation_

> _Note: this issue was identified against the code base at commit `37045f7d673de6811d35b608f1e1c3922e4a583d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`MetricQuery.MetricName` is excluded from the framework's boundary constraint walk by `skip_validation`, and the comment that states WHY says the handler judges it per query instead. `crate::ops::batch_get_metrics::evaluate` does not judge it at all: `query.metric_name` is used only as the store lookup key, so a query whose name states a value OUTSIDE the modelled bounds (256+ characters, or any text the `^.+$` find does not admit, e.g. a name carrying a newline) is answered `Status: "Complete"` with two empty lists — indistinguishable from a well-formed query that matched nothing — instead of the per-query `ValidationError` the crate reports for exactly the same member's same constraints on the write side.

The result is that this member's modelled constraints are enforced in NO layer for BatchGetMetrics: the boundary was told the handler owns them, the handler ignores them, and the sibling handler `BatchPutMetrics` applies them with its own `admitted_by(&raw.metric_name, METRIC_NAME_MAX_LENGTH, METRIC_NAME_PATTERN)` helper and reports `VALIDATION_ERROR` at the point's index. One of the two sides is wrong; the code is the side that skips a check the crate already has a helper and constants for.

Note for whoever fixes it: a name that states NO value (empty or blank) must stay `Complete`/empty — the crate reads blank text as an unset member everywhere (`src/service/member_text.rs:8-14`), a rule a fixed issue established. What is unjudged here is a name that DOES state a value and lies outside `MetricName`'s modelled bounds.

## Evidence

THE CLAIM — services/service-com-amazonaws-sagemakermetrics-sagemakermetricsservice/src/ops/types/batch_get_metrics_types.rs:40-46:
```
// `skip_validation` names every constrained member of a query: `MetricName`'s
// `@length 1..255`/`@pattern`, the three enumerated members' value sets and
// `ResourceArn`'s `@pattern`. A query's fate is reported positionally inside a 200
// response, so none of them may refuse the whole call from the boundary;
// `crate::ops::batch_get_metrics::evaluate` judges them per query, ...
```
and the attribute under it, batch_get_metrics_types.rs:47-50: `skip_validation = ["MetricName", "ResourceArn", "MetricStat", "Period", "XAxisType"]`.

THE CODE — src/ops/batch_get_metrics.rs:509-551, `evaluate`: the enumerated members are judged (`Statistic::parse`/`Grouping::parse`/`Axis::parse`) and `ResourceArn` is judged by the handler, but the ONLY use of the name is the lookup at line 551:
```
    for datum in state.series(trial_component, &query.metric_name) {
```
(`grep -n 'metric_name' src/ops/batch_get_metrics.rs` reports exactly one hit, line 551 — no length and no pattern check in the file.)

THE SIBLING THAT DOES JUDGE IT — src/ops/batch_put_metrics.rs:141/146 and 252-255:
```
pub const METRIC_NAME_PATTERN: &str = "^.+$";
pub const METRIC_NAME_MAX_LENGTH: usize = 255;
...
fn fails_modelled_validation(raw: &RawMetricData) -> bool {
    !admitted_by(&raw.metric_name, METRIC_NAME_MAX_LENGTH, METRIC_NAME_PATTERN)
        || raw.step.is_some_and(|step| step < MIN_STEP)
}
```
reported at src/ops/batch_put_metrics.rs:336-339 as `errors.push(failure(CODE_VALIDATION_ERROR, index));`.

SECOND CRATE STATEMENT OF THE SAME RULE — src/service.rs:178-181: "the modelled constraints of both its operations are judged by their handlers (`skip_validation` in `crate::ops::types`) — per item for what a batch's items carry".

TEST COVERAGE (nothing pins the current answer for an out-of-bounds query name): tests/all/resource_arn_refusal.rs:439-453 sends `"MetricName": ""` and asserts only status 200 plus the presence of `MetricQueryResults` (lines 508-530) — it asserts no `Status`; tests/all/metric_name_as_sent.rs:302-317 and tests/all/modelled_input_constraints.rs:532-549 never issue a BatchGetMetrics query with the over-length name they refuse on the put side, so only within-bounds names are ever read back.

## Steps to Reproduce

1. PUT /BatchPutMetrics with `{"TrialComponentName":"tc-1","MetricData":[{"MetricName":"loss","Timestamp":1700000000,"Step":0,"Value":1.0}]}` — served 200 with an empty `Errors` list.
2. PUT the same body but with `"MetricName"` set to 256 'm' characters — the point is reported at its own index with `Code: "VALIDATION_ERROR"` (src/ops/batch_put_metrics.rs:336-339), i.e. the write side holds that member to `@length 1..255`.
3. POST /BatchGetMetrics with `{"MetricQueries":[{"MetricName":"<the same 256 'm' characters>","ResourceArn":"arn:aws:sagemaker:us-east-1:123456789012:experiment-trial-component/tc-1","MetricStat":"Last","Period":"IterationNumber","XAxisType":"IterationNumber"}]}`.
4. Observe HTTP 200 with `MetricQueryResults[0] = {"Status":"Complete","XAxisValues":[],"MetricValues":[]}` — the query carrying a name outside the modelled bounds is answered as a successful empty selection, not as the `ValidationError` the quoted `skip_validation` note says `evaluate` judges it for.
5. Read src/ops/types/batch_get_metrics_types.rs:40-50 beside src/ops/batch_get_metrics.rs:509-551: the boundary skip is justified by a per-query judgement of `MetricName` that the handler never performs.
