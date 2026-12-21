Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codedeploy.delete-deployment-group-removes-launch-and-termination-hooks codedeploy.update-deployment-group-auto-scaling-list-moves-and-removes-launch-hook codedeploy.update-deployment-group-missing-asg-rejected-and-launch-hook-kept codedeploy.update-deployment-group-same-asg-reinstalls-removed-launch-hook codedeploy.create-deployment-group-fourth-ec2-tag-group-rejected codedeploy.update-deployment-group-fourth-ec2-tag-group-rejected codedeploy.hook-status-nonterminal-values-rejected-until-succeeded codedeploy.hook-status-for-execution-id-not-issued-rejected-and-traffic-held codedeploy.lambda-deployment-targets-instance-label-filter-rejected codedeploy.lambda-batch-get-deployment-targets-returns-only-known-ids codedeploy.lambda-batch-get-deployment-targets-empty-id-list-rejected codedeploy.batch-get-application-revisions-over-100-locations-rejected codedeploy.batch-get-deployment-instances-over-100-ids-rejected codedeploy.batch-get-deployment-targets-unknown-host-rejected codedeploy.copy-auto-scaling-group-without-a-group-rejected codedeploy.create-deployment-restart-mode-on-lambda-group-rejected
Issue-Shape-Id: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Key: codedeploy.delete-deployment-group-removes-launch-and-termination-hooks|run#19|AssertionError|assert isinstance(launch_hook, str) and launch_hook, f"no launch hook recorded: {listed!r}"
Issue-Key: codedeploy.update-deployment-group-auto-scaling-list-moves-and-removes-launch-hook|run#17|AssertionError|assert isinstance(first_hook, str) and first_hook, f"no launch hook recorded: {listed!r}"
Issue-Key: codedeploy.update-deployment-group-missing-asg-rejected-and-launch-hook-kept|run#19|AssertionError|assert isinstance(installed, str) and installed, f"no launch hook recorded: {entries!r}"
Issue-Key: codedeploy.update-deployment-group-same-asg-reinstalls-removed-launch-hook|run#18|AssertionError|assert isinstance(installed, str) and installed, f"no launch hook recorded: {entries!r}"
Issue-Key: codedeploy.create-deployment-group-fourth-ec2-tag-group-rejected|run#13|AssertionError|assert refused == ("TagSetListLimitExceededException", _LIMIT_MESSAGE), (
Issue-Key: codedeploy.update-deployment-group-fourth-ec2-tag-group-rejected|run#11|AssertionError|assert refused == ("TagSetListLimitExceededException", _LIMIT_MESSAGE), (
Issue-Key: codedeploy.hook-status-nonterminal-values-rejected-until-succeeded|run#30|AssertionError|assert got == ("InvalidLifecycleEventHookExecutionStatusException",
Issue-Key: codedeploy|PutLifecycleEventHookExecutionStatus|LifecycleEventAlreadyCompletedException
Issue-Key: codedeploy.lambda-deployment-targets-instance-label-filter-rejected|run#28|AssertionError|assert matching == [target_id], f"a Succeeded filter listed {matching!r}"
Issue-Key: codedeploy|BatchGetDeploymentTargets|DeploymentTargetListSizeExceededException
Issue-Key: codedeploy|BatchGetDeploymentTargets|DeploymentTargetDoesNotExistException
Issue-Key: codedeploy|BatchGetApplicationRevisions|BatchLimitExceededException
Issue-Key: codedeploy.batch-get-deployment-instances-over-100-ids-rejected|_unretrieved#7|AssertionError|assert inner.startswith("[") and inner.endswith("]"), f"no bracketed id list in {message[:200]!r}"
Issue-Key: codedeploy.batch-get-deployment-targets-unknown-host-rejected|run#12|AssertionError|assert (code, message) == (
Issue-Key: codedeploy.copy-auto-scaling-group-without-a-group-rejected|_error#14|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: codedeploy.create-deployment-restart-mode-on-lambda-group-rejected|run#3|AssertionError|assert got == _REFUSAL, f"RESTART on a Lambda group gave {got!r}, expected {_REFUSAL!r}"
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Commit: e6bdf7bc09e99b7ec9f685bb2db162498aca3371

# CodeDeploy: missing Auto Scaling hooks, missing semantic refusals, wrong error classes/messages and Lambda targets keyed without their alias (10 causes)

