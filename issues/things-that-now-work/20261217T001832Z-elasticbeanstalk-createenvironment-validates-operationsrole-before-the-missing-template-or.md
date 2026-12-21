Issue-Source: trace-sweep-divergence
Issue-Trace: create-environment-operations-role-length-limit
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-environment-operations-role-length-limit
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk|CreateEnvironment|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: elasticbeanstalk|CreateEnvironment|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# CreateEnvironment validates OperationsRole before the missing template or solution stack check

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEnvironment

## Description
1 cause.

Cause 1 of 1 — CreateEnvironment reports the wrong error, with the wrong code, when the request both omits the platform selector and carries an unusable OperationsRole.
AWS: Smithy: CreateEnvironment requires ApplicationName and takes the mutually-exclusive platform selectors TemplateName (ConfigurationTemplateName @length 1..100), SolutionStackName and PlatformArn, plus OperationsRole (@length 1..256); its modelled errors are only InsufficientPrivilegesException (403) and TooManyEnvironmentsException (400), so both rejections below are the service-common 400 family. Recorded behavior: when none of TemplateName/SolutionStackName/PlatformArn is supplied, AWS answers HTTP 400 with Error.Type='Sender', Error.Code='MissingParameter' and the fixed Error.Message "You must specify either Configuration Template name or Solution Stack name." — a wholly fixed string with no values interpolated from the request. That check runs before any validation of OperationsRole.
Emulator: HTTP 400 but with Error.Code='InvalidParameterValue' and Error.Message "Operations role ARN '<operationsRole>' isn't valid. Specify an existing IAM role." — the OperationsRole check is evaluated first, so the missing platform selector is never reported. (The message template itself — fixed text "Operations role ARN '" ... "' isn't valid. Specify an existing IAM role." with the request's OperationsRole interpolated — is the right text for its own condition; what diverges is which condition is reported and therefore the error code.)
Why: MissingParameter and InvalidParameterValue are different classes of fault with different remedies. A client told its OperationsRole is invalid will keep fixing the role ARN while the real problem — no TemplateName, SolutionStackName or PlatformArn in the request — persists, so the call never succeeds. SDK retry/classification layers that treat MissingParameter as a non-retryable request-shape error also see the wrong classification.
Fix: the CreateEnvironment handler's validation ordering — the platform-selector presence check (MissingParameter) must precede OperationsRole resolution.
Traces: create-environment-operations-role-length-limit#task#2.

## Evidence
HTTP 400 vs 400, body diverges:
$.ErrorResponse.Error.Code: expected 'MissingParameter', got 'InvalidParameterValue'.
$.ErrorResponse.Error.Message: expected "You must specify either Configuration Template name or Solution Stack name.", got "Operations role ARN 'arn:aws:iam::<account>:role/<very long role path>' isn't valid. Specify an existing IAM role."
Fixed vs variable text: the expected message is entirely fixed text with nothing taken from the request; the emulator's message interpolates the request's OperationsRole between "Operations role ARN '" and "' isn't valid. Specify an existing IAM role.".
Smithy: CreateEnvironment input {ApplicationName @required @length 1..100, TemplateName @length 1..100, SolutionStackName, PlatformArn, OperationsRole @length 1..256}; errors = [InsufficientPrivilegesException(403), TooManyEnvironmentsException(400)].

## Steps to Reproduce
1. Replay fixture create-environment-operations-role-length-limit, step task#2 — CreateEnvironment with a valid ApplicationName, an OperationsRole ARN that does not resolve, and none of TemplateName / SolutionStackName / PlatformArn.
2. Observe Error.Code='InvalidParameterValue' with the operations-role message instead of Error.Code='MissingParameter' with "You must specify either Configuration Template name or Solution Stack name.".
3. Repeat with a resolvable OperationsRole and still no platform selector to confirm the MissingParameter path exists but is unreachable when OperationsRole is also bad.
