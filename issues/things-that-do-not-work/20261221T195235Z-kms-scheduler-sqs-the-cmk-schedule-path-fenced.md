Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__scheduler__sqs.key-policy-bound-to-one-schedule-arn-context-rejects-a-sibling-schedule
Issue-Key: kms__scheduler__sqs.key-policy-bound-to-one-schedule-arn-context-rejects-a-sibling-schedule|run#30|Timeout|got = sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10, WaitTimeSeconds=10)
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.scheduler#AWSChronosService com.amazonaws.sqs#AmazonSQS
Issue-Commit: ceb496a8ed9368c75fc67b4177401f3cab9535f7

# kms__scheduler__sqs: the CMK schedule path fenced to one schedule ARN never completes — CreateSchedule under a context-scoped key, the sibling refusal and the SQS delivery all stall (1 cause)

> _Note: this issue was identified against the code base at commit `ceb496a8ed9368c75fc67b4177401f3cab9535f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
This bundle has 1 cause; it must be closed. Related OPEN issues describe neighbouring causes under OTHER service tokens — 20261217T025403Z-kms-scheduler-an-hmac-key-s-refusal-is.md (encryption-context scope not enforced on CreateSchedule), 20261217T025809Z-scheduler-5-net-new-causes-a-key-policy.md, 20261221T132856Z-scheduler-sqs-3-net-new-causes-sqs-targets.md and 20261219T173602Z-scheduler-sqs-an-accepted-one-time-at-schedule.md (accepted one-time at() schedules never deliver to an SQS target). None of them carries this check's replay key, so none covers it; a fix to those front doors should close this one, but this check id must be re-replayed to confirm.

Cause 1 of 1: the end-to-end EventBridge Scheduler + customer-managed-key + SQS path does not progress — the check never gets past CreateSchedule/the sibling refusal/the delivery wait and is cut off at the runner's 60s budget with nothing asserted. Failing check id: kms__scheduler__sqs.key-policy-bound-to-one-schedule-arn-context-rejects-a-sibling-schedule.

AWS: Smithy (com.amazonaws.scheduler#AWSChronosService): CreateSchedule is POST /schedules/{Name} (200) with KmsKeyArn (@length 1-2048, pattern ^arn:aws[a-z-]*:kms:[a-z0-9\-]+:\d{12}:(key|alias)\/[0-9a-zA-Z-_]*$) and models ValidationException (client, 400); GetSchedule is GET /schedules/{Name} and models ResourceNotFoundException (client, 404). Per https://docs.aws.amazon.com/scheduler/latest/UserGuide/encryption-rest.html Scheduler encrypts each schedule's payload under its KmsKeyArn using the encryption context key kms:EncryptionContext:aws:scheduler:schedule:arn whose value is THAT schedule's ARN. So a key whose policy denies kms:Encrypt/kms:Decrypt/kms:GenerateDataKey when that context value is not one named schedule ARN behaves as a fence: (a) CreateSchedule for the named schedule is accepted 200 and returns ScheduleArn = arn:<partition>:scheduler:<region>:<account-id>:schedule/<group>/<name>; (b) CreateSchedule for a sibling name in the same group with the same key is refused 400 ValidationException with the message 'Unable to access the KMS key <key-arn>. Check that the key exists, and that the IAM principal you use to call EventBridge Scheduler has permission to access the key, then try again.' — that text is fixed apart from <key-arn>, taken from the request's KmsKeyArn; (c) the refused sibling does not exist, so GetSchedule for it answers ResourceNotFoundException 'Schedule <name> does not exist.' — fixed text apart from <name>, taken from the request; (d) the admitted one-time at() schedule still fires at its time and its Target.RoleArn delivers exactly one message to the SQS queue, with <aws.scheduler.schedule-arn> in Target.Input substituted with the admitted schedule's ARN.

Emulator: the replay never reaches any of those assertions — the check is cut off ('Check timed out after 60.0s') while driving CreateSchedule under the context-scoped key and then waiting for the single delivery. Nothing is produced for the sibling refusal or for the queue, which is consistent with the already-filed neighbouring behaviour (Scheduler never calls KMS with the schedule-ARN encryption context, and accepted one-time at() schedules never deliver to an SQS target), but under this service token the whole path is unverified: no status, no error code and no delivered message are observed.

Why: a customer that fences a key to a single schedule ARN to isolate tenants gets no fence and no evidence of one — a sibling schedule is created (or the create stalls) and the admitted schedule's target is never driven, so neither the isolation guarantee nor the delivery guarantee holds for a client that relies on AWS's behaviour.

Fix: the CreateSchedule handler and the scheduler's invocation/delivery path — call KMS with the kms:EncryptionContext:aws:scheduler:schedule:arn context for the schedule being created and let the key policy decision gate the create (emitting the ValidationException above, leaving no schedule behind), and make the admitted one-time at() schedule fire and deliver its substituted Input to the SQS target within the schedule's firing window.

Traces: kms__scheduler__sqs.key-policy-bound-to-one-schedule-arn-context-rejects-a-sibling-schedule.

## Evidence
Behavioral suite: 684/833 passed; kms__scheduler__sqs 0/1 (0%).

  #### [mismatch] kms__scheduler__sqs.key-policy-bound-to-one-schedule-arn-context-rejects-a-sibling-schedule
  Error: Check timed out after 60.0s

Expected (from the check body): CreateSchedule(Name=<chosen>, KmsKeyArn=<context-fenced key>) returns ScheduleArn = arn:<partition>:scheduler:<region>:<account-id>:schedule/default/<chosen>; CreateSchedule(Name=<sibling>, same key) is refused ('ValidationException', 'Unable to access the KMS key <key-arn>. Check that the key exists, and that the IAM principal you use to call EventBridge Scheduler has permission to access the key, then try again.'); GetSchedule(Name=<sibling>) answers ('ResourceNotFoundException', 'Schedule <sibling> does not exist.'); and the admitted schedule delivers exactly one SQS message whose body is {"from": "<chosen schedule ARN>"}.

Actual: the check produced no assertion at all before the 60s budget expired — the emulator drove none of the four steps to a result. The schedule names, key ARN, account and region in the run are per-run values, not requirements.

## Steps to Reproduce
1. kms:CreateKey (symmetric) with a key policy that allows kms:* to the account root and DENIES kms:Encrypt/kms:Decrypt/kms:GenerateDataKey whenever kms:EncryptionContext:aws:scheduler:schedule:arn is not arn:<partition>:scheduler:<region>:<account-id>:schedule/default/<chosen>.
2. Create an SQS queue and an execution role trusted by scheduler.amazonaws.com with sqs:SendMessage on the queue and kms:Decrypt on the key.
3. scheduler:CreateSchedule(Name=<chosen>, KmsKeyArn=<key>, FlexibleTimeWindow={'Mode':'OFF'}, ScheduleExpression=at(<now+75s>), Target={Arn:<queue arn>, RoleArn:<role>, Input: '{"from": "<aws.scheduler.schedule-arn>"}'}) -> expect 200 with the chosen ScheduleArn.
4. scheduler:CreateSchedule(Name=<sibling>, same body/key) -> expect 400 ValidationException 'Unable to access the KMS key <key-arn>. Check that the key exists, and that the IAM principal you use to call EventBridge Scheduler has permission to access the key, then try again.', and GetSchedule(Name=<sibling>) -> ResourceNotFoundException 'Schedule <sibling> does not exist.'.
5. Poll the queue with ReceiveMessage -> expect exactly one message whose body is {"from": "<chosen schedule ARN>"}.
6. Against the emulator none of these results is produced within the replay budget; re-replay kms__scheduler__sqs.key-policy-bound-to-one-schedule-arn-context-rejects-a-sibling-schedule after fixing the KMS encryption-context gate on CreateSchedule and the SQS delivery of an accepted one-time at() schedule.
