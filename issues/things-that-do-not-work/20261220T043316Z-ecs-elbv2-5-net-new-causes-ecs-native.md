Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__elbv2.blue-green-rollback-at-post-scale-up-pause-leaves-production-on-blue-group ecs__elbv2.blue-green-test-listener-serves-green-while-production-serves-blue ecs__elbv2.blue-green-test-rule-serves-green-while-production-stays-blue ecs__elbv2.canary-deployment-holds-ten-percent-on-green-between-its-two-shifts ecs__elbv2.one-container-registers-in-two-target-groups-on-its-two-ports ecs__elbv2.update-gateway-without-configuration-leaves-its-alb-desync-mode
Issue-Key: ecs__elbv2.blue-green-rollback-at-post-scale-up-pause-leaves-production-on-blue-group|_wait_for#61|AssertionError|raise AssertionError(f"{what} not reached within {budget:.0f}s; last read {value!r}")
Issue-Key: ecs__elbv2.blue-green-test-listener-serves-green-while-production-serves-blue|run#42|AssertionError|assert during == 12, (
Issue-Key: ecs__elbv2.blue-green-test-rule-serves-green-while-production-stays-blue|_wait_for#32|AssertionError|raise AssertionError(f"{what} did not happen within {int(budget)} s")
Issue-Key: ecs__elbv2.canary-deployment-holds-ten-percent-on-green-between-its-two-shifts|_wait_for#30|AssertionError|raise AssertionError(f"{what} did not happen within {int(budget)} s")
Issue-Key: ecs__elbv2.one-container-registers-in-two-target-groups-on-its-two-ports|_poll#35|AssertionError|raise AssertionError(f"timed out after {budget_s:.0f}s waiting for {what}")
Issue-Key: ecs__elbv2.update-gateway-without-configuration-leaves-its-alb-desync-mode|_make_gateway#23|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 97dbb9bd680219eadd80c588fe257142a9942a98

# ecs__elbv2: 5 net-new causes — ECS native blue/green and canary deployments never settle, the ALB serves nothing during a blue/green hold, and a two-target-group service never places its task

> _Note: this issue was identified against the code base at commit `97dbb9bd680219eadd80c588fe257142a9942a98`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeServiceDeployments

## Description
Five net-new root causes under the `### ecs__elbv2` heading of this replay (6 failing checks). None of them carried an ALREADY FILED or an OWNED by marker, so the replay did not place them on an existing issue.

Cause 1 of 5: ContinueServiceDeployment(action='ROLLBACK') performs the rollback but never moves the service deployment out of ROLLBACK_IN_PROGRESS, so the deployment has no terminal status.
AWS:      Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113) models ServiceDeploymentStatus with the values PENDING, SUCCESSFUL, STOPPED, STOP_REQUESTED, IN_PROGRESS, ROLLBACK_REQUESTED, ROLLBACK_IN_PROGRESS, ROLLBACK_SUCCESSFUL, ROLLBACK_FAILED; ROLLBACK_IN_PROGRESS is transient and ROLLBACK_SUCCESSFUL / ROLLBACK_FAILED are the terminal outcomes of a rollback. Recorded behavior: after ContinueServiceDeployment(serviceDeploymentArn=<arn>, hookId=<id>, action='ROLLBACK') on a deployment held at a POST_SCALE_UP PAUSE hook, DescribeServiceDeployments settles that deployment at status ROLLBACK_SUCCESSFUL and populates `rollback.serviceRevisionArn` with the revision it returned to (the blue task definition), while the production listener rule keeps 100% on the blue target group.
Emulator: the deployment stays at status 'ROLLBACK_IN_PROGRESS' indefinitely — and it stays there with `statusReason` already set to the completed-rollback wording ('ECS deployment ecs-svc/<id> was rolled back to service revision <blue revision arn>') and with targetServiceRevision requested/running task counts and both traffic weights already at 0, i.e. the work is done and only the status never advances. The replay fails on `AssertionError: the rolled-back deployment terminal not reached within <n>s`.
Why:      a client that waits on DescribeServiceDeployments for a terminal status after requesting a rollback waits forever; it can never tell a finished rollback from one still shifting traffic, and the `rollback` member it needs to learn which revision is now live is never produced. Every deployment-gating pipeline built on that poll hangs.
Fix:      the service-deployment state machine in the ecs service — the ROLLBACK_IN_PROGRESS -> ROLLBACK_SUCCESSFUL (or ROLLBACK_FAILED) transition, and populating `rollback.serviceRevisionArn` when it fires.
Traces:   ecs__elbv2.blue-green-rollback-at-post-scale-up-pause-leaves-production-on-blue-group (every earlier assertion in that check passes: the first deployment reaches SUCCESSFUL, the hook holds AWAITING_ACTION at POST_SCALE_UP, production weight stays 100/0 and the green task registers only in the non-production group).

