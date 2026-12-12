Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__lambda.lambda-data-source-without-datasource-principal-permission-rejected
Issue-Key: cloudwatch__lambda.lambda-data-source-without-datasource-principal-permission-rejected|run#28|AssertionError|assert denied == [(None, "Forbidden", [], [], refusal)], (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 2042387629d0fa47477088a0d1126368f3d1d2c8

# cloudwatch__lambda: GetMetricData labels the Forbidden MetricDataResult of a LAMBDA() connector CloudWatch may not invoke with the query Id, where AWS leaves Label absent

> _Note: this issue was identified against the code base at commit `2042387629d0fa47477088a0d1126368f3d1d2c8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricData

## Description
One net-new root cause.

Cause 1 of 1: when a CloudWatch custom-data-source expression LAMBDA("<fn>", ...) names a Lambda function whose resource policy does NOT let the CloudWatch data-source principal invoke it, GetMetricData correctly synthesises an empty, access-denied MetricDataResult (StatusCode Forbidden, empty Timestamps/Values, the right Messages entry) but additionally fills that result's Label with the submitted query's own Id. AWS leaves Label absent on this result. Failing check: cloudwatch__lambda.lambda-data-source-without-datasource-principal-permission-rejected.

AWS: Smithy (com.amazonaws.cloudwatch#GraniteServiceVersion20100801) — GetMetricData output MetricDataResults: MetricDataResult, whose members are Id (MetricId, @length 1..255, "The short name you specified to represent this metric"), Label (MetricLabel, "The human-readable label associated with the data"), Timestamps, Values, StatusCode (enum Complete | InternalError | PartialData | Forbidden) and Messages (MessageData with Code and Value). Neither Label nor StatusCode is required, and the model states no rule that Label defaults to anything. Recorded behavior only for this branch: for a LAMBDA() query whose target function carries NO resource-policy statement granting lambda:InvokeFunction to Principal lambda.datasource.cloudwatch.amazonaws.com, GetMetricData answers HTTP 200 with exactly one result for that query, carrying NO Label member at all, StatusCode "Forbidden", empty Timestamps and Values, and exactly one Messages entry: Code "Forbidden", Value "Access denied when getting data. Check that the Lambda function exists and it has a policy to authorize your access". That message is entirely fixed text for this error class — it names neither the function nor the query, so it has no variable part. The rule is "the access-denied result carries no Label"; the query Id in any one recording (here "q1") is only the id that run happened to submit, never part of the requirement. Reference: https://docs.aws.amazon.com/AmazonCloudWatch/latest/monitoring/CloudWatch_MultiDataSources-Connect-Custom.html and https://docs.aws.amazon.com/AmazonCloudWatch/latest/monitoring/CloudWatch_MultiDataSources-Custom-Use.html

Emulator: the same call returns that result with Label set to the MetricDataQueries[].Id of the query that produced it. Replay output for the check (tuple shape is (Label, StatusCode, Timestamps, Values, Messages)): expected [(None, 'Forbidden', [], [], [('Forbidden', 'Access denied when getting data. Check that the Lambda function exists and it has a policy to authorize your access')])], got [('q1', 'Forbidden', [], [], [('Forbidden', 'Access denied when getting data. Check that the Lambda function exists and it has a policy to authorize your access')])]. Everything else on the result is right: the status code, the empty series and the message text and code all match, and the check only reaches this assertion after its positive control passes (the GRANTED twin of the same function serves its connector-supplied Label, the on-grid values and the off-grid "data points were dropped" Lambda message), and after GetPolicy on the withheld function correctly answers ResourceNotFoundException "The resource you requested does not exist." So the divergence is isolated to the Label member of the authorization-refused branch.

Why: Label and Id are the two ways a client correlates GetMetricData results back to its submitted queries, and AWS uses the presence of Label to distinguish a result CloudWatch itself refused to fetch (no label, because no data source ever ran and produced one) from a result a connector answered. A client that keys on Label — a dashboard renderer, an alarm evaluator, or code that branches on whether a label was produced — sees a normally-labelled series where AWS gives an unlabelled one, so a permission misconfiguration is rendered and logged as if the connector had answered under the query's name instead of as an unlabelled refusal.

Fix: the GetMetricData handler's custom-data-source (LAMBDA connector) result path — specifically the branch that builds the empty Forbidden MetricDataResult when the target function's resource policy does not authorize the CloudWatch data-source principal. That branch must emit the result with Label unset, not copied from the originating MetricDataQueries entry's Id. Note the interaction with open issue 20261212T140525Z-cloudwatch-lambda-getmetricdata-omits-label-on-the-empty.md: that issue covers the DIFFERENT branch where the connector itself is invoked and answers an {"Error": {...}} payload, and there AWS DOES fill Label with the query Id. It does not cover this check (the report does not list this check as owned by it), and the two must not be collapsed — populating Label from the query Id for every empty result would fix that issue while causing this one.

Traces: cloudwatch__lambda.lambda-data-source-without-datasource-principal-permission-rejected.

## Evidence
Failing check cloudwatch__lambda.lambda-data-source-without-datasource-principal-permission-rejected, verdict mismatch.

Replay output (tuple shape is (Label, StatusCode, Timestamps, Values, Messages)):
  AssertionError: withheld connector: expected one unlabelled Forbidden series, got [('q1', 'Forbidden', [], [], [('Forbidden', 'Access denied when getting data. Check that the Lambda function exists and it has a policy to authorize your access')])]

Expected vs actual, generalised:
  Expected: HTTP 200; MetricDataResults holds exactly one result for the LAMBDA() query whose target function has no lambda.datasource.cloudwatch.amazonaws.com grant; that result has NO Label member, StatusCode "Forbidden", Timestamps == [], Values == [], and Messages == [{Code: "Forbidden", Value: "Access denied when getting data. Check that the Lambda function exists and it has a policy to authorize your access"}] (fixed text, no variable part).
  Actual:   the same result, but Label == the submitted MetricDataQueries[].Id. StatusCode, Timestamps, Values and Messages all match AWS.

Controls that pass in the same check before the assertion, showing the divergence is only the Label of the refused result:
- The granted twin function (same role, same connector source, with AddPermission for Principal lambda.datasource.cloudwatch.amazonaws.com and SourceAccount=<account>) serves (<label>, 'Complete', <on-grid timestamps>, <values>, [('Lambda', 'One or more data points were dropped from the time series returned by the Lambda function as not aligned with request range and period')]).
- lambda GetPolicy on the withheld function answers ResourceNotFoundException "The resource you requested does not exist." — i.e. the emulator agrees there is no grant.
- len(MetricDataResults) == 1 and the result is non-Complete with empty Timestamps/Values, as AWS does.

## Steps to Reproduce
1. Build and boot the emulator, then replay check cloudwatch__lambda.lambda-data-source-without-datasource-principal-permission-rejected.
2. Manually: create an IAM role trusted by lambda.amazonaws.com with arn:aws:iam::aws:policy/service-role/AWSLambdaBasicExecutionRole attached.
3. Create TWO python3.13 Lambda functions from the same connector source — a handler that, for event["EventType"] == "GetMetricData", reads GetMetricDataRequest.StartTime/EndTime/Period and Arguments [label, scale] and returns {"MetricDataResults": [{"StatusCode": "Complete", "Label": label, "Timestamps": [...grid...] + [off-grid], "Values": [...]}]}. Wait for function_active_v2 on both.
4. On ONE function only (the "granted" twin) call lambda AddPermission with StatementId=cloudwatch-data-source, Action=lambda:InvokeFunction, Principal=lambda.datasource.cloudwatch.amazonaws.com, SourceAccount=<account>. Leave the other function ("withheld") with no resource policy.
5. Positive control: cloudwatch GetMetricData with MetricDataQueries=[{Id: "q1", Expression: 'LAMBDA("<granted-fn>", "<label>", 2.5)', Period: 300, ReturnData: true}], StartTime/EndTime spanning 3 x 300 s, ScanBy=TimestampAscending. The connector's series comes back Complete with its own Label and the off-grid point dropped.
6. Repeat the identical GetMetricData call with the SAME query Id "q1" but Expression 'LAMBDA("<withheld-fn>", "<label>", 2.5)'.
7. Inspect MetricDataResults[0]: AWS returns StatusCode "Forbidden", empty Timestamps/Values, Messages [{Code: "Forbidden", Value: "Access denied when getting data. Check that the Lambda function exists and it has a policy to authorize your access"}] and NO Label member. The emulator returns the same result with Label == "q1".
8. (Optional) lambda GetPolicy on the withheld function to confirm there is no policy (ResourceNotFoundException "The resource you requested does not exist."), then AddPermission as in step 4 and re-run step 6: the series must become the normal Complete answer.
