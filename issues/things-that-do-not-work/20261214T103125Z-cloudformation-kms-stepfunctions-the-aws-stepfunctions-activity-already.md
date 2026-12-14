Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__kms__stepfunctions.cfn-activity-encryptionconfiguration-change-replaces-the-activity
Issue-Key: cloudformation__kms__stepfunctions.cfn-activity-encryptionconfiguration-change-replaces-the-activity|run#26|AssertionError|assert quoted == expected_quoted, (
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.kms#TrentService com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 67f47526c6afeb6784dbd064737b571fc378a3a3

# cloudformation__kms__stepfunctions: the AWS::StepFunctions::Activity already-exists rollback reason propagates Step Functions' own ActivityAlreadyExists text and SDK envelope instead of the handler's fixed message (1 cause)

> _Note: this issue was identified against the code base at commit `67f47526c6afeb6784dbd064737b571fc378a3a3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStackEvents

## Description
Cause 1 of 1: when a replacement of an AWS::StepFunctions::Activity collides with the still-live Activity of the same Name, the UPDATE_FAILED ResourceStatusReason CloudFormation records carries the wrong quoted handler message.

AWS: recorded behavior only for the wrapping (the Smithy model carries only the API error: sfn CreateActivity error `ActivityAlreadyExists`, HTTP 400, doc "Activity already exists. EncryptionConfiguration may not be updated." — model services/service-com-amazonaws-sfn-awsstepfunctions/smithy-model/com-amazonaws-sfn-awsstepfunctions.json). The recording shows that the AWS::StepFunctions::Activity resource provider does NOT propagate the Step Functions API error for this condition: it fails with its own already-exists failure, so the reason has the form
  Resource handler returned message: "An activity with the same name already exists (Service: null, Status Code: 0, Request ID: null)" (RequestToken: <token>, HandlerErrorCode: AlreadyExists)
Fixed text: `An activity with the same name already exists`, and the envelope group `(Service: null, Status Code: 0, Request ID: null)` with all three values literally `null`/`0` (the handler raised a non-SDK exception, so there is no service, status or request id to report), and no `(SDK Attempt Count: n)` group at all. The only per-run variable part is RequestToken. HandlerErrorCode is `AlreadyExists`.

Emulator: the handler propagates the service error verbatim and wraps it in a populated SDK envelope, recording
  Resource handler returned message: "Activity Already Exists: '<activity ARN>' (Service: Sfn, Status Code: 400, Request ID: <uuid>) (SDK Attempt Count: 1)" (RequestToken: <token>, HandlerErrorCode: AlreadyExists)
So three things diverge inside the quoted message: the text is Step Functions' own `Activity Already Exists: '<arn>'` (built in services/service-com-amazonaws-sfn-awsstepfunctions/src/ops/create_activity.rs from crate::state::ACTIVITY_ALREADY_EXISTS plus the colliding ARN) rather than the provider's `An activity with the same name already exists`; the envelope reports `Service: Sfn, Status Code: 400, Request ID: <uuid>` instead of the three nulls; and an extra `(SDK Attempt Count: 1)` group is appended. HandlerErrorCode (AlreadyExists), the UPDATE_ROLLBACK_COMPLETE stack status and the surviving original Activity and its encryptionConfiguration all match AWS — only the quoted message is wrong.

Why: CDK, CLI wrappers and deploy tooling parse the quoted handler message to tell apart a client-side name collision from a live service refusal; a populated `(Service: Sfn, Status Code: 400, ...)` envelope tells a client the Step Functions API rejected the call (and implies a retryable/attributable service failure) when in AWS the provider never got that far, and the differing text breaks any matching on the documented reason. Note this is the mirror image of open issue 20261119T062349Z-cloudformation-stepfunctions-the-create-failed-reason-for-a.md (there the envelope was absent where AWS emits one); that issue does not cover this resource type or this message, and it reports the sdkId as `AWSStepFunctions`, not `Sfn`.

Fix: the AWS::StepFunctions::Activity resource provider in CloudFormation's provisioning engine — the create path of that handler must detect the name collision and fail with its own fixed already-exists message and the empty (null/0/null) service envelope, rather than serializing the propagated sfn ActivityAlreadyExists error into ResourceStatusReason. The sfn-side message is a separate surface and is not itself the subject here.

Traces: cloudformation__kms__stepfunctions.cfn-activity-encryptionconfiguration-change-replaces-the-activity; emulator message constructed at services/service-com-amazonaws-sfn-awsstepfunctions/src/ops/create_activity.rs:292-303.

## Evidence
Check cloudformation__kms__stepfunctions.cfn-activity-encryptionconfiguration-change-replaces-the-activity, line 163:
  assert quoted == expected_quoted
  AssertionError: expected the wrapped resource-handler message 'An activity with the same name already exists (Service: null, Status Code: 0, Request ID: null)', got "Activity Already Exists: 'arn:aws:states:us-west-2:000000000000:activity:sim2real-behav-sfnactenc-618c0437ff36' (Service: Sfn, Status Code: 400, Request ID: c159387e-2997-5d9e-9c30-9c688bc54fdb) (SDK Attempt Count: 1)"

The check first parses the UPDATE_FAILED reason with
  ^Resource handler returned message: "(?P<quoted>[^"]*)" \(RequestToken: [0-9a-f-]+, HandlerErrorCode: (?P<code>\w+)\)$
and that parse plus HandlerErrorCode == 'AlreadyExists' both passed; only the quoted message compare failed. The ARN, request id and token above are per-run values and are not part of the requirement — the requirement is the fixed text 'An activity with the same name already exists' followed by the literal '(Service: null, Status Code: 0, Request ID: null)' and no SDK Attempt Count group.

## Steps to Reproduce
1. kms.CreateKey twice to get two symmetric CMKs (key A, key B).
2. cloudformation.CreateStack with a single AWS::StepFunctions::Activity whose Name is a fixed unique name and whose EncryptionConfiguration is {Type: CUSTOMER_MANAGED_KMS_KEY, KmsKeyId: <key A ARN>}; wait for CREATE_COMPLETE.
3. cloudformation.UpdateStack with the same template but KmsKeyId: <key B ARN> — EncryptionConfiguration is createOnly, so the resource is replaced and the new CreateActivity collides with the still-live Activity of the same Name.
4. Wait for UPDATE_ROLLBACK_COMPLETE, then DescribeStackEvents and read the Activity's UPDATE_FAILED ResourceStatusReason. The emulator's quoted handler message is "Activity Already Exists: '<arn>' (Service: Sfn, Status Code: 400, Request ID: <id>) (SDK Attempt Count: 1)"; AWS's is "An activity with the same name already exists (Service: null, Status Code: 0, Request ID: null)".