Cause 2 of 5: while a BLUE_GREEN deployment is held at POST_TEST_TRAFFIC_SHIFT, neither the production listener nor the test listener answers at all from inside the VPC.
AWS:      recorded behavior only (documented at AmazonECS/latest/developerguide/alb-resources-for-blue-green.html). With the service bound to a production listener on :80 and a test listener on :8080 over a blue and an alternate (green) target group, a deployment held after the test traffic shift serves the blue revision's body on :80 and the green revision's body on :8080; the in-VPC probe task therefore exits 12 (tens digit = production -> 1 = blue, units digit = test -> 2 = green).
Emulator: the probe exits 44 — 4 means 'no answer' in both positions, i.e. eight attempts with a 5 s timeout against each listener raised on every try. The replay fails on `AssertionError: during the test phase production/test served (4, 4); expected (1, 2): production on blue, test on green`. The control-plane half of the same check passes (first deployment SUCCESSFUL, green deployment held at lifecycleStage POST_TEST_TRAFFIC_SHIFT with an AWAITING_ACTION hook), so the divergence is confined to the ALB data plane during the hold.
Why:      the whole purpose of a native blue/green deployment is to validate the new revision through the test listener before shifting production. With neither listener answering, a client cannot verify the green revision and cannot confirm production is still on blue, so the hold conveys nothing and the ContinueServiceDeployment decision is taken blind.
Fix:      the ALB data plane for a service under a blue/green deployment — the forwarding of a listener (and its rules) to the blue and alternate target groups while a deployment is held, and the registration of both revisions' task addresses in their respective groups.
Traces:   ecs__elbv2.blue-green-test-listener-serves-green-while-production-serves-blue.

Cause 3 of 5: a service deployment is not reported SUCCESSFUL even once its revision is already being served — the ALB answers the first revision through the production listener rule while ListServiceDeployments/DescribeServiceDeployments still show no SUCCESSFUL deployment, for both the BLUE_GREEN and the CANARY strategy.
AWS:      recorded behavior only. When CreateService runs with deploymentController ECS and deploymentConfiguration.strategy BLUE_GREEN (resp. CANARY) with bakeTimeInMinutes 0, the first deployment settles and DescribeServiceDeployments reports status SUCCESSFUL — AWS marks the deployment successful as the revision becomes the one serving production traffic, so a client that has observed the ALB serving the revision can read a terminal deployment status for it.
Emulator: in both checks the production rule already answers (200 with the blue revision's body) and the very next read of the deployment list contains no entry with status SUCCESSFUL, so the wait fails immediately: `AssertionError: the first service deployment finishing did not happen within 1 s` (the wait is entered with ~1 s of the check's budget left because the preceding data-plane wait consumed it). The deployment's reported status therefore lags its own data plane — the service is live while its deployment is still non-terminal.
Why:      clients gate on DescribeServiceDeployments, not on probing the load balancer: CodePipeline-style rollouts, CDK/CFN waiters and `aws ecs wait` all treat a non-SUCCESSFUL deployment as still rolling. A deployment that serves traffic but never reports SUCCESSFUL makes every such gate time out, and the subsequent UpdateService that starts the next (green/canary) deployment is never issued.
Fix:      the service-deployment status transition in the ecs service — IN_PROGRESS -> SUCCESSFUL must fire when the revision's tasks are running and its traffic share is in place (bakeTimeInMinutes 0 leaves no bake to wait on), for the BLUE_GREEN and CANARY strategies alike.
Traces:   ecs__elbv2.blue-green-test-rule-serves-green-while-production-stays-blue, ecs__elbv2.canary-deployment-holds-ten-percent-on-green-between-its-two-shifts.

