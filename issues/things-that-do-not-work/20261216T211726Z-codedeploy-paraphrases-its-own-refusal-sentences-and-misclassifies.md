Issue-Source: trace-sweep-divergence
Issue-Trace: codedeploy-continue-deployment-wait-type-enum-refusal
Issue-Step: task#15
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codedeploy-continue-deployment-wait-type-enum-refusal codedeploy-batch-get-deployment-groups-application-name-length-edge codedeploy-batch-get-deployment-groups-application-name-pattern-edge codedeploy-batch-get-deployment-targets-id-count-limit codedeploy-list-deployment-targets-filter-key-enum-refusal
Issue-Shape-Id: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Key: codedeploy|ContinueDeployment|4xx->4xx|$.__type
Issue-Key: codedeploy|BatchGetDeploymentGroups|4xx->4xx|$.message
Issue-Key: codedeploy|BatchGetDeploymentTargets|4xx->4xx|$.message
Issue-Key: codedeploy|ListDeploymentTargets|4xx->4xx|$.message
Issue-Related: 20261216T211726Z-codedeploy-enum-member-refusals-return-generic-framework-validation.md
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Commit: d34b5b5da31b5b49e51c4b081363ade26a1a1fe2

# CodeDeploy paraphrases its own refusal sentences and misclassifies a deployment-state refusal

