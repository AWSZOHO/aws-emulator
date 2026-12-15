Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__kinesis__logs.infrequent-access-log-group-refuses-a-subscription-filter
Issue-Key: iam__kinesis__logs.infrequent-access-log-group-refuses-a-subscription-filter|run#33|Timeout|time.sleep(3.0)
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: d8031ffe5282251d4e1a801a0053ae0455ce4daa

# iam__kinesis__logs: the INFREQUENT_ACCESS subscription-filter differential reaches no verdict — the whole 60 s per-check budget is spent before PutSubscriptionFilter is ever asked about the IA log group

> _Note: this issue was identified against the code base at commit `d8031ffe5282251d4e1a801a0053ae0455ce4daa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutSubscriptionFilter

## Description
Cause 1 of 1: the log-class differential for PutSubscriptionFilter produces no observable verdict — the check is killed at the suite's 60.0 s cap, so neither the control leg (a filter accepted on a STANDARD log group and its first ingested event delivered to the Kinesis destination) nor the refusal leg (the identical filter on an INFREQUENT_ACCESS twin) is ever confirmed. Failing check id: iam__kinesis__logs.infrequent-access-log-group-refuses-a-subscription-filter.

AWS: CloudWatch Logs log groups carry an immutable class. Smithy: CreateLogGroup$logGroupClass documents that "The Standard log class supports all CloudWatch Logs features" while "The Infrequent Access log class supports a subset of CloudWatch Logs features" (and that the value "can't be changed after a log group is created"); real-time subscription delivery is outside that subset. Recorded behavior: PutSubscriptionFilter against an INFREQUENT_ACCESS log group is refused with HTTP 400, error code ValidationException and the message "This operation is only supported on the Standard log class." — that sentence is entirely fixed text, with no part taken from the request or from state — and no filter is stored, so nothing from that group is ever delivered to the destination. Smithy: PutSubscriptionFilter models InvalidOperationException / InvalidParameterException / LimitExceededException / OperationAbortedException / ResourceNotFoundException / ServiceUnavailableException only, so ValidationException is the service-common validation channel and is recorded behavior rather than a modelled member. On the STANDARD twin, the same put is accepted and an event ingested with PutLogEvents is delivered to the named Kinesis stream as a GZIP-compressed payload whose messageType is DATA_MESSAGE, whose logGroup is that group and whose logEvents carry the ingested message.

Emulator: no response at all is observed for either leg within the per-check budget — the scenario (create stream → wait ACTIVE → create role + inline kinesis:PutRecord policy → put the filter on the STANDARD group → ingest one event → read it back off the shard → create the IA group → put the same filter) does not reach the IA assertion before the 60.0 s cap and the suite reports "Check timed out after 60.0s". The sibling faces of this group (4 of the 5 iam__kinesis__logs checks) do pass, so the service answers; what is missing is forward progress in this sequence inside the budget. Hypothesis: the time is spent in the control leg, either in the bounded retry around the accepted put on the STANDARD group (which swallows only the InvalidParameterException whose message mentions a "test message", i.e. the emulator refusing a correctly-granted delivery role as if its test delivery failed) or in waiting for the first DATA_MESSAGE to appear on the shard. The log-class gate itself IS present in the handler (services/service-com-amazonaws-cloudwatchlogs-logs-20140328/src/ops/put_subscription_filter.rs, the SUBSCRIPTION_FILTER_LOG_GROUP_CLASS check), so the unverified part is most likely the control leg, not the refusal — but with no verdict neither the refusal's code/message nor the delivery is confirmed.

Why: a client cannot learn from this emulator whether a subscription filter on a non-Standard log group is refused the way AWS refuses it, nor whether a filter on a Standard group actually delivers ingested events. Code paths that branch on the ValidationException/"only supported on the Standard log class" refusal (CDK/Terraform log-class migrations, log-routing bootstrappers that probe a group before subscribing) get no signal, and a pipeline that silently never delivers looks identical to one that is merely slow.

Fix: the subscription-delivery path of CloudWatch Logs — the PutSubscriptionFilter handler's test-delivery/role validation (it must accept a role that holds kinesis:PutRecord on the destination stream on the first call, rather than refusing with the test-message wording) and the ingestion-to-destination delivery it configures (an event accepted by PutLogEvents must reach the Kinesis destination as a DATA_MESSAGE payload promptly), plus the log-class gate that must answer ValidationException with AWS's fixed sentence. File and line citations: services/service-com-amazonaws-cloudwatchlogs-logs-20140328/src/ops/put_subscription_filter.rs:537-541 (class gate), :578-604 (role/destination test-delivery refusals), :373-384 (health-check delivery).

Traces: iam__kinesis__logs.infrequent-access-log-group-refuses-a-subscription-filter. Related open issues that do NOT cover this check (different leg/wording, listed only for context): 20261208T053524Z-kinesis-lambda-logs-logs-putsubscriptionfilter-a-delivery-role-without-kinesis-putrecord.md, 20261212T120140Z-cloudwatch-ecr-ecs-logs-putsubscriptionfilter-s-test-delivery.md, 20261127T103003Z-iam-kinesis-kms-logs-putsubscriptionfilter-to-a-cmk.md.

## Evidence
Suite report, ### iam__kinesis__logs:
  [mismatch] iam__kinesis__logs.infrequent-access-log-group-refuses-a-subscription-filter
  Error: Check timed out after 60.0s
(per-service line: iam__kinesis__logs 4/5 (80%) 1 failed)

Expected (AWS): PutSubscriptionFilter on a log group created with logGroupClass=INFREQUENT_ACCESS -> HTTP 400, Error.Code "ValidationException", Error.Message "This operation is only supported on the Standard log class." (fixed text, no request/state substitution), with no filter stored and nothing from that group delivered to the destination; the identical put on a STANDARD twin -> accepted, and an event ingested by PutLogEvents appears on the destination shard as a GZIP payload with messageType=DATA_MESSAGE, logGroup=<the standard group>, logEvents[].message=<the ingested message>.

Actual (emulator): no response observed for either leg — the check never reaches the IA put; it is killed at the 60.0 s cap with the control leg (accepted put on the STANDARD group and/or the first DATA_MESSAGE read off the shard) still outstanding. Note: the scenario's own post-refusal quiet window is >= 60 s, so the control leg must complete well inside the budget for any verdict to be reached.

## Steps to Reproduce
1. kinesis:CreateStream(StreamName=<s>, ShardCount=1); poll DescribeStream until StreamStatus=ACTIVE; keep StreamARN and Shards[0].ShardId.
2. iam:CreateRole with a trust policy allowing logs.amazonaws.com sts:AssumeRole; iam:PutRolePolicy granting Allow kinesis:PutRecord on that StreamARN.
3. logs:CreateLogGroup(<std>) (default STANDARD class); logs:PutSubscriptionFilter(logGroupName=<std>, filterName="f", filterPattern="", destinationArn=<StreamARN>, roleArn=<role>) — expect it accepted (retrying only the InvalidParameterException whose message mentions a "test message").
4. logs:CreateLogStream + logs:PutLogEvents one event on <std>; read the shard from TRIM_HORIZON with kinesis:GetRecords and gunzip each record — expect a payload with messageType=DATA_MESSAGE, logGroup=<std> and the ingested message. Steps 1-4 must complete in a few seconds.
5. logs:CreateLogGroup(<ia>, logGroupClass="INFREQUENT_ACCESS"); logs:PutSubscriptionFilter with the identical arguments against <ia> — expect HTTP 400 ValidationException "This operation is only supported on the Standard log class."
6. logs:PutLogEvents one event on <ia> and keep reading the shard: no record whose logGroup is <ia> may ever appear.
Observed: the run does not get past step 4 inside the 60 s per-check budget, so step 5's refusal and step 6's non-delivery are never observed.
