Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__lambda.connector-error-answer-becomes-a-status-coded-series-rejected cloudwatch__lambda.lambda-connector-error-answers-become-forbidden-and-internal-error-series-rejected
Issue-Key: cloudwatch__lambda.connector-error-answer-becomes-a-status-coded-series-rejected|run#15|AssertionError|assert forbidden == want_forbidden, (
Issue-Key: cloudwatch__lambda.lambda-connector-error-answers-become-forbidden-and-internal-error-series-rejected|run#16|AssertionError|assert forbidden == want_forbidden, (
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 83d83e5074944ffc6f61e4e3d70730b54c3d16b7

# cloudwatch__lambda: GetMetricData omits Label on the empty MetricDataResult a LAMBDA() connector's Error answer produces

> _Note: this issue was identified against the code base at commit `83d83e5074944ffc6f61e4e3d70730b54c3d16b7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricData

## Description
Cause 1 of 1: when a CloudWatch custom-data-source connector invoked through a `LAMBDA("<fn>", ...)` expression answers with an `Error` payload (`{"Error": {"Code": ..., "Value": ...}}`), GetMetricData correctly synthesises the empty, status-coded MetricDataResult but leaves its `Label` member absent.

AWS: Smithy (com.amazonaws.cloudwatch) — GetMetricData output `MetricDataResults: MetricDataResult`, whose members are `Id` (MetricId, @length 1-255, "The short name you specified to represent this metric"), `Label` (MetricLabel, "The human-readable label associated with the data"), `Timestamps`, `Values`, `StatusCode` (enum incl. `InternalError`, documented as "indicates that an error occurred") and `Messages`. The model does not state what Label holds for a connector error answer; recorded behavior only: for an `Error` answer there is no connector-supplied label, and AWS fills `Label` with the query's own `Id` from the request's MetricDataQueries entry — the result for query Id `src` comes back labelled `src`, the result for query Id `c1` comes back labelled `c1`. The fixed part of this rule is "Label equals the MetricDataQueries[].Id of the query that produced the result"; `src`/`c1` are just the ids the two recordings happened to use. StatusCode and Messages on the same result are already right: `Forbidden` for connector code `Forbidden`, `InternalError` for any other non-`Validation` code, with both the connector's own `(Code, Value)` message and `("Lambda", "The Lambda function returned StatusCode '<StatusCode>'")`. Reference: https://docs.aws.amazon.com/AmazonCloudWatch/latest/monitoring/CloudWatch_MultiDataSources-Connect-Custom.html

Emulator: the same result comes back with `Label` missing (botocore reports `None`). Replay output, check `connector-error-answer-becomes-a-status-coded-series-rejected`: expected `[('src', 'Forbidden', [], [], [('Forbidden', 'upstream denied the read'), ('Lambda', "The Lambda function returned StatusCode 'Forbidden'")])]`, got `[(None, 'Forbidden', ...same StatusCode, empty Timestamps/Values and same Messages...)]`. Check `lambda-connector-error-answers-become-forbidden-and-internal-error-series-rejected`: expected `[('c1', 'Forbidden', [], [], [...])]`, got `[(None, 'Forbidden', [], [], [...])]`. The success path is unaffected — the data answer's connector-supplied Label is served correctly, so only the error-answer branch of the result builder drops the label.

Why: a client correlating GetMetricData results back to the queries it submitted keys on Label (and on Id) per result. With Label absent on exactly the results that failed, a caller cannot tell which of several LAMBDA() queries in one batch produced the Forbidden/InternalError series; dashboards and alarm-evaluation code that render or match on the label render an unlabelled/blank series, and code that does `result['Label']` raises a KeyError instead of seeing the query id.

Fix: the GetMetricData handler's custom-data-source (LAMBDA connector) result path — the branch that turns a connector `Error` answer into an empty status-coded MetricDataResult must populate `Label` from the originating MetricDataQueries entry's `Id`, the same way the data-answer branch populates it from the connector's returned Label.

Traces: cloudwatch__lambda.connector-error-answer-becomes-a-status-coded-series-rejected (Forbidden answer under query Id `src`), cloudwatch__lambda.lambda-connector-error-answers-become-forbidden-and-internal-error-series-rejected (Forbidden answer under query Id `c1`). Neither is covered by an existing open issue; the nearby open cloudwatch issues (20261209T104849Z-cloudwatch-5-net-new-causes-deletealarms-log-alarm.md, which covers a GetMetricData Lambda-source past-time-limit internal error, and 20261206T173848Z-cloudwatch-describealarms-...) concern other operations/branches.

## Evidence
Check cloudwatch__lambda.connector-error-answer-becomes-a-status-coded-series-rejected (mismatch):
  AssertionError: Forbidden answer: expected [('src', 'Forbidden', [], [], [('Forbidden', 'upstream denied the read'), ('Lambda', "The Lambda function returned StatusCode 'Forbidden'")])], got [(None, 'Forbidden', [], [], [('Forbidden', 'upstream denied the read'), ('Lambda', "The Lambda function returned StatusCode 'Forbidden'")])]
  (tuple shape is (Label, StatusCode, Timestamps, Values, Messages); the query was MetricDataQueries=[{Id: 'src', Expression: 'LAMBDA("<fn>", "Forbidden", "upstream denied the read")', Period: 60}].)

Check cloudwatch__lambda.lambda-connector-error-answers-become-forbidden-and-internal-error-series-rejected (mismatch):
  AssertionError: Forbidden error: expected ([('c1', 'Forbidden', [], [], [('Forbidden', 'connector refuses this caller'), ('Lambda', "The Lambda function returned StatusCode 'Forbidden'")])], None), got ([(None, 'Forbidden', [], [], [('Forbidden', 'connector refuses this caller'), ('Lambda', "The Lambda function returned StatusCode 'Forbidden'")])], None)
  (query Id was 'c1'.)

Expected vs actual, generalised:
  Expected: MetricDataResult.Label == the submitted MetricDataQueries[].Id for the empty error result (HTTP 200; StatusCode Forbidden for connector code Forbidden, InternalError for any other non-Validation code).
  Actual:   MetricDataResult.Label absent/null; StatusCode, Timestamps, Values and Messages all match AWS.

Both checks reach the assertion only after their positive control passes (the connector's data answer is served with the connector-supplied Label and the full 4-slot series), so the divergence is isolated to the Error-answer branch.

## Steps to Reproduce
1. Create an IAM role trusted by lambda.amazonaws.com with AWSLambdaBasicExecutionRole attached.
2. Create a python3.13 Lambda function whose handler returns {"Error": {"Code": "Forbidden", "Value": "<any text>"}} when its first GetMetricDataRequest.Arguments element selects the error mode, and a normal {"MetricDataResults": [...]} otherwise. Wait for function_active_v2.
3. lambda:AddPermission on the function: Action=lambda:InvokeFunction, Principal=lambda.datasource.cloudwatch.amazonaws.com, SourceAccount=<account>.
4. Confirm the positive control: cloudwatch:GetMetricData with MetricDataQueries=[{Id: "c1", Period: 60, ReturnData: true, Expression: 'LAMBDA("<fn>", "data", "<tag>")'}] over a 4x60s window returns the connector's series with its Label.
5. Call GetMetricData again with the same query Id but Expression 'LAMBDA("<fn>", "forbidden", "<tag>")'.
6. Inspect MetricDataResults[0]: AWS returns Label == "c1" (the query Id) with StatusCode "Forbidden", empty Timestamps/Values and the two Messages. The emulator returns the same result with Label absent.
7. Repeat with an error code other than Forbidden/Validation (e.g. "UpstreamUnreachable"): same divergence on the StatusCode "InternalError" result.
