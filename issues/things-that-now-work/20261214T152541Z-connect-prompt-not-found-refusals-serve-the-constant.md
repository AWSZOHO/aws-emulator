Issue-Source: trace-sweep-divergence
Issue-Trace: connect-prompt-lifecycle
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connect-prompt-lifecycle
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect|DescribePrompt|4xx->4xx|$.Message
Issue-Key: connect|DeletePrompt|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: 3670398f4f5fdd6e702eca922b183af0f249b73e

# connect: prompt not-found refusals serve the constant "Resource not found" instead of "Prompt not found: <PromptId>"

> _Note: this issue was identified against the code base at commit `3670398f4f5fdd6e702eca922b183af0f249b73e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribePrompt

## Description
Two net-new wire causes in the connect crate, both on the prompt resource's ResourceNotFoundException message. The status (404) and the error code (ResourceNotFoundException) are already right on both paths; what diverges is the message body, which is a shared constant instead of AWS's resource-naming sentence.

Note on existing issues: 20261214T130138Z-connect-the-prompt-not-found-refusal-carries-the.md describes this same wording for DescribePrompt, but it is a BEHAVIORAL issue keyed on check connect.prompt-from-absent-object-rejected and carries no wire replay key — the replay reports both of these steps as unowned, so they are filed here with their fixture/step bindings. 20261210T023047Z-connect-input-constraint-and-not-found-refusals-carry.md covers the same constant wording for the QUEUE resource (DescribeQueue) only and does not cover prompts, and 20261213T045029Z-connect-prompt-and-quick-connect-lifecycle-reads-survive.md covers reads surviving delete (status), not the refusal text.

Cause 1 of 2: DescribePrompt on a deleted/absent PromptId refuses with the wrong message. (fixture connect-prompt-lifecycle, step task#12)
AWS: Smithy (services/service-com-amazonaws-connect-amazonconnectservice/smithy-model/com-amazonaws-connect-amazonconnectservice.json): DescribePrompt -> GET /prompts/{InstanceId}/{PromptId}, output {Prompt}, modeled client error ResourceNotFoundException (errorKind client, @httpError 404, member Message). The model does not fix the message text, so for the wording this is recorded behavior only: the recorded response is 404 ResourceNotFoundException with Message "Prompt not found: <PromptId>". Template: the fixed text is "Prompt not found: "; the single variable part is the PromptId taken verbatim from the request URI. (The concrete uuid in any one recording merely fills that slot and is not part of the requirement.)
Emulator: answers 404 ResourceNotFoundException — correct — but with the constant Message "Resource not found", naming neither the resource kind nor the requested id.
Why: a client that deletes or reconciles many prompts uses the id in the refusal text to attribute WHICH prompt was missing; a constant string makes every prompt 404 indistinguishable, and SDK/test code that matches AWS's sentence does not recognise the refusal.
Fix: the connect crate's DescribePrompt not-found path, and the shared Connect not-found message builder it draws on, must interpolate the resource kind and the requested PromptId instead of emitting a constant.
Traces: connect-prompt-lifecycle#task#12.

Cause 2 of 2: DeletePrompt on an already-deleted/absent PromptId refuses with the same wrong message. (fixture connect-prompt-lifecycle, step task#13)
AWS: Smithy, same model file: DeletePrompt -> DELETE /prompts/{InstanceId}/{PromptId}, output Unit, modeled client error ResourceNotFoundException (errorKind client, @httpError 404, member Message). Recorded behavior only for the wording: 404 ResourceNotFoundException with Message "Prompt not found: <PromptId>" — same template as cause 1, fixed text "Prompt not found: " plus the PromptId from the request URI.
Emulator: 404 ResourceNotFoundException with the constant Message "Resource not found".
Why: an idempotent teardown that re-issues DeletePrompt cannot distinguish "this prompt is already gone" from any other missing Connect resource, so it cannot safely treat the refusal as a no-op for that specific id.
Fix: the connect crate's DeletePrompt not-found path / the same shared not-found message builder.
Traces: connect-prompt-lifecycle#task#13.

Both causes point at one shared builder, so one edit that interpolates resource kind + id (and is applied on both handlers) closes both; GetPromptFile shares the same path and should be checked at the same time.

## Evidence
Wire corpus simparity-wire-aws-v1, fixture connect-prompt-lifecycle (status and error code matched on both steps; only $.Message diverged).

Cause 1 — step task#12, DescribePrompt, expected 404 / actual 404:
  $.Message: value_mismatch
    expected: 'Prompt not found: d2946025-a759-444d-983b-5364e178c6e7'
    actual:   'Resource not found'
  Fixed text: "Prompt not found: ". Variable part: the PromptId from the request URI (the uuid above is this run's value only).

Cause 2 — step task#13, DeletePrompt, expected 404 / actual 404:
  $.Message: value_mismatch
    expected: 'Prompt not found: d2946025-a759-444d-983b-5364e178c6e7'
    actual:   'Resource not found'
  Same template, same variable part.

Model basis: DescribePrompt and DeletePrompt each bind ResourceNotFoundException with errorKind client, @httpError 404 and member Message in services/service-com-amazonaws-connect-amazonconnectservice/smithy-model/com-amazonaws-connect-amazonconnectservice.json.

## Steps to Reproduce
1. Create a Connect instance and wait for InstanceStatus=ACTIVE.
2. CreatePrompt(InstanceId, Name=<name>, S3Uri=s3://<bucket>/<key>) -> 200 {PromptId, PromptARN}.
3. DeletePrompt(InstanceId, PromptId) -> 200.
4. Cause 1: DescribePrompt(InstanceId, PromptId) -> expect 404 ResourceNotFoundException Message 'Prompt not found: <PromptId>' (id copied from the request URI); observe 404 ResourceNotFoundException Message 'Resource not found'.
5. Cause 2: DeletePrompt(InstanceId, PromptId) again -> expect 404 ResourceNotFoundException Message 'Prompt not found: <PromptId>'; observe 404 ResourceNotFoundException Message 'Resource not found'.
6. Re-replay fixture connect-prompt-lifecycle steps task#12 and task#13 to confirm.
