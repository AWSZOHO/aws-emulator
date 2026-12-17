Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__codedeploy__lambda.deploy-lambda-alias-codedeploy-canary-update-shifts-ten-percent-then-completes cloudformation__codedeploy__lambda.deploy-lambda-alias-update-policy-missing-deployment-group-rolls-back-rejected
Issue-Key: cloudformation__codedeploy__lambda.deploy-lambda-alias-codedeploy-canary-update-shifts-ten-percent-then-completes|until#16|AssertionError|raise AssertionError(f"not settled after {timeout_s:.0f}s: {result!r}")
Issue-Key: cloudformation__codedeploy__lambda.deploy-lambda-alias-update-policy-missing-deployment-group-rolls-back-rejected|run#17|AssertionError|assert len(shipped) == 1 and _DEPLOYMENT_ID.match(shipped[0]), f"control ran {shipped!r}"
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.codedeploy#CodeDeploy_20141006 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: e6bdf7bc09e99b7ec9f685bb2db162498aca3371

# A Lambda alias UpdatePolicy CodeDeployLambdaAliasUpdate neither runs a CodeDeploy deployment nor rolls the stack back when the deployment group is missing (2 causes)

> _Note: this issue was identified against the code base at commit `e6bdf7bc09e99b7ec9f685bb2db162498aca3371`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
This bundle has 2 net-new root causes. Both must be closed before submitting.

Cause 1 of 2 — a stack update that changes an aliased Lambda version moves the alias itself instead of handing the shift to CodeDeploy.
AWS: recorded behavior for CloudFormation's UpdatePolicy CodeDeployLambdaAliasUpdate on AWS::Lambda::Alias. When the alias's FunctionVersion changes, CloudFormation creates a deployment in the named CodeDeploy deployment group and the alias is shifted by that deployment: while the canary runs, GetAlias reads the OLD FunctionVersion with RoutingConfig.AdditionalVersionWeights = {<new version>: <canary fraction>}, and only after the canary interval does the alias settle on the new version with no RoutingConfig; the stack reaches UPDATE_COMPLETE after the deployment succeeds.
Emulator: the alias reads the new version ('2') with an EMPTY routing configuration ({}) for the whole wait and never passes through a weighted state — the check polls for a settled canary for 563s and never sees one. No CodeDeploy deployment is created.
Why: the canary is the whole point of the update policy; a client validating a ten-percent shift (or any gradual roll-out) observes an instantaneous cut-over and cannot test its rollback path.
Fix: the AWS::Lambda::Alias resource handler's UpdatePolicy support — create the CodeDeploy deployment and let it drive the alias, rather than writing the alias directly.
Traces: cloudformation__codedeploy__lambda.deploy-lambda-alias-codedeploy-canary-update-shifts-ten-percent-then-completes.

Cause 2 of 2 — an alias update policy naming a deployment group that does not exist neither runs nor fails the deployment.
AWS: recorded behavior. The positive control of the same scenario runs exactly one CodeDeploy deployment for the healthy template; when the UpdatePolicy names a deployment group that does not exist, the resource update fails and the stack rolls back, so the stack's deployment list is observable (the control's deployment) and the failing update adds none.
Emulator: the control update ran no deployment at all ('control ran []'), so the stack never exercises CodeDeploy and the missing-deployment-group condition is never detected either.
Why: a client cannot distinguish a correctly configured update policy from one pointing at a non-existent deployment group — both silently succeed.
Fix: same component as cause 1, plus the handler's validation that the UpdatePolicy's application/deployment group exist before the alias is updated.
Traces: cloudformation__codedeploy__lambda.deploy-lambda-alias-update-policy-missing-deployment-group-rolls-back-rejected.

## Evidence
Replayed the behavioral suite against the booted emulator: service cloudformation__codedeploy__lambda 0/2.

Cause 1: AssertionError "not settled after 563s: ('2', {})" — the alias read (version, RoutingConfig) stayed ('2', {}) instead of passing through the old version with AdditionalVersionWeights and then settling.

Cause 2: AssertionError 'control ran []' — the list of CodeDeploy deployments the control stack update produced was empty; expected exactly one.

## Steps to Reproduce
1. Boot the emulator; point cloudformation, lambda and codedeploy SDK clients at it.
2. Cause 1: deploy a stack with a function, an AWS::Lambda::Alias with UpdatePolicy CodeDeployLambdaAliasUpdate (canary 10% then the rest) and a CodeDeploy application/deployment group; update the stack so the alias version changes. Expect GetAlias to read the old version with AdditionalVersionWeights {new: 0.1} during the canary, then settle on the new version; observe ('2', {}) immediately and no deployment.
3. Cause 2: repeat with the UpdatePolicy naming a deployment group that does not exist. Expect the control update to run one deployment and the broken one to roll the stack back; observe no deployments at all.
4. Re-replay the checks in trace_ids.
