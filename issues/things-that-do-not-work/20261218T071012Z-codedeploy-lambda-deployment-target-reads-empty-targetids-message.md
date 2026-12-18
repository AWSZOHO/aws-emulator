Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codedeploy.lambda-batch-get-deployment-targets-empty-id-list-rejected codedeploy.lambda-deployment-target-bare-function-name-rejected codedeploy.lambda-deployment-targets-instance-label-filter-rejected
Issue-Shape-Id: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Key: codedeploy.lambda-batch-get-deployment-targets-empty-id-list-rejected|run#30|AssertionError|assert got == ("DeploymentTargetIdRequiredException", "At least one Target Id is required"), (
Issue-Key: codedeploy.lambda-deployment-target-bare-function-name-rejected|run#32|AssertionError|assert got == ("InvalidInstanceNameException",
Issue-Key: codedeploy.lambda-deployment-targets-instance-label-filter-rejected|_error#31|AssertionError|raise AssertionError(f"expected a refusal, but the call returned {result!r}")
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Commit: 04e507174d343e8cb8f2435a5bfb284d0d931742

# CodeDeploy Lambda deployment-target reads: empty targetIds message reworded, a malformed target id is reported as not-found, and an instance-label filter AWS refuses is served (3 causes)

> _Note: this issue was identified against the code base at commit `04e507174d343e8cb8f2435a5bfb284d0d931742`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDeploymentTargets

## Description
This bundle has 3 net-new root causes in the codedeploy service, all on the Lambda deployment-target read surface. All three must be closed before submitting.