Cause 4 of 5: a FARGATE service that lists one container twice under `loadBalancers`, once per container port, never places a task — DescribeTasks/ListTasks show no task in RUNNING or in STOPPED, so neither target group is ever populated.
AWS:      recorded behavior only (documented at AmazonECS/latest/developerguide/register-multiple-targetgroups.html). A service with desiredCount 1 and two loadBalancers entries ({targetGroupArn:<tg-a>, containerName:'web', containerPort:8000} and {targetGroupArn:<tg-b>, containerName:'web', containerPort:8001}) places one task; its single privateIPv4Address is then registered in each group on that group's own port and turns healthy in both, and UpdateService(desiredCount=0) drops it from both groups.
Emulator: DescribeServices echoes both bindings correctly (that assertion passes), but the first read of ListTasks(serviceName=<svc>, desiredStatus='RUNNING') and ListTasks(..., desiredStatus='STOPPED') returns nothing at all — no task is created, placed or failed — and the check raises `AssertionError: timed out after -0s waiting for the service's task to run`, i.e. the scenario was still at square one when its budget ran out.
Why:      the service reports the configuration a client asked for but runs nothing, so no target is ever registered and the ALB in front of a multi-port service has an empty group. A client sees a healthy-looking CreateService response, a runningCount that never rises and no stopped task carrying a stoppedReason to diagnose, which is indistinguishable from a silent placement hang.
Fix:      the service scheduler's task placement for a service carrying more than one loadBalancers entry for the same container — a task must be created (and, if it cannot be placed, stopped with a stoppedReason) and its address registered in each bound target group on that binding's containerPort.
Traces:   ecs__elbv2.one-container-registers-in-two-target-groups-on-its-two-ports.

Cause 5 of 5: the gateway hostSharedAlb provisioning chain never settles, so the UpdateGateway-without-configuration refusal and its effect on the gateway's ALB are never observable — the check is killed at its 60 s budget with nothing graded.
AWS:      recorded behavior only for the convergence; the refusal itself is modeled — UpdateGateway binds InvalidParameterException (errorKind client, httpError 400), and an UpdateGateway carrying only `gateway`, `infrastructureRoleArn` and `deletionProtection` is refused HTTP 400 InvalidParameterException whose message states that configuration is required (fixed text; no request values interpolated), leaving the gateway's status, configuration and updatedAt unchanged and its ALB still on the desync mode it was created with ('monitor'). The recording first reaches that point by: CreateGateway with a hostSharedAlb configuration -> DescribeGateway ACTIVE -> AssociateGatewayWithCluster -> association ACTIVE -> CreateService with gatewayConnectors -> ListGatewayRoutes showing one route reaching status ACTIVE -> DescribeGatewayResources reporting exactly one hostSharedAlb loadBalancerArn, an internal application load balancer whose routing.http.desync_mitigation_mode attribute is 'monitor'.
Emulator: `Error: Check timed out after 60.0s` — the run is killed inside that chain, so no refusal, no gateway read-back and no ALB attribute is ever graded. One of the gateway waits (ACTIVE status, association ACTIVE, route ACTIVE, or the gateway reporting its load balancer) never sees its condition.
Why:      a client that declares a shared ALB through an ECS gateway never gets a load balancer it can describe or route through, and the whole gateway configuration surface — including the validation that refuses a configuration-less update — is unreachable.
Fix:      the gateway provisioning path in the ecs service — gateway status progression to ACTIVE, cluster-association and gateway-route settling, and the hostSharedAlb resource that DescribeGatewayResources must report (with its scheme/type and desync-mitigation attribute applied to the created ALB).
Traces:   ecs__elbv2.update-gateway-without-configuration-leaves-its-alb-desync-mode.
Related but not covering: open issues 20261217T071158Z-ecs-8-net-new-causes-gateway-refusals-and.md and 20261217T071158Z-ecs-describegatewayroute-stub.md concern gateway refusals and a DescribeGatewayRoute stub under the `ecs` service heading; neither carries a replay key for this check and neither describes the hostSharedAlb provisioning chain failing to settle.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 892/1109 passed (80.4%), 155 mismatched, 62 errored, 0 skipped, bootstrap_signal false. Heading `### ecs__elbv2`: 14/20 (70%), 6 failed — none of the six carries an ALREADY FILED or OWNED by marker.

