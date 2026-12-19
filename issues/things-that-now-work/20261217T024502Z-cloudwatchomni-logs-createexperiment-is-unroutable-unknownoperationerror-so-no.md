Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatchomni__logs.completed-run-record-lands-in-its-log-stream-and-outlives-the-run cloudwatchomni__logs.experiment-creation-rejects-a-role-denied-the-log-group-lookup
Issue-Key: cloudwatchomni__logs.experiment-creation-rejects-a-role-denied-the-log-group-lookup|run#13|AssertionError|assert code == "AccessDeniedException", f"the role lacking the lookup was refused with {code!r}"
Issue-Related: 20261217T024502Z-cloudwatchomni-createexperiment-is-not-routed-at-all-plus.md
Issue-Finder-Service: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# cloudwatchomni__logs: CreateExperiment is unroutable (UnknownOperationError), so no cross-service experiment/log-group behavior can run

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateExperiment

## Description
Cause 1 of 1: CreateExperiment is not dispatched by the cloudwatchomni emulator, so every cross-service experiment/CloudWatch Logs behavior is unreachable.
AWS: CreateExperiment is a modeled operation of cloudwatchomni (Smithy: input CreateExperimentInput {clientToken, name, description, target required, experimentType required, experimentConfig required, tags}, output {experiment: ExperimentDetails required}; errors AccessDeniedException 403, ConflictException 409, InternalServerException 500, ServiceQuotaExceededException 402, ThrottlingException 429, ValidationException 400). In particular, when the experiment's dataset executionRoleArn is denied logs:DescribeLogGroups for the configured resultsLogGroup, AWS refuses the request with HTTP 403 `AccessDeniedException` and the message `<executionRoleArn> was denied logs:DescribeLogGroups, which is needed to check log group <resultsLogGroup>` — the fixed text is ` was denied logs:DescribeLogGroups, which is needed to check log group `, with the role ARN and the log group name taken from the request — and creates no experiment. Once the role is granted logs:DescribeLogGroups the same request is accepted and the experiment reads back with the name, executionRoleArn and resultsLogGroup sent.
Emulator: every CreateExperiment call is answered with error code `UnknownOperationError` and the message `operation not found: CreateExperiment` (fixed text `operation not found: ` plus the operation name from the request). This is not the scaffolded-stub channel (which answers HTTP 501 `NotImplemented`, `operation CreateExperiment is scaffolded but not implemented in this emulator`); the operation has no handler file at all under services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/src/ops/ and is absent from the dispatch table, so it is not covered by any scaffold-stub issue.
Why: a client gets "this API does not exist" instead of either a created experiment or the modeled AccessDeniedException. Nothing downstream can be observed: the role-denied refusal is never produced, and no run record can ever be written to its CloudWatch Logs stream or outlive the run, so the cloudwatchomni↔logs integration is entirely dark.
Fix: the CreateExperiment handler and its registration in the generated operation dispatch table of services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend (src/ops/ has no create_experiment.rs). Same root cause as the cloudwatchomni-service issue filed in this sweep; it is filed separately here because these two checks are reported under the cloudwatchomni__logs service heading.
Traces: cloudwatchomni__logs.completed-run-record-lands-in-its-log-stream-and-outlives-the-run, cloudwatchomni__logs.experiment-creation-rejects-a-role-denied-the-log-group-lookup.

## Evidence
Expected: CreateExperiment refused with AccessDeniedException and message '<role arn> was denied logs:DescribeLogGroups, which is needed to check log group <log group>' while the execution role lacks the lookup, and accepted (HTTP 200) once granted.
Actual: botocore.exceptions.ClientError: An error occurred (UnknownOperationError) when calling the CreateExperiment operation: operation not found: CreateExperiment; the mismatch check reports "the role lacking the lookup was refused with 'UnknownOperationError'".

## Steps to Reproduce
1. Create a CloudWatch Logs log group and an IAM execution role allowed logs:CreateLogStream/PutLogEvents/DescribeLogStreams on it but NOT logs:DescribeLogGroups.
2. Call cloudwatchomni CreateExperiment with experimentType='DATASET', a target, and experimentConfig={'dataset': {'executionRoleArn': <role arn>, 'resultsLogGroup': <log group>}}.
3. Observe UnknownOperationError 'operation not found: CreateExperiment' instead of AccessDeniedException with the denied-lookup message; after granting logs:DescribeLogGroups the same request still answers UnknownOperationError instead of creating the experiment.
Replay: the check ids in trace_ids.