> _Note: this issue was identified against the code base at commit `d34b5b5da31b5b49e51c4b081363ade26a1a1fe2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ContinueDeployment

## Description
This bundle has 4 causes, all one shared fault: for refusals the emulator already detects and already answers 400, it writes its own paraphrase of the message instead of the sentence CodeDeploy words, and in one cause it also picks the wrong modeled error class. These are not the generic Smithy constraint reports covered by the enum-refusal and name-refusal bundles — here the emulator has a hand-written message that simply does not match AWS's. All four must be closed.

Cause 1 of 4 — ContinueDeployment on a deployment that is not in progress: wrong error CODE and wrong message. AWS: Smithy ContinueDeployment binds both InvalidDeploymentStatusException and InvalidDeploymentWaitTypeException (both errorKind client, httpError 400), and InvalidDeploymentStatusException is documented as 'The specified deployment status doesn't exist or cannot be determined.' When the named deployment is not in the InProgress state for the requested wait type, AWS refuses 400 with __type InvalidDeploymentStatusException and message 'Deployment is not in InProgress state for continueDeployment operation on <deploymentWaitType>' — fixed text with the request's deploymentWaitType appended. The wait type itself is valid, so InvalidDeploymentWaitTypeException ('The wait type is invalid.') is the wrong class for this condition. Emulator: 400 with __type 'InvalidDeploymentWaitTypeException' and 'The deployment <deploymentId> does not terminate the instances of its original environment, so it has no TERMINATION_WAIT to continue past'. Fix: the ContinueDeployment handler — order the deployment-state check before the wait-type check and raise InvalidDeploymentStatusException with the service's sentence. Traces: codedeploy-continue-deployment-wait-type-enum-refusal#task#15 (cluster also covers that fixture's task#18).

Cause 2 of 4 — BatchGetDeploymentGroups for a non-existent application. AWS: Smithy BatchGetDeploymentGroups takes @required applicationName -> ApplicationName and binds ApplicationDoesNotExistException (client, 400). When no application matches, AWS refuses 400 with message 'Applications not found for <accountId>' — fixed text 'Applications not found for ' plus the CALLER'S ACCOUNT ID, not the application name: the batch form reports against the account, so the request's applicationName must not appear in the message. Emulator: 400 with 'No application found for name: <applicationName>', i.e. the singular GetApplication-style sentence with the name echoed back. Fix: the BatchGetDeploymentGroups handler's not-found path. Traces: codedeploy-batch-get-deployment-groups-application-name-length-edge#task#1 (cluster also covers codedeploy-batch-get-deployment-groups-application-name-pattern-edge#task#1).

Cause 3 of 4 — BatchGetDeploymentTargets with more target ids than the batch allows. AWS: Smithy BatchGetDeploymentTargets.targetIds is @required -> TargetIdList, and the operation binds DeploymentTargetListSizeExceededException (client, 400). Over the batch limit, AWS refuses 400 with message 'Number of targetIds in DeploymentTargetIdList must not exceed max size of 25' — fixed text naming the input member ('targetIds'), the service's list shape ('DeploymentTargetIdList') and the limit 25; the number actually submitted does NOT appear. Emulator: 400 with 'The maximum number of deployment target IDs you can specify is 25, but <n> were specified', which both rewords the sentence and adds a submitted count AWS never reports. Fix: the BatchGetDeploymentTargets input validation. Traces: codedeploy-batch-get-deployment-targets-id-count-limit#task#18.

Cause 4 of 4 — ListDeploymentTargets with an unknown target filter name. AWS: Smithy ListDeploymentTargets.targetFilters -> TargetFilters map keyed by TargetFilterName (TargetStatus, ServerInstanceLabel), and the operation binds InvalidTargetFilterNameException (client, 400). An unknown filter key is refused 400 with message '<name> is not a valid target filter name.' — the submitted key leads the sentence and the fixed text is ' is not a valid target filter name.' including the trailing period. Emulator: 400 with 'The target filter name is invalid: <name>' — the same facts in the emulator's own wording. Fix: the ListDeploymentTargets input validation. Traces: codedeploy-list-deployment-targets-filter-key-enum-refusal#task#14 (cluster also covers that fixture's task#15 and task#16).

Why (all four): the error code and the message text are part of the API contract. Cause 1 makes a client branching on __type treat a transient state problem (the deployment is not InProgress) as a malformed request, so retry and wait logic keyed on InvalidDeploymentStatusException never fires. Causes 2-4 break any client, test or log scraper that matches CodeDeploy's documented sentences, and cause 2 additionally discloses the wrong subject — AWS reports the account, the emulator reports the name the caller supplied.

Fix (all four): the codedeploy service in services/service-com-amazonaws-codedeploy-codedeploy-20141006 — correct the refusal messages these four handlers emit to CodeDeploy's own templates, and in cause 1 correct the error class and the order in which the deployment-state and wait-type checks run.

## Evidence
Replayed corpus simparity-wire-aws-v1 against the booted emulator (emulator_up=true, 1162 steps, 72 mismatched). 4 clusters, all service=codedeploy, verdict=mismatch, expected status 400 and observed status 400 in every cause.

Cause 1 ContinueDeployment (codedeploy-continue-deployment-wait-type-enum-refusal#task#15, 2 steps affected): $.__type expected 'InvalidDeploymentStatusException', got 'InvalidDeploymentWaitTypeException'; $.message expected 'Deployment is not in InProgress state for continueDeployment operation on TERMINATION_WAIT', got 'The deployment d-DCWSJIO8P does not terminate the instances of its original environment, so it has no TERMINATION_WAIT to continue past' (the d-... id is this run's generated deployment id).

Cause 2 BatchGetDeploymentGroups (codedeploy-batch-get-deployment-groups-application-name-length-edge#task#1, 2 steps): $.message expected 'Applications not found for 000000000000' (the digits are the caller's account id), got 'No application found for name: sim2real-probe-codedeploy-name-edge-13bc6aecd261f84dd685753047fa2f90a27601d847d7d50eb7c5923a069c6668' (the name is this run's generated probe value).

Cause 3 BatchGetDeploymentTargets (codedeploy-batch-get-deployment-targets-id-count-limit#task#18): $.message expected 'Number of targetIds in DeploymentTargetIdList must not exceed max size of 25', got 'The maximum number of deployment target IDs you can specify is 25, but 26 were specified'.

Cause 4 ListDeploymentTargets (codedeploy-list-deployment-targets-filter-key-enum-refusal#task#14, 3 steps): $.message expected 'InstanceColor is not a valid target filter name.', got 'The target filter name is invalid: InstanceColor'.

## Steps to Reproduce
1. Boot the emulator and point an AWS SDK/CLI codedeploy client at it.
2. Cause 1: create and run a deployment that is not a blue/green deployment terminating its original environment, then ContinueDeployment(deploymentId=<id>, deploymentWaitType='TERMINATION_WAIT'). Expect 400 __type InvalidDeploymentStatusException / 'Deployment is not in InProgress state for continueDeployment operation on TERMINATION_WAIT'; observe InvalidDeploymentWaitTypeException with the emulator's own sentence.
3. Cause 2: BatchGetDeploymentGroups(applicationName=<a name no application uses>, deploymentGroupNames=['g']). Expect 400 ApplicationDoesNotExistException / 'Applications not found for <accountId>'; observe 'No application found for name: <applicationName>'.
4. Cause 3: BatchGetDeploymentTargets(deploymentId=<id>, targetIds=[26 ids]). Expect 400 / 'Number of targetIds in DeploymentTargetIdList must not exceed max size of 25'.
5. Cause 4: ListDeploymentTargets(deploymentId=<id>, targetFilters={'InstanceColor':['Blue']}). Expect 400 InvalidTargetFilterNameException / 'InstanceColor is not a valid target filter name.'.
6. Re-replay the fixtures in Issue-Trace/Issue-Step and Issue-Trace-Ids to confirm all four.
