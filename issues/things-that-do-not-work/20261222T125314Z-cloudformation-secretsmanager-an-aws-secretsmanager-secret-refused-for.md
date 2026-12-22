Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__secretsmanager.deploy-secret-string-joined-past-65536-bytes-rejected-and-rolled-back
Issue-Key: cloudformation__secretsmanager.deploy-secret-string-joined-past-65536-bytes-rejected-and-rolled-back|run#21|AssertionError|assert _REASON.fullmatch(reason or ""), f"CREATE_FAILED reason {reason!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 6e8ee8028264ec79c890c4340baf1ba74752e6e1

# cloudformation__secretsmanager: an AWS::SecretsManager::Secret refused for an over-length SecretString reports HandlerErrorCode InvalidRequest instead of GeneralServiceException

> _Note: this issue was identified against the code base at commit `6e8ee8028264ec79c890c4340baf1ba74752e6e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause in the AWS::SecretsManager::Secret resource handler's failure classification.

Cause 1 of 1: when the downstream Secrets Manager CreateSecret call refuses the resource with a 400 validation error, the CREATE_FAILED event reason is tagged `HandlerErrorCode: InvalidRequest`, where AWS tags it `HandlerErrorCode: GeneralServiceException`.
Failing check ids: cloudformation__secretsmanager.deploy-secret-string-joined-past-65536-bytes-rejected-and-rolled-back

AWS: Smithy (com.amazonaws.secretsmanager#SecretStringType) constrains the secret string to @length min 1, max 65536, and Secrets Manager refuses a longer value with HTTP 400 and the fixed message '1 validation error detected: Value at \'secretString\' failed to satisfy constraint: Member must have length less than or equal to 65536'. Recorded behavior: when a CloudFormation stack's AWS::SecretsManager::Secret carries a SecretString one byte past that maximum, the stack reaches ROLLBACK_COMPLETE, the resource rows are CREATE_FAILED then DELETE_COMPLETE, and the CREATE_FAILED reason is the handler wrapper 'Resource handler returned message: "<the Secrets Manager message>[ (Service: SecretsManager, Status Code: 400, Request ID: <id>)][ (SDK Attempt Count: <n>)]" (RequestToken: <id>, HandlerErrorCode: GeneralServiceException)'. The fixed text is the wrapper and the Secrets Manager sentence; the member name, the limit, the request token and the request id are taken from the request and the run. `GeneralServiceException` is the code for a failure the downstream AWS service returned to the handler, as against `InvalidRequest` for a refusal the resource-type contract itself raises before any service call.

Emulator: the stack does roll back, the resource rows and the message text are right, and the SDK wrapper is present, but the trailing classification is 'HandlerErrorCode: InvalidRequest'. Replayed reason: Resource handler returned message: "1 validation error detected: Value at 'secretString' failed to satisfy constraint: Member must have length less than or equal to 65536 (Service: SecretsManager, Status Code: 400, Request ID: <id>)" (RequestToken: <id>, HandlerErrorCode: InvalidRequest).

Why: a client reading DescribeStackEvents branches on HandlerErrorCode to decide whether a failure is a template the caller must correct (InvalidRequest) or a downstream service failure (GeneralServiceException). Deployment tooling and drift/remediation automation treat the two differently — InvalidRequest is reported as a permanent template defect, GeneralServiceException as a service-side failure worth retry or escalation. Because this refusal came from Secrets Manager and not from the resource schema, AWS reports the latter, and the emulator's answer sends the client down the wrong branch for every Secrets Manager-refused secret.

Fix: the error-classification step of the AWS::SecretsManager::Secret create handler — the mapping that turns a downstream Secrets Manager error into the CREATE_FAILED reason's HandlerErrorCode. An error returned by the Secrets Manager call must classify as GeneralServiceException; only pre-call schema/contract refusals keep InvalidRequest.

Related open issue, not a duplicate: 20261117T143604Z-cloudformation-secretsmanager-2-net-new-causes-the-colliding.md reports the same misclassification for the colliding-secret-name refusal; it carries that check's replay key only and the suite did not mark this check as owned by it, so this is a separate work item for the over-length SecretString path.

Traces: cloudformation__secretsmanager.deploy-secret-string-joined-past-65536-bytes-rejected-and-rolled-back (suite report, service heading `cloudformation__secretsmanager`).

## Evidence
Check: cloudformation__secretsmanager.deploy-secret-string-joined-past-65536-bytes-rejected-and-rolled-back [mismatch]

Assertion:
  reason = failed_reason(events, "Value")
  assert _REASON.fullmatch(reason or ""), f"CREATE_FAILED reason {reason!r}"

with
  _SERVICE_MESSAGE = "1 validation error detected: Value at 'secretString' failed to satisfy constraint: Member must have length less than or equal to 65536"
  _REASON = ^Resource handler returned message: "<_SERVICE_MESSAGE>(?: \(Service: SecretsManager, Status Code: 400, Request ID: [0-9a-f-]{36}\))?(?: \(SDK Attempt Count: \d+\))?" \(RequestToken: [0-9a-f-]{36}, HandlerErrorCode: GeneralServiceException\)$

Expected (AWS): ... (RequestToken: <uuid>, HandlerErrorCode: GeneralServiceException)
Actual (emulator): Resource handler returned message: "1 validation error detected: Value at 'secretString' failed to satisfy constraint: Member must have length less than or equal to 65536 (Service: SecretsManager, Status Code: 400, Request ID: <uuid>)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)

Only the HandlerErrorCode token diverges; the stack status (ROLLBACK_COMPLETE), the resource rows [("Value","CREATE_FAILED"), ("Value","DELETE_COMPLETE")], the wrapper and the Secrets Manager sentence all match. The request ids and request tokens shown above are per-run values, not part of the requirement.

Smithy: com.amazonaws.secretsmanager#SecretStringType @length(min: 1, max: 65536), sensitive.

## Steps to Reproduce
1. Deploy the control stack: a template with one String parameter holding a 4,096-character value and one AWS::SecretsManager::Secret whose SecretString is Fn::Join of that parameter 16 times (exactly 65,536 bytes). It reaches CREATE_COMPLETE and GetSecretValue serves the whole 65,536-byte value.
2. Deploy the same template with one extra character appended to the join (65,537 bytes).
3. Wait for the stack to settle: it reaches ROLLBACK_COMPLETE and DescribeStackEvents shows the secret resource CREATE_FAILED then DELETE_COMPLETE.
4. Read the CREATE_FAILED event's ResourceStatusReason.
5. Observe it ends '(RequestToken: <id>, HandlerErrorCode: InvalidRequest)'; AWS ends '(RequestToken: <id>, HandlerErrorCode: GeneralServiceException)'.
