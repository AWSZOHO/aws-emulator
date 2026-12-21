Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ecr.cfn-ecr-repository-name-string-constraints-rejected cloudformation__ecr.deploy-ecr-repository-rename-collision-blocks-replacement-rolls-back
Issue-Key: cloudformation__ecr.cfn-ecr-repository-name-string-constraints-rejected|run#28|AssertionError|assert _masked(reason) == _MAXLEN_REASON, f"maxLength violation reason: {reason!r}"
Issue-Key: cloudformation__ecr.deploy-ecr-repository-rename-collision-blocks-replacement-rolls-back|run#19|AssertionError|assert _in_order(rows, [
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 7a312b5afb995269d6ffdc14076b60f8394fffbc

# cloudformation__ecr: 3 causes — AWS::ECR::Repository name-violation reason drops violations, a blocked replacement reports the raw ECR AlreadyExists message, and replacement events carry no PhysicalResourceId

> _Note: this issue was identified against the code base at commit `7a312b5afb995269d6ffdc14076b60f8394fffbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Three independent net-new root causes in the CloudFormation AWS::ECR::Repository resource handler and the stack-event projection. Every cause below must be closed before this issue is submitted.

Cause 1 of 3: a RepositoryName that violates more than one schema constraint is reported with only one violation, in the single-violation message form.
AWS: the AWS::ECR::Repository handler validates RepositoryName against the resource schema, whose constraints are those of Smithy com.amazonaws.ecr#RepositoryName — @length(min 2, max 256) and @pattern(^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$). A name one character past the ceiling violates BOTH maxLength and the schema's length-bounded pattern, and CloudFormation reports every violation it found. Recorded behavior, the *_FAILED event's ResourceStatusReason for a 257-character name:
  Resource handler returned message: "Model validation failed (#/RepositoryName: 2 schema violations found)\n#/RepositoryName: expected maxLength: 256, actual: 257 (#/RepositoryName)\n#/RepositoryName: failed validation constraint for keyword [pattern] (#/RepositoryName)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)
Fixed text: 'Resource handler returned message: "Model validation failed (', ': N schema violations found)', 'expected maxLength: ', ', actual: ', 'failed validation constraint for keyword [pattern]', '(RequestToken: ', ', HandlerErrorCode: InvalidRequest)'. Variable parts, all taken from the request and the schema: the member path #/RepositoryName, the violation count, the modeled limit (256) and the submitted length (257), and the per-request token. The symmetric minLength case reports '2 schema violations found' with 'expected minLength: 2, actual: 1' plus the same pattern line; a name that violates only the pattern uses the single-violation form 'Model validation failed (#/RepositoryName: failed validation constraint for keyword [pattern])'.
Emulator: for the 257-character name the reason is 'Resource handler returned message: "Model validation failed (#/RepositoryName: failed validation constraint for keyword [maxLength])" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)' — the single-violation form, naming only maxLength, omitting the pattern violation and omitting the 'expected maxLength: 256, actual: 257' line entirely. The pattern-only case matched; the minLength case was not reached because the check stopped at this assertion, and is in scope for the same handler.
Why: the stack status (ROLLBACK_COMPLETE) and the empty physical id are right, but a client that parses the handler reason — CDK, troposphere, a CI that surfaces why a deploy failed — is told one constraint failed where two did, and is given neither the limit nor the submitted value, so it cannot report an actionable message or decide what to shorten.
Fix: the AWS::ECR::Repository resource handler's property validation and the reason serializer it feeds — aggregate every violated keyword, count them, and emit the per-violation lines with expected/actual values.
Traces: cloudformation__ecr.cfn-ecr-repository-name-string-constraints-rejected.

Cause 2 of 3: a replacement blocked by an existing repository reports the raw ECR API exception message instead of the resource handler's AlreadyExists message.
AWS: renaming the RepositoryName of an AWS::ECR::Repository is a create-only change, so UpdateStack replaces the resource; when the new name is already taken the create step fails and the UPDATE_FAILED event's ResourceStatusReason is
  Resource handler returned message: "Resource of type 'AWS::ECR::Repository' with identifier '<RepositoryName>' already exists." (RequestToken: <token>, HandlerErrorCode: AlreadyExists)
Fixed text: 'Resource handler returned message: "Resource of type '', '' with identifier '', '' already exists."' and the '(RequestToken: ..., HandlerErrorCode: AlreadyExists)' trailer; variable parts: the resource type name and the identifier taken from the template, plus the per-request token.
Emulator: the reason is 'Resource handler returned message: "The repository with name '<name>' already exists in the registry with id '<registryId>'" (RequestToken: <token>, HandlerErrorCode: AlreadyExists)' — the ECR RepositoryAlreadyExistsException message passed through verbatim. The HandlerErrorCode is right and the stack does reach UPDATE_ROLLBACK_COMPLETE with the original repository intact.
Why: resource-handler reason text is the contract CloudFormation tooling reads to classify a failure by resource type and identifier; a service-level exception sentence names a registry id instead of the resource type, so automation that matches on "Resource of type '<T>' with identifier '<id>' already exists." (every CDK/CFN failure classifier does) sees an unrecognised failure.
Fix: the AWS::ECR::Repository handler's create path — map the registry's RepositoryAlreadyExistsException onto the AlreadyExists handler-error message template.
Traces: cloudformation__ecr.deploy-ecr-repository-rename-collision-blocks-replacement-rolls-back.

Cause 3 of 3: the stack events of a resource being replaced carry no PhysicalResourceId.
AWS: every StackEvent on a resource under replacement reports the PhysicalResourceId the resource has at that moment — the original repository name — including the UPDATE_IN_PROGRESS event whose reason is 'Requested update requires the creation of a new physical resource; hence creating one.' and the UPDATE_FAILED event that reports the blocked create. The id only changes once a replacement actually succeeds.
Emulator: for the replacement sequence the UPDATE_IN_PROGRESS event carries PhysicalResourceId '' (empty string) and the UPDATE_FAILED event omits the member entirely (absent in the response); only the closing UPDATE_COMPLETE carries the original repository name.
Why: a client correlating stack events to physical resources — stack-event viewers, drift tooling, a rollback auditor that must prove the original resource was never replaced — cannot tell which physical resource the in-progress and failing events are about.
Fix: the stack-event projection for replacement updates — the DescribeStackEvents serializer / stack-event state must stamp the resource's current physical id on every event it emits.
Traces: cloudformation__ecr.deploy-ecr-repository-rename-collision-blocks-replacement-rolls-back.

Related open issues that do NOT cover these: 20261221T084147Z-cloudformation-ecr-a-createstack-rejected-by-pre-deployment.md (a pre-deployment NAME_CONFLICT_VALIDATION rejection that still provisions the resource) owns a different check and a different path; it says nothing about the model-validation reason text, the AlreadyExists reason template, or the PhysicalResourceId on replacement events.

## Evidence
Cause 1 — cloudformation__ecr.cfn-ecr-repository-name-string-constraints-rejected [mismatch]:
  assert _masked(reason) == _MAXLEN_REASON
  AssertionError: maxLength violation reason: 'Resource handler returned message: "Model validation failed (#/RepositoryName: failed validation constraint for keyword [maxLength])" (RequestToken: 42fe0d9e-8cb9-a4a3-b14a-d776dc2b20f3, HandlerErrorCode: InvalidRequest)'
  Expected (request token masked): 'Resource handler returned message: "Model validation failed (#/RepositoryName: 2 schema violations found)\n#/RepositoryName: expected maxLength: 256, actual: 257 (#/RepositoryName)\n#/RepositoryName: failed validation constraint for keyword [pattern] (#/RepositoryName)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)'. The recorded request token above is this run's value only. The control stack (legal name) reached CREATE_COMPLETE and the pattern-only violation matched its single-violation reason, so the divergence is isolated to multi-violation aggregation.

Causes 2 and 3 — cloudformation__ecr.deploy-ecr-repository-rename-collision-blocks-replacement-rolls-back [mismatch]:
  assert _in_order(rows, [...]) -> AssertionError: Repo must report the replacement, fail it with the AlreadyExists reason and roll back to the original id, in that order: [('UPDATE_IN_PROGRESS', 'Requested update requires the creation of a new physical resource; hence creating one.', ''), ('UPDATE_FAILED', 'Resource handler returned message: "The repository with name \'<taken-name>\' already exists in the registry with id \'000000000000\'" (RequestToken: <token>, HandlerErrorCode: AlreadyExists)', None), ('UPDATE_COMPLETE', '', '<original-name>')]
  Expected rows (PhysicalResourceId = the original repository name on all three): ('UPDATE_IN_PROGRESS', 'Requested update requires the creation of a new physical resource; hence creating one.', <original-name>), ('UPDATE_FAILED', 'Resource handler returned message: "Resource of type \'AWS::ECR::Repository\' with identifier \'<taken-name>\' already exists." (RequestToken: <token>, HandlerErrorCode: AlreadyExists)', <original-name>), ('UPDATE_COMPLETE', any, <original-name>).
  The names and the registry id 000000000000 above are this run's values filling the templates. The stack status itself was correct (UPDATE_ROLLBACK_COMPLETE).

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite (checks listed in trace_ids).
2. Cause 1: CreateStack with a template holding one AWS::ECR::Repository whose RepositoryName is 257 lowercase characters; wait for ROLLBACK_COMPLETE and read the *_FAILED event's ResourceStatusReason via DescribeStackEvents — expect the '2 schema violations found' form naming maxLength (expected 256, actual 257) and the pattern violation, observe the single-violation '[maxLength]' form. Repeat with a 1-character name (expect '2 schema violations found' with 'expected minLength: 2, actual: 1' plus the pattern line) and with an uppercase name (single-violation pattern form, which already matches).
3. Causes 2 and 3: CreateStack a template with one AWS::ECR::Repository named A and wait for CREATE_COMPLETE; out of band CreateRepository a second name T; UpdateStack the same stack with the RepositoryName changed to T, then wait for UPDATE_ROLLBACK_COMPLETE and read DescribeStackEvents for that logical id.
4. Inspect the UPDATE_FAILED event's ResourceStatusReason — expect "Resource of type 'AWS::ECR::Repository' with identifier 'T' already exists." inside the handler trailer, observe the ECR RepositoryAlreadyExistsException sentence.
5. Inspect the PhysicalResourceId of the UPDATE_IN_PROGRESS ('...hence creating one.') and UPDATE_FAILED events — expect A on both, observe '' and an absent member.
