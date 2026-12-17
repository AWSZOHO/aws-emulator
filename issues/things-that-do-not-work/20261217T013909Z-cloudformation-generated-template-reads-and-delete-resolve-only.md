Issue-Source: trace-sweep-divergence
Issue-Trace: create-generated-template-resource-identifier-entry-limit
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-generated-template-resource-identifier-entry-limit
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|DescribeGeneratedTemplate|2xx->4xx|$
Issue-Key: cloudformation|DescribeGeneratedTemplate|2xx->4xx|$.DescribeGeneratedTemplateResponse
Issue-Key: cloudformation|DescribeGeneratedTemplate|2xx->4xx|$.DescribeGeneratedTemplateResponse.DescribeGeneratedTemplateResult.Status
Issue-Key: cloudformation|DescribeGeneratedTemplate|2xx->4xx|status
Issue-Key: cloudformation|GetGeneratedTemplate|2xx->4xx|$.GetGeneratedTemplateResponse
Issue-Key: cloudformation|GetGeneratedTemplate|2xx->4xx|status
Issue-Key: cloudformation|DeleteGeneratedTemplate|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: f505a4f5087a7113b3837e23ea265afd6823d384

# cloudformation generated-template reads and delete resolve only the ARN, so a lookup by GeneratedTemplateName answers 404 GeneratedTemplateNotFound

> _Note: this issue was identified against the code base at commit `f505a4f5087a7113b3837e23ea265afd6823d384`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeGeneratedTemplate

## Description
This bundle carries THREE causes — one per read/delete operation of the generated-template (IaC generator) surface — that share a single root: the generated template created earlier in the same fixture (the CreateGeneratedTemplate step replayed clean, status and body matching) cannot be addressed afterwards by its NAME. Every subsequent call that passes the plain GeneratedTemplateName answers 404 with Error.Code 'GeneratedTemplateNotFound' and a message of the form 'Template with arn <name> does not exist ...' — note the emulator calls the submitted NAME an 'arn', which is the giveaway that the lookup only resolves the ARN form. All THREE must be closed before submitting.

No open issue owns these replay keys (replay reported owned_by=[] and no stub for all three). The nearest open issue is 'cloudformation generated-template reads omit modelled members and mis-render the template body' (20261029T171940Z-cloudformation-generated-template-reads-omit-modelled-members-and.md); every cause there is a 200 -> 200 body omission reached by addressing the template with the ARN captured from the create response, and it carries none of the fixture#step bindings below, so these 404s are a different, still-unexercised defect.

