Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control__logs.online-evaluation-config-absent-source-log-group-rejected bedrock-agentcore-control__logs.online-evaluation-config-reserved-result-log-group-rejected
Issue-Key: bedrock-agentcore-control__logs.online-evaluation-config-absent-source-log-group-rejected|run#36|AssertionError|assert got == ("ValidationException", "One or more specified log groups do not exist"), (
Issue-Key: bedrock-agentcore-control__logs.online-evaluation-config-reserved-result-log-group-rejected|_refusal#25|AssertionError|raise AssertionError(f"the call was accepted: {sorted(got)!r}")
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# bedrock-agentcore-control__logs: CreateOnlineEvaluationConfig performs no log-group validation — an absent source group and a reserved-namespace output group are both accepted with 202

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateOnlineEvaluationConfig

## Description
CreateOnlineEvaluationConfig accepts configurations AWS refuses, in two distinct validations.

Cause 1 of 2: a dataSourceConfig.cloudWatchLogs source log group that does not exist is accepted.
AWS: recorded behavior only (the member is modelled as a plain string list, so the rule is not in the Smithy model) — AWS resolves every named source log group and refuses the create with HTTP 400 ValidationException and the message `One or more specified log groups do not exist`; no config is listed under the requested name and the named group is not created.
Emulator: the call is answered 202 with a full config body (onlineEvaluationConfigArn/Id, status CREATING, executionStatus DISABLED) for a source log group that was never created.
Why: a client that mistypes or races a log group gets a config that will never evaluate anything instead of an immediate, actionable 400; the error path a client codes against (catch ValidationException, create the group, retry) is never taken.
Fix: CreateOnlineEvaluationConfig's request validation in the bedrock-agentcore-control handler — resolve every dataSourceConfig.cloudWatchLogs.logGroupNames entry against CloudWatch Logs state before accepting, and refuse with ValidationException/`One or more specified log groups do not exist`.
Traces: bedrock-agentcore-control__logs.online-evaluation-config-absent-source-log-group-rejected

Cause 2 of 2: an outputConfig.cloudWatchConfig.logGroupName under the service-reserved evaluations namespace is accepted.
AWS: recorded behavior only — an output log group under `/aws/bedrock-agentcore/evaluations/` is service-reserved; the create is refused with HTTP 400 ValidationException and the message `outputConfig.cloudWatchConfig.logGroupName must not be under the service-reserved namespace '/aws/bedrock-agentcore/evaluations/'.` (fixed text; the quoted prefix is the fixed reserved namespace). No config is listed and the reserved group is not created.
Emulator: the call is accepted and returns a config body (keys ResponseMetadata, createdAt, executionStatus, onlineEvaluationConfigArn, onlineEvaluationConfigId, outputConfig, status).
Why: a client can plant its own evaluation output inside the namespace the service owns; the config is created where AWS guarantees it cannot be, and the refusal a client's error handling depends on never happens.
Fix: the same request-validation path — reject an output logGroupName whose name begins with the reserved evaluations prefix.
Traces: bedrock-agentcore-control__logs.online-evaluation-config-reserved-result-log-group-rejected

## Evidence
Cause 1 — bedrock-agentcore-control__logs.online-evaluation-config-absent-source-log-group-rejected:
  assert got == ("ValidationException", "One or more specified log groups do not exist")
  AssertionError: a source log group that does not exist was answered ('ok', {'ResponseMetadata': {'HTTPStatusCode': 202, ...}, 'onlineEvaluationConfigArn': 'arn:aws:bedrock-agentcore:<region>:<account>:online-evaluation-config/<name>', 'status': 'CREATING', 'executionStatus': 'DISABLED', ...})
  Expected: HTTP 400 ValidationException 'One or more specified log groups do not exist'.

Cause 2 — bedrock-agentcore-control__logs.online-evaluation-config-reserved-result-log-group-rejected:
  got = _refusal(lambda: create(reserved))  ->  AssertionError: the call was accepted: ['ResponseMetadata', 'createdAt', 'executionStatus', 'onlineEvaluationConfigArn', 'onlineEvaluationConfigId', 'outputConfig', 'status']
  Expected: ('ValidationException', "outputConfig.cloudWatchConfig.logGroupName must not be under the service-reserved namespace '/aws/bedrock-agentcore/evaluations/'.")

## Steps to Reproduce
1. CreateOnlineEvaluationConfig with dataSourceConfig.cloudWatchLogs.logGroupNames naming a log group that was never created (everything else valid) — the emulator answers 202 with a CREATING config instead of ValidationException.
2. CreateOnlineEvaluationConfig with outputConfig.cloudWatchConfig.logGroupName = '/aws/bedrock-agentcore/evaluations/<anything>' — the emulator accepts it instead of refusing with the service-reserved-namespace ValidationException.
