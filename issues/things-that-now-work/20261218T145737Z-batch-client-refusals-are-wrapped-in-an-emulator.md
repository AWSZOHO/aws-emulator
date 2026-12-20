Issue-Source: trace-sweep-divergence
Issue-Trace: consumable-resource-tag-count-bound
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: consumable-resource-tag-count-bound update-job-queue-time-limit-action-outside-enum-refused
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Key: batch|CreateConsumableResource|4xx->4xx|$.message
Issue-Key: batch|CreateConsumableResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: batch|UpdateJobQueue|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810
Issue-Commit: 2e74de7a113cc6a3d61a5efdbeed29ff7d0456e5

# batch client refusals are wrapped in an emulator-authored Error executing request envelope (2 causes)

> _Note: this issue was identified against the code base at commit `2e74de7a113cc6a3d61a5efdbeed29ff7d0456e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConsumableResource

## Description
Two net-new causes where the emulator refuses correctly but words the refusal itself, wrapping its own sentence in an "Error executing request, Exception : <text>, RequestId: <uuid>" envelope that Batch never emits, and in one case stating a different rule than Batch states.

Cause 1 of 2 — CreateConsumableResource's over-50-tag refusal carries emulator wording and the wrong error type.
AWS: Smithy: CreateConsumableResource.tags -> TagrisTagsMap @length(min:1, max:50); errors ClientException (400) / ServerException (500). The recorded refusal for a tag set above the bound answers 400 with the message "The resultant tag set must not have more than 50 user tags." — that whole sentence is fixed text, with no variable part — and its x-amzn-errortype is NOT ClientException (the fixture asserts a different error shape on that header).
Emulator: answers 400 with x-amzn-errortype: ClientException and the message "Error executing request, Exception : Number of tags exceeds 50., RequestId: <uuid>" — an emulator-authored sentence ("Number of tags exceeds 50.") inside an envelope that names an internal exception and a per-run request id.
Why: a client that branches on x-amzn-errortype routes this refusal down the wrong handler, and one that matches on the message text (or surfaces it to a user) sees an internal-sounding "Error executing request, Exception :" string with a request id embedded in the message body rather than Batch's documented tag-limit sentence. The per-run uuid also makes the message unstable across runs.
Fix: the CreateConsumableResource handler's tag validation and the Batch error serializer — emit the service's fixed tag-limit sentence as the message with no envelope and no embedded request id, and classify the error with the type the recording carries rather than defaulting to ClientException.
Traces: consumable-resource-tag-count-bound#task#3.

Cause 2 of 2 — UpdateJobQueue's jobStateTimeLimitActions action refusal states the wrong valid-value set and is wrapped in the same envelope.
AWS: Smithy: UpdateJobQueue.jobStateTimeLimitActions -> JobStateTimeLimitActions of JobStateTimeLimitAction, whose action member targets JobStateTimeLimitActionsAction with values [CANCEL, TERMINATE]; JobStateTimeLimitAction.action's own documentation says the supported value depends on what the queue is connected to — CANCEL for a queue on an ECS/FARGATE/EKS compute environment, TERMINATE for a queue on a SAGEMAKER_TRAINING service environment. The recorded refusal answers 400 with the message "Invalid job action. Valid job actions: [TERMINATE]" — fixed text "Invalid job action. Valid job actions: [" + the set of actions valid for THAT queue + "]", so the bracketed list is the per-queue valid set taken from the queue's configuration, not a literal.
Emulator: answers 400 with the message "Error executing request, Exception : Action must be one of [CANCEL, TERMINATE]., RequestId: <uuid>" — its own sentence, in the same internal envelope, and it names the whole enum instead of the actions valid for the queue being updated.
Why: the message is the only place the service tells the caller which action its queue type accepts. Reporting the full enum tells a client that CANCEL is acceptable on a service-environment queue when it is not, so the caller retries with a value that will be refused again; and the envelope again leaks an internal exception label and a per-run request id into the message.
Fix: the UpdateJobQueue handler's jobStateTimeLimitActions validation and the Batch error serializer — derive the valid action set from the queue's environment binding and emit Batch's "Invalid job action. Valid job actions: [...]" sentence as the bare message.
Traces: update-job-queue-time-limit-action-outside-enum-refused#task#5. The CreateJobQueue twin of this same wording defect is already owned by 20261209T125759Z-batch-service-job-and-job-queue-refusal-verdicts.md, which does not carry this UpdateJobQueue replay key; the broader envelope defect is described in 20261217T054511Z-batch-10-refusal-contract-causes-five-invalid-requests.md, which likewise does not cover either step filed here.

## Evidence
Cause 1 (consumable-resource-tag-count-bound#task#3): status 400 vs 400. $.message expected "The resultant tag set must not have more than 50 user tags.", got "Error executing request, Exception : Number of tags exceeds 50., RequestId: <uuid>". $headers.x-amzn-errortype: shape_mismatch — the fixture asserts an error shape other than the 'ClientException' the emulator sent.
Cause 2 (update-job-queue-time-limit-action-outside-enum-refused#task#5): status 400 vs 400. $.message expected "Invalid job action. Valid job actions: [TERMINATE]", got "Error executing request, Exception : Action must be one of [CANCEL, TERMINATE]., RequestId: <uuid>".
In both, the fixed text is the service sentence; the bracketed action list is the per-queue valid set and the uuid is a per-run value that must not appear in the message at all.

## Steps to Reproduce
1. Replay fixture consumable-resource-tag-count-bound. At task#3 call CreateConsumableResource with more than 50 tags and inspect the 400 body's message and the x-amzn-errortype header.
2. Replay fixture update-job-queue-time-limit-action-outside-enum-refused. At task#5 call UpdateJobQueue with a jobStateTimeLimitActions entry whose action is not valid for that queue's environment and inspect the 400 body's message.