Cause 1:
[mismatch] ecs__elbv2.blue-green-rollback-at-post-scale-up-pause-leaves-production-on-blue-group
  After ContinueServiceDeployment(serviceDeploymentArn=<deployment>, hookId=<hook>, action='ROLLBACK'):
  expected: DescribeServiceDeployments status in (SUCCESSFUL, STOPPED, ROLLBACK_SUCCESSFUL, ROLLBACK_FAILED), and specifically ROLLBACK_SUCCESSFUL with rollback.serviceRevisionArn naming the blue revision.
  actual:   AssertionError: the rolled-back deployment terminal not reached ...; last read status 'ROLLBACK_IN_PROGRESS', statusReason 'ECS deployment ecs-svc/<id> was rolled back to service revision <blue revision arn>.', targetServiceRevision requestedTaskCount 0 / runningTaskCount 0 / requestedTestTrafficWeight 0.0 / requestedProductionTrafficWeight 0.0.
  Smithy: ServiceDeploymentStatus = [PENDING, SUCCESSFUL, STOPPED, STOP_REQUESTED, IN_PROGRESS, ROLLBACK_REQUESTED, ROLLBACK_IN_PROGRESS, ROLLBACK_SUCCESSFUL, ROLLBACK_FAILED].

Cause 2:
[mismatch] ecs__elbv2.blue-green-test-listener-serves-green-while-production-serves-blue
  Deployment held at lifecycleStage POST_TEST_TRAFFIC_SHIFT with an AWAITING_ACTION PAUSE hook (asserted and passing). In-VPC probe task then reads http://<alb>:80/ and http://<alb>:8080/, 8 attempts each with a 5 s timeout, encoding 1=blue body, 2=green body, 3=other, 4=no answer, exiting 10*production+test.
  expected: exit 12 -> production (1) blue, test (2) green.
  actual:   exit 44 -> AssertionError: during the test phase production/test served (4, 4); expected (1, 2): production on blue, test on green.

Cause 3:
[mismatch] ecs__elbv2.blue-green-test-rule-serves-green-while-production-stays-blue
  The ALB already answers (200, '<blue label>') through the production listener rule (that wait returns), then:
  expected: ListServiceDeployments + DescribeServiceDeployments contain the first deployment with status 'SUCCESSFUL'.
  actual:   no SUCCESSFUL deployment on the first read -> AssertionError: the first service deployment finishing did not happen within 1 s.