> _Note: this issue was identified against the code base at commit `e6bdf7bc09e99b7ec9f685bb2db162498aca3371`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeploymentGroup

## Description
This bundle has 10 net-new root causes in the codedeploy service. All ten must be closed before submitting.

Cause 1 of 10 — no managed Auto Scaling lifecycle hook is installed or recorded for a deployment group.
AWS: Smithy CreateDeploymentGroup/UpdateDeploymentGroup take autoScalingGroups -> AutoScalingGroupNameList; GetDeploymentGroup returns deploymentGroupInfo.autoScalingGroups whose AutoScalingGroup member carries `name` AND `hook`; DeleteDeploymentGroup returns hooksNotCleanedUp. Recorded behavior: CodeDeploy installs one lifecycle hook per named Auto Scaling group, named `CodeDeploy-managed-automatic-launch-deployment-hook-<deploymentGroupName with non-alphanumerics removed>-<uuid>` (plus the termination hook when terminationHookEnabled is set), reports it in autoScalingGroups[].hook, moves/removes it as the list changes, and removes it on delete (answering hooksNotCleanedUp = []).
Emulator: autoScalingGroups entries carry only `name` (`[{'name': 'sim2real-cd-asg-...'}]`) and the Auto Scaling group holds no hook.
Why: clients cannot discover or clean up the managed hook, and instances launched by scaling are never deployed to.
Fix: the Create/Update/DeleteDeploymentGroup handlers and deployment-group state.
Traces: codedeploy.delete-deployment-group-removes-launch-and-termination-hooks, codedeploy.update-deployment-group-auto-scaling-list-moves-and-removes-launch-hook, codedeploy.update-deployment-group-missing-asg-rejected-and-launch-hook-kept, codedeploy.update-deployment-group-same-asg-reinstalls-removed-launch-hook.

Cause 2 of 10 — the tag-set limit refusal is worded by the emulator, not by CodeDeploy.
AWS: Smithy CreateDeploymentGroup/UpdateDeploymentGroup bind TagSetListLimitExceededException (client, 400). A fourth tag group in ec2TagSet.ec2TagSetList is refused 400 with the fixed sentence `The number of lists included in the tag set exceeded the maximum allowed limit of 3. Remove the excess lists from the request, and then try again.` (entirely fixed text; the submitted count does not appear).
Emulator: 400 TagSetListLimitExceededException with `The number of tag groups included in the tag set list exceeded the maximum allowed limit of 3` — the error class and status are right, the sentence is the emulator's paraphrase (it reuses the shape's doc string).
Why: clients and log scrapers matching CodeDeploy's sentence do not match, and the remediation clause is lost.
Fix: the ec2TagSet validation message in the CreateDeploymentGroup and UpdateDeploymentGroup handlers.
Traces: codedeploy.create-deployment-group-fourth-ec2-tag-group-rejected, codedeploy.update-deployment-group-fourth-ec2-tag-group-rejected.

Cause 3 of 10 — PutLifecycleEventHookExecutionStatus words the non-terminal-status refusal itself.
AWS: Smithy PutLifecycleEventHookExecutionStatus.status -> LifecycleEventStatus (Pending, InProgress, Succeeded, Failed, Skipped, Unknown) and binds InvalidLifecycleEventHookExecutionStatusException (client, 400). A status inside the enum but not terminal (Pending, InProgress, Unknown) is refused 400 with the message `Unsupported Container lifecycle event hook execution status <status>` — fixed text plus the status value from the request; the refusals leave the deployment running and the alias untouched.
Emulator: 400 InvalidLifecycleEventHookExecutionStatusException with `The lifecycle event hook execution status <status> is invalid: it should be Succeeded or Failed`.
Why: the message is part of the contract; a client matching CodeDeploy's sentence fails. (Related, but not the same replay key: the open issue 20261216T220230Z-codedeploy-lambda-sqs-putlifecycleeventhookexecutionstatus-refuses-an-out-of.md covers the OUT-OF-enum value only.)
Fix: the PutLifecycleEventHookExecutionStatus handler's status validation message.
Traces: codedeploy.hook-status-nonterminal-values-rejected-until-succeeded.

