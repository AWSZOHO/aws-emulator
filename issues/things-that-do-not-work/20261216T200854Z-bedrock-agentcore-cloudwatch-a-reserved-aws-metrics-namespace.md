Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__cloudwatch.batch-evaluation-aws-prefixed-metrics-namespace-rejected bedrock-agentcore__cloudwatch.batch-evaluation-reserved-aws-metrics-namespace-rejected bedrock-agentcore__cloudwatch.batch-evaluation-filter-matching-no-logged-session-publishes-no-metrics bedrock-agentcore__cloudwatch.batch-evaluation-ground-truth-scores-reach-own-metrics-namespace-per-label bedrock-agentcore__cloudwatch.batch-evaluation-session-ids-filter-publishes-metrics-only-for-listed-sessions bedrock-agentcore__cloudwatch.batch-evaluation-time-range-publishes-metrics-only-for-sessions-inside-it
Issue-Key: bedrock-agentcore__cloudwatch.batch-evaluation-aws-prefixed-metrics-namespace-rejected|_rejection#17|AssertionError|raise AssertionError(f"the request was accepted, expected a refusal: {accepted!r}")
Issue-Key: bedrock-agentcore__cloudwatch.batch-evaluation-reserved-aws-metrics-namespace-rejected|_refusal#18|AssertionError|raise AssertionError(f"the request was accepted, starting batch evaluation {accepted!r}")
Issue-Key: bedrock-agentcore__cloudwatch.batch-evaluation-filter-matching-no-logged-session-publishes-no-metrics|_poll#17|AssertionError|raise AssertionError(f"{label} not reached within {limit_s:.0f}s; last result {got!r}")
Issue-Key: bedrock-agentcore__cloudwatch.batch-evaluation-ground-truth-scores-reach-own-metrics-namespace-per-label|_wait_for#23|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last answer {answer!r}")
Issue-Key: bedrock-agentcore__cloudwatch.batch-evaluation-session-ids-filter-publishes-metrics-only-for-listed-sessions|_poll#19|AssertionError|raise AssertionError(f"{label} not reached within {limit_s:.0f}s; last result {got!r}")
Issue-Related: 20261216T200854Z-bedrock-agentcore-7-net-new-batch-evaluation-causes.md
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# bedrock-agentcore__cloudwatch: a reserved AWS/ metrics namespace is accepted and no batch evaluation ever publishes a metric (2 causes)

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBatchEvaluation

## Description
Two independent root causes where batch evaluation meets CloudWatch metrics.

Cause 1 of 2: outputConfig.cloudWatchConfig.metricsNamespace beginning with AWS/ is accepted.
AWS: Smithy — CloudWatchOutputConfig.metricsNamespace documents "This value can't begin with AWS/" (the namespace is reserved for AWS-published metrics); such a request draws ValidationException (400) and starts no job.
Emulator: HTTP 202 with status 'PENDING' and the AWS/-prefixed namespace echoed in outputConfig.
Why: the job is configured to publish into a namespace AWS reserves, so a client's metric destination differs between the emulator and production.
Fix: StartBatchEvaluation's outputConfig.metricsNamespace validation.
Traces: bedrock-agentcore__cloudwatch.batch-evaluation-aws-prefixed-metrics-namespace-rejected, bedrock-agentcore__cloudwatch.batch-evaluation-reserved-aws-metrics-namespace-rejected.

Cause 2 of 2: a started job never reaches a terminal status, so no evaluation metric is ever published.
AWS: recorded behavior only — a batch evaluation reads the configured log groups, scores the matching sessions and publishes its scores to the configured metrics namespace (one datum per label / per listed session, and none for a filter that matches no logged session), then settles in a terminal status.
Emulator: GetBatchEvaluation stays at status 'PENDING' with evaluationResults all zero (totalNumberOfSessions 0) and never reaches a terminal status, so GetMetricData/ListMetrics find nothing to assert on.
Why: every metrics consumer of batch evaluation — dashboards, alarms, the per-label ground-truth namespaces — sees no data at all, and a client polling for completion hangs.
Fix: the batch-evaluation job engine (session discovery and status progression) and its CloudWatch metric publication.
Traces: bedrock-agentcore__cloudwatch.batch-evaluation-filter-matching-no-logged-session-publishes-no-metrics, bedrock-agentcore__cloudwatch.batch-evaluation-ground-truth-scores-reach-own-metrics-namespace-per-label, bedrock-agentcore__cloudwatch.batch-evaluation-session-ids-filter-publishes-metrics-only-for-listed-sessions, bedrock-agentcore__cloudwatch.batch-evaluation-time-range-publishes-metrics-only-for-sessions-inside-it.

## Evidence
Cause 1 — "the request was accepted, expected a refusal: {'HTTPStatusCode': 202, ..., 'status': 'PENDING', 'outputConfig': {'cloudWatchConfig': {..., 'metricsNamespace': 'AWS/<name>'}}}"; "the request was accepted, starting batch evaluation {... 'metricsNamespace': 'AWS/evaluations-...'}".
Cause 2 — "the batch evaluation to reach a terminal status did not happen; last answer {... 'status': 'PENDING', 'evaluationResults': {'numberOfSessionsCompleted': 0, 'numberOfSessionsInProgress': 0, 'numberOfSessionsFailed': 0, 'totalNumberOfSessions': 0, 'numberOfSessionsIgnored': 0}}".

## Steps to Reproduce
1. StartBatchEvaluation with outputConfig.cloudWatchConfig.metricsNamespace='AWS/<name>' (cause 1).
2. Write agent session spans to a log group, StartBatchEvaluation over it with a sessionIds or timeRange filter, poll GetBatchEvaluation for a terminal status, then read the configured metrics namespace (cause 2).