[mismatch] ecs__elbv2.canary-deployment-holds-ten-percent-on-green-between-its-two-shifts
  Same signature with deploymentConfiguration.strategy CANARY: AssertionError: the first service deployment finishing did not happen within 1 s.
  (Both waits are bounded by the check's remaining budget, which the preceding data-plane wait had consumed; the probe still ran and found no SUCCESSFUL deployment.)

Cause 4:
[mismatch] ecs__elbv2.one-container-registers-in-two-target-groups-on-its-two-ports
  CreateService(desiredCount=1, launchType FARGATE, loadBalancers=[{tg-a,'web',8000},{tg-b,'web',8001}]) -> DescribeServices echoes both bindings (passes).
  expected: a task in RUNNING (or a STOPPED one carrying stoppedReason), its one privateIPv4Address registered and healthy in both groups, each on its own port; UpdateService(desiredCount=0) then empties both groups.
  actual:   ListTasks(desiredStatus='RUNNING') and ListTasks(desiredStatus='STOPPED') are both empty -> AssertionError: timed out after -0s waiting for the service's task to run.

Cause 5:
[mismatch] ecs__elbv2.update-gateway-without-configuration-leaves-its-alb-desync-mode
  Error: Check timed out after 60.0s — killed inside the CreateGateway -> ACTIVE -> AssociateGatewayWithCluster -> route ACTIVE -> DescribeGatewayResources(hostSharedAlb) chain.
  Never reached: UpdateGateway(gateway=<arn>, infrastructureRoleArn=<role>, deletionProtection=False) expected to be refused HTTP 400 InvalidParameterException stating that configuration is required, with the gateway's status/configuration/updatedAt unchanged and the ALB's routing.http.desync_mitigation_mode still 'monitor'; then the same update carrying configuration={hostSharedAlb:{httpDesync:'strictest'}} expected to settle UPDATE_COMPLETE and move the ALB attribute to 'strictest'.
  Smithy: UpdateGateway errors include InvalidParameterException (client, httpError 400).

## Steps to Reproduce
All steps: boot the emulator from this checkout and use the shared network's VPC and two subnets.

Cause 1:
1. Create an ALB with a production listener rule forwarding to a blue and a green target group (weights 100/0), an ECS cluster, and two task-definition revisions (blue, green).
2. CreateService with deploymentController ECS, loadBalancers[0].advancedConfiguration naming the alternate target group, production rule, test rule and role, and deploymentConfiguration.strategy BLUE_GREEN; wait for the first deployment to read SUCCESSFUL.
3. UpdateService to the green revision with a PAUSE lifecycleHook at POST_SCALE_UP; wait for DescribeServiceDeployments to show an AWAITING_ACTION hook.
4. ContinueServiceDeployment(serviceDeploymentArn=<new deployment>, hookId=<hook>, action='ROLLBACK').
5. Poll DescribeServiceDeployments — observed: status pins at ROLLBACK_IN_PROGRESS forever although statusReason already reports the rollback as done; AWS settles at ROLLBACK_SUCCESSFUL with rollback.serviceRevisionArn set.
6. Re-replay ecs__elbv2.blue-green-rollback-at-post-scale-up-pause-leaves-production-on-blue-group.

Cause 2:
1. Build the same blue/green service but with a production listener on :80 and a test listener on :8080, each with one rule forwarding to the blue group at weight 1 and the green group at weight 0.
2. UpdateService to the green revision with a PAUSE hook at POST_TEST_TRAFFIC_SHIFT and wait for the hook to read AWAITING_ACTION at lifecycleStage POST_TEST_TRAFFIC_SHIFT.
3. From inside the VPC, GET http://<alb-dns>:80/ and http://<alb-dns>:8080/ — observed: neither answers; AWS serves the blue body on :80 and the green body on :8080.
4. Re-replay ecs__elbv2.blue-green-test-listener-serves-green-while-production-serves-blue.

Cause 3:
1. CreateService with deploymentController ECS and deploymentConfiguration {strategy: BLUE_GREEN (then CANARY), bakeTimeInMinutes: 0} behind an ALB production rule.
2. GET the ALB until it answers 200 with the first revision's body — it does.
3. Immediately call ListServiceDeployments + DescribeServiceDeployments for the service — observed: no deployment with status SUCCESSFUL even though that revision is already serving production.
4. Re-replay ecs__elbv2.blue-green-test-rule-serves-green-while-production-stays-blue and ecs__elbv2.canary-deployment-holds-ten-percent-on-green-between-its-two-shifts.

Cause 4:
1. Create an internal ALB, two target groups (TargetType ip, ports 8000 and 8001) and two listeners forwarding to them.
2. RegisterTaskDefinition (awsvpc, FARGATE) with one container exposing containerPort 8000 and 8001.
3. CreateService(desiredCount=1, launchType FARGATE, loadBalancers=[{tg-8000,'web',8000},{tg-8001,'web',8001}]).
4. ListTasks(serviceName=<svc>, desiredStatus='RUNNING') and desiredStatus='STOPPED' — observed: both empty; no task is ever created, so DescribeTargetHealth stays empty for both groups.
5. Re-replay ecs__elbv2.one-container-registers-in-two-target-groups-on-its-two-ports.

Cause 5:
1. Create an IAM role trusted by ecs.amazonaws.com with the gateway infrastructure policy.
2. CreateGateway with configuration={hostSharedAlb:{scheme:'internal', protocol:'HTTP', port:80, httpDesync:'monitor', networkConfiguration:{subnets:[two subnets], ipAddressType:'ipv4'}}} and poll DescribeGateway for ACTIVE.
3. AssociateGatewayWithCluster, then CreateService(desiredCount=0, gatewayConnectors=[{portName:'web', filters:{accessTypes:['PRIVATE']}}]) and poll ListGatewayRoutes for one ACTIVE route and DescribeGatewayResources for one hostSharedAlb loadBalancerArn — observed: the chain never settles and the check is killed at 60 s.
4. Once it settles, UpdateGateway without `configuration` must be refused 400 InvalidParameterException (configuration is required) leaving the ALB's routing.http.desync_mitigation_mode at 'monitor', and the same update carrying hostSharedAlb.httpDesync='strictest' must settle UPDATE_COMPLETE and move that attribute to 'strictest'.
5. Re-replay ecs__elbv2.update-gateway-without-configuration-leaves-its-alb-desync-mode.
