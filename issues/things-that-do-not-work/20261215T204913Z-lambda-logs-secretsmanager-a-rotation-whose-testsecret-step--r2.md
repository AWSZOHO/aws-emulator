Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__logs__secretsmanager.rotation-with-a-failing-testsecret-step-rejected-and-awscurrent-never-moves
Issue-Key: lambda__logs__secretsmanager.rotation-with-a-failing-testsecret-step-rejected-and-awscurrent-never-moves|run#20|Timeout|time.sleep(5.0)
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambda#AWSGirApiService com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 74987f93aec3dd3be86034ebb4dbd21dfa59239a

# lambda__logs__secretsmanager: a rotation whose testSecret step must fail never delivers any rotation step, so neither the rejection nor its positive control is observable (1 cause)

> _Note: this issue was identified against the code base at commit `74987f93aec3dd3be86034ebb4dbd21dfa59239a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RotateSecret

## Description
One root cause. Cause count: 1.

=== Cause 1 of 1: RotateSecret(RotateImmediately=true) never delivers the four-step rotation protocol to the configured rotation Lambda, so a rotation whose testSecret step raises cannot be distinguished from a rotation that never started ===

AWS: Smithy: RotateSecret input RotationLambdaARN (RotationLambdaARNType, @length 0-2048), RotationRules (RotationRulesType), RotateImmediately (BooleanType); errors InvalidParameterException, InvalidRequestException, ResourceNotFoundException, InternalServiceError. AWS invokes the secret's RotationLambdaARN once per step with the event {SecretId, ClientRequestToken, Step} for Step in createSecret, setSecret, testSecret and finishSecret, and each invocation's stdout lands in that function's CloudWatch log group /aws/lambda/<function-name>. When the function raises during testSecret, AWS stops the cycle at that step: finishSecret is never delivered, AWSCURRENT stays on the pre-rotation version with its original plaintext, the untested candidate stays staged only as AWSPENDING, and exactly one version carries AWSCURRENT. The identical function whose testSecret returns normally does reach finishSecret and promotes the candidate to AWSCURRENT. (The per-step semantics are documented behavior, not stated by the model; recorded behavior only for the step ordering.)

Emulator: no step is ever delivered at all. After CreateSecret, two identical rotation functions (differing only in FAIL_ON_TEST) are created, made active, and granted lambda:InvokeFunction for secretsmanager.amazonaws.com (the resource policy is read back and the principal asserted, so the function is invocable before the rotation is requested). RotateSecret(SecretId, RotationLambdaARN, RotationRules={AutomaticallyAfterDays:30}, RotateImmediately=true) is accepted, but FilterLogEvents on /aws/lambda/<fn> with filterPattern "SIM2REAL_STEP" never returns a single event: createSecret is never delivered, so no AWSPENDING version is ever staged, testSecret is never reached, and the check never leaves its first poll — it runs to the suite's 60 s cap and is reported as 'Check timed out after 60.0s'. This is the same non-advancing rotation that open issue 20261024T150703Z-lambda-logs-secretsmanager-a-secrets-manager-rotation-never.md records for two other checks; that issue's replay keys do not carry this check, so this one is filed separately and should be closed with it.

Why: a client cannot verify the single safety property rotation exists for — that a credential which fails its own testSecret is never promoted to AWSCURRENT. Both the negative (no promotion after a failed test) and its positive control (promotion after a passing test) are unobservable, so the emulator's silence is indistinguishable from a correct refusal: an application that proves its rotation handler safe against the emulator has proved nothing, and one that depends on rotation actually replacing the credential sees RotateSecret accepted and the secret never change.

Fix: the RotateSecret handler's step driver — invoke RotationLambdaARN once per step with {SecretId, ClientRequestToken, Step}, stop the cycle when a step invocation returns a function error (no finishSecret, AWSCURRENT unmoved, candidate left AWSPENDING only), and move AWSPENDING to AWSCURRENT on a successful finishSecret — together with the Lambda invocation runtime it depends on (a deployment package must actually execute and write its stdout to the function's log group).

Traces: lambda__logs__secretsmanager.rotation-with-a-failing-testsecret-step-rejected-and-awscurrent-never-moves.

## Evidence
Check lambda__logs__secretsmanager.rotation-with-a-failing-testsecret-step-rejected-and-awscurrent-never-moves reports 'Check timed out after 60.0s'.

Expected (AWS): after RotateSecret(..., RotateImmediately=true) against a rotation function that raises in testSecret, FilterLogEvents(/aws/lambda/<fn>, filterPattern='"SIM2REAL_STEP"') yields the steps createSecret, setSecret, testSecret and no finishSecret; GetSecretValue(SecretId) keeps returning the pre-rotation VersionId and its original SecretString; DescribeSecret(SecretId).VersionIdsToStages shows the original version as the sole holder of AWSCURRENT and the candidate carrying AWSPENDING only. The identical function with testSecret succeeding reaches finishSecret and GetSecretValue returns a new VersionId whose SecretString is the value that function generated.

Actual (emulator): RotateSecret is accepted and returns, but the rotation function's log group never receives any SIM2REAL_STEP event — not even createSecret — so the check's first poll ('the failing function to reach its testSecret step') never converges and the check is killed at the 60 s cap. No AWSPENDING version is ever staged and AWSCURRENT never moves for either the failing or the control function, so the rejection and the promotion are both absent rather than one absent and one present. The preconditions are verified before the rotation: both functions reach the function_active waiter, and lambda GetPolicy on each returns a policy whose Statement principals include secretsmanager.amazonaws.com, so 'the function was never invocable' is excluded.

## Steps to Reproduce
1. secretsmanager CreateSecret(Name=<unique>, SecretString='working-credential-that-must-survive'); record ARN and VersionId.
2. iam CreateRole trusting lambda.amazonaws.com, attach AWSLambdaBasicExecutionRole and an inline policy allowing DescribeSecret/GetSecretValue/PutSecretValue/UpdateSecretVersionStage on that secret ARN.
3. lambda CreateFunction twice from one python3.12 package implementing the four-step rotation protocol, differing only in the env var FAIL_ON_TEST=1 (the 'fail' copy raises in step testSecret); wait for function_active on both; lambda AddPermission(Action=lambda:InvokeFunction, Principal=secretsmanager.amazonaws.com, SourceArn=<secret ARN>) on both and confirm with GetPolicy.
4. secretsmanager RotateSecret(SecretId=<secret ARN>, RotationLambdaARN=<fail function ARN>, RotationRules={'AutomaticallyAfterDays':30}, RotateImmediately=True).
5. logs FilterLogEvents(logGroupName='/aws/lambda/<fail function>', filterPattern='"SIM2REAL_STEP"') repeatedly — on AWS the steps createSecret, setSecret, testSecret appear and finishSecret never does; on the emulator no event ever appears.
6. secretsmanager CancelRotateSecret, then RotateSecret with the passing function ARN and poll GetSecretValue for a VersionId different from the original — on AWS it is promoted and the value starts with the marker the function generated; on the emulator it never changes.