Cause 1 of 3: DescribeGeneratedTemplate(GeneratedTemplateName=<name>) answers 404 instead of describing the template.
AWS: Smithy DescribeGeneratedTemplate input member GeneratedTemplateName is documented 'The name or Amazon Resource Name (ARN) of a generated template' (@length 1..128) — both forms address the same template. The recording answers 200 with DescribeGeneratedTemplateResult carrying GeneratedTemplateName/GeneratedTemplateId, Status (reaching COMPLETE), Progress, Resources, TemplateConfiguration etc. GeneratedTemplateNotFoundException (httpError 404, awsQueryError code GeneratedTemplateNotFound) is modelled only for a template that does not exist.
Emulator: 404 ValidationError-free body '{"ErrorResponse":{"Error":{"Type":"Sender","Code":"GeneratedTemplateNotFound","Message":"Template with arn <name> does not exist (Service: CfnTemplateGenerationServiceLambda; Status Code: 400; Error Code: GeneratedTemplateNotFoundException; Request ID: <id>; Proxy: null)"}}}' for a template it had just created under that exact name; the fixture's poll for Status=COMPLETE therefore never succeeded and was capped at 180s.
Why: the documented name form is the one every client uses straight after create (the CLI's `describe-generated-template --generated-template-name <name>` and the console both do), so the whole generator workflow stalls: the caller can never observe the template leaving CREATE_PENDING, and a not-found error for a resource that exists is unrecoverable rather than retryable.
Fix: the generated-template lookup in the CloudFormation generated-template state — resolve a GeneratedTemplateName argument as EITHER the template name OR its generatedtemplate ARN before returning GeneratedTemplateNotFound, in the DescribeGeneratedTemplate handler's resolution step. Hypothesis (not stated by the model or the recording): state is keyed only by the ARN the create response returns, which the sibling open issue shows the emulator also returns in place of the shaped GeneratedTemplateId.
Traces: create-generated-template-resource-identifier-entry-limit#task#4.

Cause 2 of 3: GetGeneratedTemplate(GeneratedTemplateName=<name>) answers 404 instead of returning the template body.
AWS: Smithy GetGeneratedTemplate input GeneratedTemplateName (same name-or-ARN semantics, @length 1..128); the recording answers 200 with GetGeneratedTemplateResult.TemplateBody (the generated template JSON) and Status=COMPLETE.
Emulator: 404, $.GetGeneratedTemplateResponse absent, same GeneratedTemplateNotFound refusal.
Why: the template body is the deliverable of this API; a caller that created a template by name cannot retrieve it at all.
Fix: the same name-or-ARN resolution, in the GetGeneratedTemplate handler.
Traces: create-generated-template-resource-identifier-entry-limit#task#5.

Cause 3 of 3: DeleteGeneratedTemplate(GeneratedTemplateName=<name>) answers 404 instead of 200.
AWS: Smithy DeleteGeneratedTemplate input GeneratedTemplateName (same name-or-ARN semantics); the recording answers 200 with an empty result for the template created in the same fixture.
Emulator: 404 GeneratedTemplateNotFound.
Why: the template cannot be cleaned up by name, so it leaks in state and a teardown-by-name is permanently broken; callers also cannot distinguish 'never existed' from 'cannot be addressed'.
Fix: the same name-or-ARN resolution, in the DeleteGeneratedTemplate handler.
Traces: create-generated-template-resource-identifier-entry-limit#teardown#6.

Context for the fixer: the same fixture's setup#1 CreateQueue answered 400 (owned by the open issue 20261127T152653Z-sqs-dispatches-signed-requests-with-origin-or-padded.md), so the scanned SQS resource behind the template is itself degraded. That is an sqs defect and is not re-filed here; it does not explain these three causes, because the CreateGeneratedTemplate step replayed clean (the emulator accepted and acknowledged the template) and the refusals above are lookup failures of that acknowledged template, not of the queue.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout; fixture create-generated-template-resource-identifier-entry-limit. The CreateGeneratedTemplate step for the valid single-resource template replayed with no divergence (the emulator acknowledged the template under the name sim2real-probe-cfn-gtlim-<suffix>); the three steps that address it afterwards by name all diverge:

- task#4 DescribeGeneratedTemplate: status expected 200, got 404. Expected DescribeGeneratedTemplateResult{Status: COMPLETE, StatusReason: 'All resources complete', GeneratedTemplateName: <name>, Progress{ResourcesSucceeded:1, ResourcesPending:0, ResourcesProcessing:0, ResourcesFailed:0}, Resources.member{LogicalResourceId: OwnQueue, ResourceType: AWS::SQS::Queue, ResourceStatus: COMPLETE, ResourceIdentifier.entry{key: QueueUrl, ...}}, TemplateConfiguration{DeletionPolicy: RETAIN, UpdateReplacePolicy: RETAIN}}; got ErrorResponse{Error{Type: Sender, Code: 'GeneratedTemplateNotFound', Message: 'Template with arn <name> does not exist (Service: CfnTemplateGenerationServiceLambda; Status Code: 400; Error Code: GeneratedTemplateNotFoundException; Request ID: <per-run id>; Proxy: null)'}}. The step's poll for Status=COMPLETE was capped at 180s. (The embedded 'Status Code: 400' inside a response served with HTTP 404, and the per-run request id, are noted only as observations — there is no recorded AWS not-found response for this fixture to compare the not-found wording against.)
- task#5 GetGeneratedTemplate: status expected 200, got 404; $.GetGeneratedTemplateResponse missing (expected GetGeneratedTemplateResult{TemplateBody: the generated template JSON, Status: COMPLETE}).
- teardown#6 DeleteGeneratedTemplate: status expected 200, got 404.

Smithy (services/service-com-amazonaws-cloudformation-cloudformation/smithy-model): DescribeGeneratedTemplateInput$GeneratedTemplateName doc = 'The name or Amazon Resource Name (ARN) of a generated template.'; GeneratedTemplateName @length 1..128; GeneratedTemplateNotFoundException errorKind client, httpError 404, awsQueryError code GeneratedTemplateNotFound — modelled for Describe/Get/DeleteGeneratedTemplate for a template that does not exist.

## Steps to Reproduce
1. Clone this checkout, boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Observe the three clusters on fixture create-generated-template-resource-identifier-entry-limit: task#4 (DescribeGeneratedTemplate 200->404), task#5 (GetGeneratedTemplate 200->404), teardown#6 (DeleteGeneratedTemplate 200->404).
3. By hand: CreateGeneratedTemplate(GeneratedTemplateName=<name>, Resources=[{ResourceType: AWS::SQS::Queue, LogicalResourceId: OwnQueue, ResourceIdentifier:{QueueUrl: <url>}}], TemplateConfiguration={DeletionPolicy: RETAIN, UpdateReplacePolicy: RETAIN}) — it answers 200.
4. DescribeGeneratedTemplate(GeneratedTemplateName=<name>) — 404 GeneratedTemplateNotFound 'Template with arn <name> does not exist'. Repeat with the ARN returned by step 3 instead of the name: it resolves, which isolates the defect to name resolution.
5. GetGeneratedTemplate(GeneratedTemplateName=<name>) — 404. DeleteGeneratedTemplate(GeneratedTemplateName=<name>) — 404.
