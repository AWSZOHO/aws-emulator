Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig__lambda.lambda-validator-running-past-fifteen-seconds-validation-rejected appconfig__lambda.start-deployment-with-a-validator-function-that-does-not-exist-rejected appconfig__lambda.lambda-validator-without-appconfig-invoke-grant-deployment-rejected appconfig__lambda.validate-configuration-without-appconfig-invoke-grant-rejected appconfig__lambda.start-deployment-by-version-label-runs-the-validator-on-the-labelled-version
Issue-Key: appconfig__lambda.lambda-validator-running-past-fifteen-seconds-validation-rejected|run#20|AssertionError|assert got == ("BadRequestException", overran), (
Issue-Key: appconfig__lambda.start-deployment-with-a-validator-function-that-does-not-exist-rejected|run#29|AssertionError|assert got == ("BadRequestException", denial), (
Issue-Key: appconfig__lambda.lambda-validator-without-appconfig-invoke-grant-deployment-rejected|_refusal#18|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Key: appconfig__lambda.validate-configuration-without-appconfig-invoke-grant-rejected|_refusal#16|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Key: appconfig__lambda.start-deployment-by-version-label-runs-the-validator-on-the-labelled-version|run#31|AssertionError|assert summary == ("COMPLETE", str(numbers["cleared"]), "cleared"), (
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.lambda#AWSGirApiService
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# appconfig__lambda: LAMBDA-validator refusals are emulator-worded, the function's resource policy is never consulted, and a deployment by version label is recorded at the label (3 causes)

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDeployment, ValidateConfiguration

## Description
Three net-new root causes under `### appconfig__lambda`.

Cause 1 of 3: the message AppConfig returns when a LAMBDA validator fails is emulator-authored.
AWS: both recorded refusals are 400 BadRequestException whose message begins with the fixed text "Error when calling lambda function <function ARN>. " and continues with the per-class clause:
  - validator exceeded the 15-second budget: "Execution did not complete before the validator timeout of 15000 milliseconds." (fixed text, including the literal 15000 ms budget);
  - AppConfig cannot invoke the function (here, the function does not exist): "Access denied. Please supply appconfig.amazonaws.com with resource permissions to lambda function" (fixed text).
The only variable is the function ARN, taken from the profile's validator Content.
Emulator: the same code and status but a wholly different sentence — "Configuration version '<n>' of configuration profile '<id>' did not pass the LAMBDA validator: the function <arn> did not answer the invocation in time", and "...did not pass the LAMBDA validator: error invoking <arn>: ResourceNotFoundException: Function not found: <arn>:$LATEST". It also leaks the configuration version and profile id, which AWS's message does not carry, and relays the raw Lambda exception.
Why: callers that match on "Error when calling lambda function" (or distinguish the timeout clause from the access-denied clause to decide whether to retry) cannot classify the failure, and a missing function is reported as a Lambda not-found rather than as AppConfig's invoke-permission class.
Fix: the LAMBDA-validator failure message in the deployment/validation path of StartDeployment and ValidateConfiguration.
Traces: appconfig__lambda.lambda-validator-running-past-fifteen-seconds-validation-rejected, appconfig__lambda.start-deployment-with-a-validator-function-that-does-not-exist-rejected.

Cause 2 of 3: the validator function's resource policy is never consulted, so a function with no appconfig.amazonaws.com invoke grant validates successfully.
AWS: recorded behavior only — AppConfig invokes the validator as the service principal appconfig.amazonaws.com, so when the function's resource policy carries no lambda:InvokeFunction grant for that principal both StartDeployment and ValidateConfiguration are refused; they only succeed once the grant is added.
Emulator: StartDeployment returns 201 with State COMPLETE, and ValidateConfiguration returns HTTP 204 (success).
Why: a caller rehearsing the permission wiring gets a false pass — a deployment that AWS would refuse is reported delivered, and the "validated" verdict is meaningless because the validator was invoked outside the permission model.
Fix: the validator-invocation path (StartDeployment and ValidateConfiguration handlers) must evaluate the Lambda function's resource policy for appconfig.amazonaws.com and refuse when no grant exists.
Traces: appconfig__lambda.lambda-validator-without-appconfig-invoke-grant-deployment-rejected, appconfig__lambda.validate-configuration-without-appconfig-invoke-grant-rejected.

Cause 3 of 3: StartDeployment by VersionLabel records the label as the ConfigurationVersion instead of resolving it to the hosted version number.
AWS: `StartDeploymentRequest$ConfigurationVersion` accepts a hosted version's VersionLabel; the resulting Deployment reports the resolved NUMBER in ConfigurationVersion and the label in the modeled `Deployment$VersionLabel`, and the LAMBDA validator runs against the labelled version's bytes.
Emulator: the finished deployment reads back ('COMPLETE', 'cleared', 'cleared') — ConfigurationVersion is the label string, not the number it names.
Why: a client cannot tell which version was deployed; anything that compares ConfigurationVersion against a hosted version number (or re-deploys that number) breaks.
Fix: StartDeployment's handler must resolve a VersionLabel to its version number and populate Deployment$VersionLabel.
Traces: appconfig__lambda.start-deployment-by-version-label-runs-the-validator-on-the-labelled-version.

Cause 3 is the same defect the issue filed under `### appconfig` reports for deployment-by-version-label-serves-the-labelled-version; the checks differ, so both lists must be re-replayed.

## Evidence
Cause 1:
  "AssertionError: validating the version whose validator runs 20 s returned ('BadRequestException', \"Configuration version '2' of configuration profile '<id>' did not pass the LAMBDA validator: the function <arn> did not answer the invocation in time\")" — expected ('BadRequestException', 'Error when calling lambda function <arn>. Execution did not complete before the validator timeout of 15000 milliseconds.').
  "AssertionError: a validator naming a function that does not exist gave ('BadRequestException', \"Configuration version '1' of configuration profile '<id>' did not pass the LAMBDA validator: error invoking <arn>: ResourceNotFoundException: Function not found: <arn>:$LATEST\")" — expected ('BadRequestException', 'Error when calling lambda function <arn>. Access denied. Please supply appconfig.amazonaws.com with resource permissions to lambda function').

Cause 2:
  "AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'DeploymentNumber': 1, 'State': 'COMPLETE', ...}"
  "AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 204, ...}}"

Cause 3:
  "AssertionError: the deployment of the cleared label reads back as ('COMPLETE', 'cleared', 'cleared')" — expected ('COMPLETE', '<the labelled version number>', 'cleared').

Smithy: ValidateConfiguration is POST /applications/{ApplicationId}/configurationprofiles/{ConfigurationProfileId}/validators with success code 204 and errors {BadRequestException 400, InternalServerException 500, ResourceNotFoundException 404}; StartDeployment output carries VersionLabel (@pattern [^0-9]).

## Steps to Reproduce
Cause 1: create a hosted profile with a LAMBDA validator pointing at (a) a function that sleeps 20 s and (b) a function ARN that does not exist; call ValidateConfiguration / StartDeployment and compare the BadRequestException message with AWS's "Error when calling lambda function <arn>. ..." form.
Cause 2: create a validator function WITHOUT a lambda:AddPermission grant for appconfig.amazonaws.com; StartDeployment (201 COMPLETE) and ValidateConfiguration (204) both succeed instead of being refused.
Cause 3: CreateHostedConfigurationVersion with VersionLabel='cleared', then StartDeployment with ConfigurationVersion='cleared'; GetDeployment reports ConfigurationVersion 'cleared' instead of the version number.