Cause 4 of 10 — a Lambda deployment's lifecycle events complete without the hook's report, so the issued execution id is refused.
AWS: Smithy PutLifecycleEventHookExecutionStatus binds LifecycleEventAlreadyCompletedException (client, 400) for a hook event that has already finished. Recorded behavior: a BeforeAllowTraffic hook holds the deployment — the alias stays on the current version with no RoutingConfig until the hook reports; a report carrying the execution id CodeDeploy issued to the hook is ACCEPTED (200, echoing lifecycleEventHookExecutionId), after which the deployment proceeds to Succeeded and the alias moves.
Emulator: the report with the issued execution id is refused 400 LifecycleEventAlreadyCompletedException `The lifecycle events of deployment <deploymentId> have already completed with it` — the emulator completes the lifecycle events on its own without waiting for the hook, so the legitimate report arrives too late.
Why: the entire pre-traffic hook gate is unenforceable: traffic shifts without the hook's approval, and the hook's own report errors out.
Fix: the deployment's lifecycle-event progression for Lambda deployments with Hooks — hold the hook event in a pending state until PutLifecycleEventHookExecutionStatus reports it.
Traces: codedeploy.hook-status-for-execution-id-not-issued-rejected-and-traffic-held.

Cause 5 of 10 — Lambda deployment targets are keyed by the bare function name instead of `<functionName>:<alias>`.
AWS: Smithy ListDeploymentTargets returns targetIds -> TargetIdList and BatchGetDeploymentTargets returns deploymentTargets -> DeploymentTargetList. Recorded behavior: for a Lambda deployment the target id is `<functionName>:<alias>`; ListDeploymentTargets lists that id (and a TargetStatus filter selects it); BatchGetDeploymentTargets answers a batch of a known and an unknown id with ONLY the known entry (deploymentTargetType LambdaTarget, lambdaTarget.targetId `<fn>:<alias>`, targetArn `<functionArn>:<alias>`, status, lambdaFunctionInfo {functionName, functionAlias, currentVersion, targetVersion}) rather than refusing, and a batch naming only a non-target answers deploymentTargets = [].
Emulator: ListDeploymentTargets lists the bare function name (`['sim2real-cdlf-fn-...']`), and BatchGetDeploymentTargets refuses alias-qualified ids 400 DeploymentTargetDoesNotExistException `The target <arn>:<alias> is not part of deployment <id>`, or 400 DeploymentTargetListSizeExceededException `The target list of an ECS or Lambda deployment must have exactly one item, but 2 were specified for the deployment <id>` for a two-id batch AWS serves.
Why: a client cannot read any Lambda deployment target: the id it is given by ListDeploymentTargets is not the id reads accept, and mixed batches error instead of returning the known target. (The open issue 20261209T141401Z-codedeploy-lambda-deployment-targets-are-keyed-and-reported.md records the same keying for other operations but does not carry these checks' replay keys.)
Fix: the deployment-target state keying for Lambda deployments plus the ListDeploymentTargets/BatchGetDeploymentTargets handlers (a batch must filter to known targets, not refuse).
Traces: codedeploy.lambda-deployment-targets-instance-label-filter-rejected, codedeploy.lambda-batch-get-deployment-targets-returns-only-known-ids, codedeploy.lambda-batch-get-deployment-targets-empty-id-list-rejected.

Cause 6 of 10 — BatchGetApplicationRevisions counts submitted entries, not distinct locations.
AWS: Smithy BatchGetApplicationRevisions takes @required revisions -> RevisionLocationList and binds BatchLimitExceededException (client, 400). Recorded behavior: the bound is on DISTINCT revision locations — 26 and 100 distinct locations are served (with errorMessage `Only <n> out of <m> application revision(s) can be retrieved.`), 101 distinct locations are refused 400 with `BatchGet size limit is 100`, and 101 REPEATS of 3 registered locations are served, returning those 3 with errorMessage ''.
Emulator: refuses the repeated batch 400 BatchLimitExceededException `BatchGet size limit is 100` — it counts list entries.
Why: a client that de-duplicates after building its request (or simply repeats a location) is refused where AWS answers.
Fix: the BatchGetApplicationRevisions input validation — de-duplicate locations before applying the limit.
Traces: codedeploy.batch-get-application-revisions-over-100-locations-rejected.

Cause 7 of 10 — BatchGetDeploymentInstances omits errorMessage for instance ids it could not retrieve.
AWS: Smithy BatchGetDeploymentInstances returns instancesSummary -> InstanceSummaryList and errorMessage -> ErrorMessage. Recorded behavior: a batch naming the deployment's host plus ids that are not its instances returns the one summary and an errorMessage of two lines — the heading `The following instances cannot be retrieved for the deployment <deploymentId>` and, on the next line, a bracketed, comma-separated list of exactly the unretrievable ids; a batch of only registered ids has errorMessage ''.
Emulator: errorMessage is empty ('') even when 25 or 99 of the ids are unknown.
Why: the operation's only channel for partial failure is silent, so a client cannot tell which ids were dropped from a batch.
Fix: the BatchGetDeploymentInstances handler's errorMessage composition.
Traces: codedeploy.batch-get-deployment-instances-over-100-ids-rejected.

Cause 8 of 10 — BatchGetDeploymentTargets refuses an unknown EC2/on-premises host with the wrong error class and sentence.
AWS: Smithy BatchGetDeploymentTargets binds both InstanceDoesNotExistException and DeploymentTargetDoesNotExistException (both client, 400). Recorded behavior: a batch naming the deployment's own host plus a host that does not exist is refused 400 with __type InstanceDoesNotExistException and the message `The requested host does not exist. Host: <targetId>` — fixed text plus the unknown target id from the request; the same batch without that id is served again afterwards.
Emulator: 400 DeploymentTargetDoesNotExistException `The target <targetId> is not part of deployment <deploymentId>` — the wrong modeled error for a host that does not exist at all, with the emulator's own sentence.
Why: a client branching on __type cannot distinguish 'no such host' from 'host is not in this deployment', and the message does not match.
Fix: the BatchGetDeploymentTargets handler's not-found path for instance targets.
Traces: codedeploy.batch-get-deployment-targets-unknown-host-rejected.

Cause 9 of 10 — a blue/green deployment group that copies an Auto Scaling group is accepted when it names none.
AWS: Smithy CreateDeploymentGroup binds InvalidBlueGreenDeploymentConfigurationException (client, 400). With greenFleetProvisioningOption.action = COPY_AUTO_SCALING_GROUP and no autoScalingGroups member, the create is refused 400 with the fixed sentence `Exactly one AutoScaling group must be specified when selecting the COPY_AUTO_SCALING_GROUP green fleet provisioning option.` and the application lists no deployment group.
Emulator: HTTP 200 with a deploymentGroupId; the group exists.
Why: an invalid blue/green configuration is accepted and then observable in reads, so a client's negative test passes against the emulator and fails against AWS.
Fix: the CreateDeploymentGroup handler's cross-member validation of blueGreenDeploymentConfiguration against autoScalingGroups.
Traces: codedeploy.copy-auto-scaling-group-without-a-group-rejected.

Cause 10 of 10 — a RESTART deployment on a Lambda application is refused with the wrong error.
AWS: Smithy CreateDeployment.deploymentMode -> DeploymentMode (STANDARD, RESTART) and binds InvalidComputePlatformException as well as RevisionRequiredException (both client, 400). A RESTART deployment is EC2/On-Premises only, so a RESTART against a Lambda application is refused 400 with __type InvalidComputePlatformException and the message `Restart deployments are supported only for the EC2/On-Premises compute platform, but this application uses LAMBDA` — fixed text with the application's computePlatform interpolated; the compute-platform check runs before the revision check (a RESTART deployment legitimately carries no revision).
Emulator: 400 RevisionRequiredException `RevisionLocation must be specified` — it applies the revision check first and never reports the compute-platform conflict.
Why: a client gets told to add a revision to a request that can never be valid, and code branching on InvalidComputePlatformException never fires.
Fix: the CreateDeployment handler's validation order — check deploymentMode against the application's compute platform before requiring a revision.
Traces: codedeploy.create-deployment-restart-mode-on-lambda-group-rejected.

## Evidence
Replayed the behavioral suite (simparity-behavioral-aws-v1) against the booted emulator: 176/235 passed; service codedeploy 162/187 with 25 failures (two of them already filed/owned).

Cause 1: AssertionError 'no launch hook recorded: [{'name': 'sim2real-cd-asg-...'}]' in four checks (expected autoScalingGroups[].hook to hold CodeDeploy-managed-automatic-launch-deployment-hook-<dg>-<uuid>).
Cause 2: AssertionError: a four-group ec2TagSet answered ('TagSetListLimitExceededException', 'The number of tag groups included in the tag set list exceeded the maximum allowed limit of 3'); expected ('TagSetListLimitExceededException', 'The number of lists included in the tag set exceeded the maximum allowed limit of 3. Remove the excess lists from the request, and then try again.'). Same for UpdateDeploymentGroup.
Cause 3: AssertionError: reporting Pending answered ('InvalidLifecycleEventHookExecutionStatusException', 'The lifecycle event hook execution status Pending is invalid: it should be Succeeded or Failed'); expected the same code with 'Unsupported Container lifecycle event hook execution status Pending'.
Cause 4: botocore.errorfactory.LifecycleEventAlreadyCompletedException: 'The lifecycle events of deployment <id> have already completed with it' raised on the report carrying the execution id the hook was invoked with; expected 200 echoing lifecycleEventHookExecutionId.
Cause 5: AssertionError: a Succeeded filter listed ['sim2real-cdlf-fn-...'] (expected ['<fn>:live']); DeploymentTargetListSizeExceededException 'The target list of an ECS or Lambda deployment must have exactly one item, but 2 were specified for the deployment <id>' where AWS returns only the known target; DeploymentTargetDoesNotExistException 'The target arn:aws:lambda:...:function:<fn>:live is not part of deployment <id>'.
Cause 6: botocore.errorfactory.BatchLimitExceededException 'BatchGet size limit is 100' raised for 101 repeats of 3 registered locations, which AWS serves (errorMessage '').
Cause 7: AssertionError: no bracketed id list in '' — got.errorMessage was empty; expected the heading 'The following instances cannot be retrieved for the deployment <id>' plus a bracketed list of the unknown ids.
Cause 8: AssertionError: a batch naming an unknown host must be refused naming it, got ('DeploymentTargetDoesNotExistException', 'The target <host>-elsewhere is not part of deployment <id>'); expected ('InstanceDoesNotExistException', 'The requested host does not exist. Host: <host>-elsewhere').
Cause 9: AssertionError: 'expected a refusal, but the call succeeded: {'deploymentGroupId': '...', 'HTTPStatusCode': 200}'.
Cause 10: AssertionError: RESTART on a Lambda group gave ('RevisionRequiredException', 'RevisionLocation must be specified'), expected ('InvalidComputePlatformException', 'Restart deployments are supported only for the EC2/On-Premises compute platform, but this application uses LAMBDA').

## Steps to Reproduce
1. Boot the emulator and point an AWS SDK/CLI codedeploy client at it.
2. Cause 1: create a deployment group naming an Auto Scaling group; read GetDeploymentGroup.autoScalingGroups and DescribeLifecycleHooks on the group; then delete the group. Expect a managed launch hook throughout and hooksNotCleanedUp=[]; observe no hook and no 'hook' key.
3. Cause 2: CreateDeploymentGroup (and UpdateDeploymentGroup) with ec2TagSet.ec2TagSetList of four tag groups. Expect the 'number of lists included in the tag set' sentence; observe the paraphrase.
4. Cause 3: run a Lambda deployment with a BeforeAllowTraffic hook and PutLifecycleEventHookExecutionStatus(status='Pending'|'InProgress'|'Unknown'). Expect 'Unsupported Container lifecycle event hook execution status <status>'.
5. Cause 4: with the same deployment, report the execution id CodeDeploy passed to the hook with status='Succeeded'. Expect 200 echoing the id and the deployment to finish Succeeded; observe LifecycleEventAlreadyCompletedException.
6. Cause 5: after a Lambda deployment, ListDeploymentTargets (expect ['<fn>:<alias>']), BatchGetDeploymentTargets with [known, unknown] (expect only the known LambdaTarget) and with [unknown] alone (expect []).
7. Cause 6: BatchGetApplicationRevisions with 101 entries that are 101 repeats of 3 registered locations. Expect 200 with those 3 and errorMessage ''; observe 400.
8. Cause 7: BatchGetDeploymentInstances(deploymentId, instanceIds=[host] + 25 unknown ids). Expect the two-line errorMessage; observe ''.
9. Cause 8: BatchGetDeploymentTargets(deploymentId, targetIds=[host, '<host>-elsewhere']). Expect InstanceDoesNotExistException / 'The requested host does not exist. Host: <host>-elsewhere'.
10. Cause 9: CreateDeploymentGroup with greenFleetProvisioningOption COPY_AUTO_SCALING_GROUP and no autoScalingGroups. Expect 400; observe 200.
11. Cause 10: CreateDeployment(applicationName=<Lambda app>, deploymentGroupName=<dg>, deploymentMode='RESTART'). Expect InvalidComputePlatformException; observe RevisionRequiredException.
12. Re-replay the checks in trace_ids.
