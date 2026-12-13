Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mediaconvert.job-canceled-event-delivered-via-eventbridge
Issue-Shape-Id: com.amazonaws.mediaconvert#MediaConvert
Issue-Key: mediaconvert.job-canceled-event-delivered-via-eventbridge|_drain_job_statuses#38|Timeout|resp = sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10, WaitTimeSeconds=10)
Issue-Finder-Service: com.amazonaws.mediaconvert#MediaConvert
Issue-Trace-Services: com.amazonaws.mediaconvert#MediaConvert
Issue-Commit: 4b01958e919a3a02363b7ab01d571cda5d82d8a9

# MediaConvert job state changes emit no EventBridge "MediaConvert Job State Change" events, so an EventBridge rule target never receives them

> _Note: this issue was identified against the code base at commit `4b01958e919a3a02363b7ab01d571cda5d82d8a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateJob

## Description
Cause 1 of 1: a MediaConvert job's state transitions produce no EventBridge event, so a rule matching source "aws.mediaconvert" / detail-type "MediaConvert Job State Change" with an SQS target is never triggered and a consumer waiting on job events waits forever.

AWS: MediaConvert publishes a CloudWatch Events / EventBridge event on every job state transition once a job begins processing (https://docs.aws.amazon.com/mediaconvert/latest/ug/how-mediaconvert-jobs-progress.html). The event envelope carries source="aws.mediaconvert", detail-type="MediaConvert Job State Change", the account/region of the job, and a detail object whose status is the job's new JobStatus value and whose jobId is the job's Id (the Smithy model has no event shapes — the envelope is recorded behavior only; the enumerable values come from the model's JobStatus enum: SUBMITTED | PROGRESSING | COMPLETE | CANCELED | ERROR, and CreateJob$StatusUpdateInterval exists precisely to pace these emissions). A job that terminates in ERROR therefore delivers an event with detail.status "ERROR" and detail.jobId equal to the id CreateJob returned, routed through any matching rule to its target. A job canceled before it ever began processing emits NO Job State Change event at all — the absence is part of the contract (Smithy: CancelJob DELETE /2017-08-29/jobs/{Id}, 202; a job still SUBMITTED moves to CANCELED).

Emulator: with a rule (PutRule on that pattern + PutTargets to an SQS queue ARN, both of which the emulator accepts: FailedEntryCount 0) wired before any job is created, no message ever lands on the target queue for any job transition. A job created on an ACTIVE queue does reach a terminal state in the emulator's own control plane, but the corresponding event is never published, so ReceiveMessage long-polls the target queue indefinitely and the check is killed by its harness timeout ("Check timed out after 60.0s") inside the event poll rather than failing an assertion on the event's contents. Nothing in the emulator's MediaConvert job state machine hands a job transition to the EventBridge bus.

Why: clients do not poll GetJob in production — the documented MediaConvert workflow is to react to Job State Change events (completion/failure notification, downstream publishing, error alerting). Against this emulator every such consumer hangs: no COMPLETE/ERROR notification arrives, EventBridge rules and their SQS/SNS/Lambda targets look silently misconfigured, and the "no event for a job canceled before processing" negative case cannot be distinguished from "no events at all", so a test suite that asserts the silence passes for the wrong reason while the positive case never fires.

Fix: the MediaConvert job state machine (the component that advances a job out of SUBMITTED and settles it, i.e. the job-settling path in the service's state module) must publish a Job State Change event onto the emulator's EventBridge bus on each transition, with source "aws.mediaconvert", detail-type "MediaConvert Job State Change", and a detail carrying at least jobId (the job's Id) and status (the new JobStatus), so the existing EventBridge rule/target delivery path fans it out; and it must NOT publish one for a job that is canceled while still SUBMITTED (never started processing).

Traces: behavioral check mediaconvert.job-canceled-event-delivered-via-eventbridge. Related but distinct open issues, neither of which asks for any event to be emitted: 20261024T051247Z-mediaconvert-getjob-wrong-behavior.md (jobs always settle to ERROR, never PROGRESSING/COMPLETE) and 20261022T040904Z-mediaconvert-queue-job-control-plane-4-fidelity-divergences.md (queue/job control-plane fidelity).

## Evidence
Expected (AWS): after put_rule(EventPattern={"source":["aws.mediaconvert"],"detail-type":["MediaConvert Job State Change"]}) + put_targets(<SQS queue ARN>), a job that terminates delivers one SQS message whose JSON body has source == "aws.mediaconvert", detail-type == "MediaConvert Job State Change", detail.jobId == the Id returned by CreateJob, and detail.status == the job's new status (e.g. "ERROR"); a job canceled while still SUBMITTED contributes no message for its jobId.

Actual (emulator): PutRule and PutTargets succeed (FailedEntryCount 0) and the SQS queue policy is accepted, but zero messages are ever delivered for any jobId. ReceiveMessage(WaitTimeSeconds=10) returns no Messages for the whole poll window, so the check never observes detail.status/detail.jobId at all and is terminated by the harness: "Error: Check timed out after 60.0s" while in _poll_for_job_event. No status code or error code diverges here — the divergence is the complete absence of the asynchronous event, which the emulator serves no substitute for.

## Steps to Reproduce
1. Boot the emulator; point mediaconvert, events (EventBridge), sqs and iam clients at it.
2. sqs.create_queue(QueueName='mc-evt'); read QueueArn via get_queue_attributes.
3. events.put_rule(Name='mc-rule', EventPattern='{"source":["aws.mediaconvert"],"detail-type":["MediaConvert Job State Change"]}'); events.put_targets(Rule='mc-rule', Targets=[{'Id':'sqs-target','Arn':<QueueArn>}]) — observe FailedEntryCount 0.
4. sqs.set_queue_attributes(QueueUrl=..., Attributes={'Policy': <allow events.amazonaws.com sqs:SendMessage on the queue>}).
5. mediaconvert.create_queue(Name='q-active'); mediaconvert.create_job(Role=<role arn>, Queue='q-active', Settings={'Inputs':[{'FileInput':'s3://b/in.mp4'}],'OutputGroups':[{'OutputGroupSettings':{'Type':'FILE_GROUP_SETTINGS','FileGroupSettings':{'Destination':'s3://b/out/'}},'Outputs':[{'ContainerSettings':{'Container':'MP4'},'VideoDescription':{'CodecSettings':{'Codec':'H_264','H264Settings':{'RateControlMode':'QVBR','QvbrSettings':{'QvbrQualityLevel':7},'MaxBitrate':5000000}}}}]}]}).
6. Poll get_job(Id=<id>) until it leaves SUBMITTED (the emulator reaches a terminal state within ~1s).
7. Loop sqs.receive_message(QueueUrl=..., MaxNumberOfMessages=10, WaitTimeSeconds=10) for a minute: expect at least one body with source 'aws.mediaconvert', detail-type 'MediaConvert Job State Change', detail.jobId == <id> and detail.status == the job's new status; observe no messages at all (the poll never returns anything and a bounded consumer times out).
8. Negative half: create a PAUSED queue, create a job on it, cancel_job(Id=...) before it starts processing, and confirm no event for that jobId — currently indistinguishable from step 7's silence.
