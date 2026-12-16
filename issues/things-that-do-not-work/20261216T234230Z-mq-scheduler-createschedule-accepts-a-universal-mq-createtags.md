Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mq__scheduler.universal-target-input-without-uri-parameter-rejected
Issue-Key: mq__scheduler.universal-target-input-without-uri-parameter-rejected|_refusal#16|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.mq#mq
Issue-Trace-Services: com.amazonaws.mq#mq com.amazonaws.scheduler#AWSChronosService
Issue-Commit: 434091a74bc857bdc626e9dc020a3b9b34074749

# mq__scheduler: CreateSchedule accepts a universal mq:createTags target whose Input omits the target API's URI parameter ResourceArn

> _Note: this issue was identified against the code base at commit `434091a74bc857bdc626e9dc020a3b9b34074749`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSchedule

## Description
ONE root cause: EventBridge Scheduler does not validate a universal (aws-sdk) target's Input payload against the target API's required fields, so a schedule that can never succeed is created.

Cause 1 of 1: a universal target 'arn:aws:scheduler:::aws-sdk:mq:createTags' whose Input carries only the request body (Tags) and not the target operation's URI parameter (ResourceArn) is accepted instead of refused.
AWS: Smithy models CreateSchedule as POST /schedules/{Name} with required Target and errors including ValidationException (400); Target.Input is the JSON request the universal target invokes the named AWS SDK operation with, and Scheduler validates it at create time (https://docs.aws.amazon.com/scheduler/latest/UserGuide/managing-targets-universal.html). For mq:createTags the target API is POST /v1/tags/{ResourceArn} with ResourceArn an httpLabel and Tags the body (services/service-com-amazonaws-mq-mq/smithy-model/com-amazonaws-mq-mq.json), so the URI parameter must appear inside Input beside the body. Recorded behavior: Input = {"Tags": {...}} with no ResourceArn is refused 400 ValidationException with the message fixed text "Invalid RequestJson provided. Reason Request payload is missing the following field(s): " + <the comma-separated names of the target operation's missing required fields> + "." — here 'ResourceArn.' — and the schedule is NOT created, so GetSchedule on that name answers ResourceNotFoundException 'Schedule <name> does not exist.' The sibling schedule whose Input carries both ResourceArn and Tags is accepted and, when due, actually tags the configuration.
Emulator: CreateSchedule returns 200 with a ScheduleArn ('arn:aws:scheduler:<region>:<account>:schedule/default/<name>') for the Input that omits ResourceArn — no validation of the universal target's payload at all.
Why: a client gets a schedule AWS would have rejected outright; the defect is only discovered (if ever) when the schedule fires and the target invocation fails, instead of at create time with a message naming the missing field. A test or deployment gate that asserts the rejection passes against the emulator and fails against AWS, and the leftover schedule also changes what GetSchedule answers for that name.
Fix: CreateSchedule's (and UpdateSchedule's) target validation — for a universal 'aws-sdk' target ARN, resolve the named service/operation and check Target.Input against that operation's required members, refusing with the ValidationException message above when any are missing.
Traces: mq__scheduler.universal-target-input-without-uri-parameter-rejected. The same validation gap very likely underlies the companion check iam__mq__scheduler.update-schedule-to-read-only-mq-target-rejected-keeps-original-target (UpdateSchedule to a read-only mq:listConfigurations target must be refused with 'Invalid RequestJson provided. Reason listConfigurations API is not supported.'), but that check only reported a harness timeout, so it is not claimed as evidence here.

## Evidence
Behavioral suite: service mq__scheduler 0/1 (0%), 1 failed.

[mismatch] mq__scheduler.universal-target-input-without-uri-parameter-rejected:
  AssertionError: expected a refusal, the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'ScheduleArn': 'arn:aws:scheduler:us-west-2:000000000000:schedule/default/sim2real-xsvc-uri-no-<suffix>'}
  Expected: ('ValidationException', 'Invalid RequestJson provided. Reason Request payload is missing the following field(s): ResourceArn.') — fixed text is everything up to and including 'field(s): ', followed by the missing required field names of the target operation and a period. The region, account and schedule name above are per-run values, not requirements.
  Not reached because of the above: GetSchedule(Name=<refused name>) must answer ('ResourceNotFoundException', 'Schedule <name> does not exist.'), and the accepted sibling schedule's Target.Input must read back as {"ResourceArn": <configuration ARN>, "Tags": {<key>: <value>}} and must tag the configuration when due.

Smithy: scheduler CreateSchedule POST /schedules/{Name}, required Target/FlexibleTimeWindow/ScheduleExpression, errors ValidationException(400), ResourceNotFoundException(404), ConflictException(409) (services/service-com-amazonaws-scheduler-awschronosservice/smithy-model/com-amazonaws-scheduler-awschronosservice.json); mq CreateTags POST /v1/tags/{ResourceArn} with ResourceArn an httpLabel and Tags (jsonName tags) in the body.

## Steps to Reproduce
1. git clone the repo, build and boot the emulator from that checkout, and replay the behavioral suite (simparity-behavioral-aws-v1).
2. CreateConfiguration(EngineType='ACTIVEMQ', Name=<name>, Tags={'sim2real':'true'}) and note its Arn; create an IAM role trusted by scheduler.amazonaws.com that allows mq:CreateTags on that ARN.
3. CreateSchedule(Name=<good>, FlexibleTimeWindow={'Mode':'OFF'}, ScheduleExpression='at(<utc timestamp>)', Target={'Arn':'arn:aws:scheduler:::aws-sdk:mq:createTags','RoleArn':<role>,'Input': json of {'ResourceArn': <configuration ARN>, 'Tags': {<k>: <v>}}}) — this is accepted on AWS.
4. CreateSchedule(Name=<bad>, same spec but Input = json of {'Tags': {<k>: <v>}} only). Expect 400 ValidationException 'Invalid RequestJson provided. Reason Request payload is missing the following field(s): ResourceArn.'; the emulator returns 200 with a ScheduleArn.
5. GetSchedule(Name=<bad>) must answer ResourceNotFoundException 'Schedule <bad> does not exist.'
6. Re-replay mq__scheduler.universal-target-input-without-uri-parameter-rejected after the fix.