SHARED AWS GROUNDING. Smithy services/service-com-amazonaws-codedeploy-codedeploy-20141006/smithy-model/com-amazonaws-codedeploy-codedeploy-20141006.json (com.amazonaws.codedeploy#CodeDeploy_20141006). Every error named below is bound to its operation in that model, errorKind client, httpError 400.

Cause 1 of 3 — BatchGetDeploymentTargets with an empty targetIds list is refused with the emulator's own sentence.
AWS: Smithy BatchGetDeploymentTargets.targetIds is @required (TargetIdList) and the operation binds DeploymentTargetIdRequiredException (client, 400, doc: 'A deployment target ID was not provided.'). An empty targetIds list is refused 400 DeploymentTargetIdRequiredException with the message 'At least one Target Id is required' — entirely fixed text, no interpolation (the same batch-vs-single wording distinction CodeDeploy draws elsewhere: 'At least one <thing> is required' for batch forms).
Emulator: 400 DeploymentTargetIdRequiredException with 'Deployment target ID is missing' — the status and error class are right, the sentence is the emulator's singular-form paraphrase.
Why: the message is part of the contract; a client or recorded test that string-matches CodeDeploy's batch sentence does not match, and the batch/single distinction AWS makes is lost. (Related but NOT covering this operation: the resolved issue 20261209T141401Z-codedeploy-required-input-and-filter-refusals-carry-reworded.md corrected the same class of wording for BatchGetDeployments/BatchGetDeploymentGroups/GetDeployment and never claimed BatchGetDeploymentTargets.)
Fix: the BatchGetDeploymentTargets handler's targetIds validation message.
Traces: codedeploy.lambda-batch-get-deployment-targets-empty-id-list-rejected.

Cause 2 of 3 — GetDeploymentTarget classifies a MALFORMED Lambda target id (a bare function name) as a lookup miss.
AWS: Smithy GetDeploymentTarget binds both DeploymentTargetDoesNotExistException and InvalidInstanceNameException (client, 400). For a Lambda deployment the target id must have the form '<function-name>:<alias-name>'; a bare function name fails the SHAPE check, so it is refused 400 with __type InvalidInstanceNameException and the message 'Invalid id <targetId> for Lambda deployment, valid Id should be in format <function-name>:<alias-name>' — fixed text 'Invalid id ' / ' for Lambda deployment, valid Id should be in format <function-name>:<alias-name>', with the one variable part being the targetId copied from the request. The alias-qualified id of the same function is served normally.
Emulator: 400 DeploymentTargetDoesNotExistException with 'The target <functionArn> is not part of deployment <deploymentId>' — it resolves the bare name to a function ARN and reports a not-found instead of a format error, so the shape rule is never reported.
Why: a client that branches on InvalidInstanceNameException to tell 'you passed the wrong id format' from 'this target is not in this deployment' takes the wrong branch, and the user is told their target is absent rather than mis-shaped. Note the resolved issue 20261209T141401Z-codedeploy-refusals-report-the-wrong-modeled-exception-type.md required the opposite direction for this same handler (a correctly shaped but foreign id must be DeploymentTargetDoesNotExistException); the handler now answers that class for every id, so the format branch is gone. AWS refuses here too, so this is a wrong classification, not a wrongly refused call. (Also related, different condition: open issue 20261216T215331Z-codedeploy-sns-sqs-getdeploymenttarget-refuses-the-lambda-alias.md.)
Fix: the GetDeploymentTarget handler's target-id resolution for Lambda deployments — run the '<function-name>:<alias-name>' shape check first and raise InvalidInstanceNameException, falling through to the not-found error only for correctly shaped ids.
Traces: codedeploy.lambda-deployment-target-bare-function-name-rejected.

Cause 3 of 3 — ListDeploymentTargets serves a ServerInstanceLabel filter on a Lambda deployment instead of refusing it.
AWS: Smithy ListDeploymentTargets.targetFilters -> TargetFilters, a map keyed by TargetFilterName (values: TargetStatus, ServerInstanceLabel), and the operation binds InvalidDeploymentInstanceTypeException (client, 400, doc: 'An instance type was specified for an in-place deployment. Instance types are supported for blue/green deployments only.'). ServerInstanceLabel describes EC2/on-premises instance types, so on a Lambda-platform deployment the filter is refused 400 InvalidDeploymentInstanceTypeException with the message 'Instance type filter is not supported for LAMBDA deployment.' — fixed text; the compute platform name is the only variable part. A TargetStatus filter on the same deployment is served.
Emulator: HTTP 200 with {'targetIds': []} — the filter name is accepted and silently matches nothing.
Why: a request AWS rejects is accepted, and the empty list is indistinguishable from 'no target has that label', so a client filtering Lambda targets by instance label gets a plausible but wrong answer instead of the error that tells it the filter does not apply to this compute platform; a negative test passes against the emulator and fails against AWS.
Fix: the ListDeploymentTargets handler's targetFilters validation — reject ServerInstanceLabel when the deployment's compute platform is not EC2/On-Premises, before filtering.
Traces: codedeploy.lambda-deployment-targets-instance-label-filter-rejected.

## Evidence
Replayed the behavioral suite (simparity-behavioral-aws-v1) against the booted emulator: 184/235 passed; service codedeploy 164/187 with 23 failures, of which these three are the only ones not already filed or owned by an open issue.

Cause 1 (codedeploy.lambda-batch-get-deployment-targets-empty-id-list-rejected): after a Succeeded Lambda deployment, BatchGetDeploymentTargets(deploymentId=<d>, targetIds=[]) answered ('DeploymentTargetIdRequiredException', 'Deployment target ID is missing'); the check asserts ('DeploymentTargetIdRequiredException', 'At least one Target Id is required'). AssertionError: "an empty targetIds list: ('DeploymentTargetIdRequiredException', 'Deployment target ID is missing')". The same deployment's alias-qualified single-id batch was served correctly.

Cause 2 (codedeploy.lambda-deployment-target-bare-function-name-rejected): GetDeploymentTarget(deploymentId=<d>, targetId='<functionName>') answered ('DeploymentTargetDoesNotExistException', 'The target arn:aws:lambda:<region>:<account>:function:<functionName> is not part of deployment <deploymentId>'); expected ('InvalidInstanceNameException', 'Invalid id <functionName> for Lambda deployment, valid Id should be in format <function-name>:<alias-name>'). AssertionError: "a bare function name: ('DeploymentTargetDoesNotExistException', 'The target arn:aws:lambda:us-west-2:000000000000:function:sim2real-cdbn-fn-99e5bb57147b is not part of deployment d-RCLCUSII9')" — the function name, account, region and deployment id are per-run values filling the template. The preceding read of '<functionName>:live' returned the LambdaTarget correctly.

Cause 3 (codedeploy.lambda-deployment-targets-instance-label-filter-rejected): ListDeploymentTargets(deploymentId=<d>, targetFilters={'ServerInstanceLabel': ['Blue']}) returned HTTP 200 {'targetIds': []}; expected 400 ('InvalidDeploymentInstanceTypeException', 'Instance type filter is not supported for LAMBDA deployment.'). AssertionError: "expected a refusal, but the call returned {'targetIds': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}". The TargetStatus filters on the same deployment ('Succeeded' -> ['<fn>:live'], 'Failed' -> []) were served correctly, so only the filter-name/compute-platform gate is missing.

## Steps to Reproduce
1. Boot the emulator and point an AWS SDK/CLI codedeploy client at it (plus iam and lambda for setup).
2. Create a Lambda function with two published versions and an alias 'live' on version 1; create a CodeDeploy application with computePlatform='Lambda' and a deployment group with deploymentConfigName='CodeDeployDefault.LambdaAllAtOnce' and deploymentStyle={deploymentType:'BLUE_GREEN', deploymentOption:'WITH_TRAFFIC_CONTROL'}.
3. CreateDeployment with an AppSpec shifting the alias from version 1 to 2 and wait for status 'Succeeded'.
4. Cause 1: BatchGetDeploymentTargets(deploymentId=<d>, targetIds=[]) -> expect 400 DeploymentTargetIdRequiredException with 'At least one Target Id is required'; observe 'Deployment target ID is missing'.
5. Cause 2: GetDeploymentTarget(deploymentId=<d>, targetId='<functionName>') with NO ':<alias>' suffix -> expect 400 InvalidInstanceNameException with 'Invalid id <functionName> for Lambda deployment, valid Id should be in format <function-name>:<alias-name>'; observe DeploymentTargetDoesNotExistException naming the function ARN. GetDeploymentTarget with '<functionName>:live' must still return the LambdaTarget.
6. Cause 3: ListDeploymentTargets(deploymentId=<d>, targetFilters={'ServerInstanceLabel':['Blue']}) -> expect 400 InvalidDeploymentInstanceTypeException with 'Instance type filter is not supported for LAMBDA deployment.'; observe HTTP 200 with targetIds=[]. A TargetStatus filter on the same deployment must keep working.
7. Re-replay the checks in trace_ids.
