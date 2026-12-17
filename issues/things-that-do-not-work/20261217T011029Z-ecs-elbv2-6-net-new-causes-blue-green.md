Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__elbv2.blue-green-pause-after-scale-up-keeps-production-rule-on-blue-target-group ecs__elbv2.blue-green-rollback-at-post-scale-up-pause-leaves-production-on-blue-group ecs__elbv2.pause-hook-timeout-with-continue-action-moves-production-rule-to-green ecs__elbv2.blue-green-test-rule-serves-green-while-production-stays-blue ecs__elbv2.canary-deployment-holds-ten-percent-on-green-between-its-two-shifts ecs__elbv2.blue-green-test-listener-serves-green-while-production-serves-blue ecs__elbv2.canary-deployment-holds-production-on-blue-while-test-rule-serves-green ecs__elbv2.linear-deployment-steps-production-rule-onto-alternate-target-group ecs__elbv2.one-container-registers-in-two-target-groups-on-its-two-ports ecs__elbv2.update-gateway-without-configuration-leaves-its-alb-desync-mode ecs__elbv2.update-gateway-without-max-alb-count-resets-it-to-ten-and-sets-the-managed-alb-desync-mode
Issue-Key: ecs__elbv2.blue-green-pause-after-scale-up-keeps-production-rule-on-blue-target-group|_wait_for#56|AssertionError|raise AssertionError(f"{what} not reached within {budget:.0f}s; last read {value!r}")
Issue-Key: ecs__elbv2.blue-green-rollback-at-post-scale-up-pause-leaves-production-on-blue-group|_wait_for#56|AssertionError|raise AssertionError(f"{what} not reached within {budget:.0f}s; last read {value!r}")
Issue-Key: ecs__elbv2.pause-hook-timeout-with-continue-action-moves-production-rule-to-green|run#50|AssertionError|assert green_ips <= _healthy(elbv2, green_tg), "the green task is not healthy in the alternate target group"
Issue-Key: ecs__elbv2.blue-green-test-rule-serves-green-while-production-stays-blue|_wait_for#32|AssertionError|raise AssertionError(f"{what} did not happen within {int(budget)} s")
Issue-Key: ecs__elbv2.canary-deployment-holds-ten-percent-on-green-between-its-two-shifts|_wait_for#30|AssertionError|raise AssertionError(f"{what} did not happen within {int(budget)} s")
Issue-Key: ecs__elbv2.blue-green-test-listener-serves-green-while-production-serves-blue|run#42|AssertionError|assert during == 12, (
Issue-Key: ecs__elbv2.canary-deployment-holds-production-on-blue-while-test-rule-serves-green|run#42|AssertionError|assert test_w.get(idle, 0) > 0 and test_w.get(live, 0) == 0, (
Issue-Key: ecs__elbv2.linear-deployment-steps-production-rule-onto-alternate-target-group|run#23|AssertionError|assert held["lifecycleStage"] == "PRODUCTION_TRAFFIC_SHIFT", (
Issue-Key: ecs__elbv2.one-container-registers-in-two-target-groups-on-its-two-ports|_poll#35|AssertionError|raise AssertionError(f"timed out after {budget_s:.0f}s waiting for {what}")
Issue-Key: ecs__elbv2.update-gateway-without-configuration-leaves-its-alb-desync-mode|_make_gateway#23|Timeout|time.sleep(pause)
Issue-Key: ecs__elbv2.update-gateway-without-max-alb-count-resets-it-to-ten-and-sets-the-managed-alb-desync-mode|_poll#35|AssertionError|raise AssertionError(f"waited {budget:.0f}s for {what}; last read {value!r}")
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# ecs__elbv2: 6 net-new causes — blue/green, canary and linear deployments never shift listener-rule traffic, tasks never register in the alternate target group, and gateway httpDesync never reaches the managed ALB

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateServiceDeployment

## Description
Six independent root causes in the ECS deployment-to-ELBv2 integration. Each is the emulator failing to carry out a state transition that the recorded AWS run performs, so no client can observe a native ECS blue/green, canary or linear rollout.

Cause 1 of 6: the new revision's tasks never register in the alternate target group.
  AWS:      recorded behavior only. During a BLUE_GREEN deployment ECS starts the green tasks and registers them in advancedConfiguration.alternateTargetGroupArn; DescribeTargetHealth on that group lists them, and at the post-scale-up pause the green task reads healthy there while the production listener rule still points at the blue group.
  Emulator: the alternate group stays empty — the check reads set() for the registered targets for the whole wait, and 'the green task is not healthy in the alternate target group'.
  Why:      a caller cannot verify a deployment before cutover; the whole safety premise of blue/green (bake the new colour out of production, then shift) is unobservable.
  Fix:      the ECS deployment state machine's target registration into the alternate target group (and the health evaluation that follows).
  Traces:   ecs__elbv2.blue-green-pause-after-scale-up-keeps-production-rule-on-blue-target-group, ecs__elbv2.blue-green-rollback-at-post-scale-up-pause-leaves-production-on-blue-group, ecs__elbv2.pause-hook-timeout-with-continue-action-moves-production-rule-to-green

Cause 2 of 6: a service deployment never reaches a terminal status.
  AWS:      recorded behavior only. The first deployment of a service with a BLUE_GREEN/CANARY strategy finishes (DescribeServiceDeployments reports a status outside PENDING/IN_PROGRESS, SUCCESSFUL) promptly after the tasks settle.
  Emulator: 'the first service deployment finishing did not happen within 1 s' — the deployment record never leaves its in-progress status.
  Why:      clients poll DescribeServiceDeployments to gate the next step; the poll never terminates and the rollout appears hung.
  Fix:      the service-deployment lifecycle in the ECS deployment state.
  Traces:   ecs__elbv2.blue-green-test-rule-serves-green-while-production-stays-blue, ecs__elbv2.canary-deployment-holds-ten-percent-on-green-between-its-two-shifts

Cause 3 of 6: the test listener/rule does not serve green while production serves blue.
  AWS:      recorded behavior only. During the test phase the test listener (or test listener rule) forwards to the group holding the new revision while the production listener still forwards to the old one; requests through the two paths return the two different revisions (production 1 vs test 2 in the check's accounting).
  Emulator: both paths serve the same thing — production/test served (4, 4) instead of (1, 2) — and the test rule's weights while paused read {'primary': 1, 'alternate': 0}, i.e. the test path was never pointed at the alternate group.
  Why:      pre-production validation traffic is indistinguishable from production traffic; a caller testing the green revision is actually testing blue.
  Fix:      the deployment controller's test-listener/test-rule action rewrite (testListenerRule / ForwardConfig weights).
  Traces:   ecs__elbv2.blue-green-test-listener-serves-green-while-production-serves-blue, ecs__elbv2.canary-deployment-holds-production-on-blue-while-test-rule-serves-green

Cause 4 of 6: a LINEAR deployment's pause hook is reported under the wrong lifecycle stage and production weights never step.
  AWS:      recorded behavior only. A pre-shift pause hook of a LINEAR deployment is reported with lifecycleStage 'PRODUCTION_TRAFFIC_SHIFT', and for 50 % steps the production rule's shares before each step read [(100, 0), (50, 50)] before ending SUCCESSFUL with all production weight on the new group.
  Emulator: the hook is held at lifecycleStage 'PRE_PRODUCTION_TRAFFIC_SHIFT', so the stage assertion fails and the production rule's ForwardConfig weights never step onto the alternate group.
  Why:      a client that keys its ContinueServiceDeployment logic off lifecycleStage (the documented way to answer a hook) never matches, and linear traffic shifting does not happen.
  Fix:      the ECS deployment lifecycle-stage naming and the production listener-rule weight stepping.
  Traces:   ecs__elbv2.linear-deployment-steps-production-rule-onto-alternate-target-group

Cause 5 of 6: a service's task never runs, so one container cannot register in two target groups on its two ports.
  AWS:      recorded behavior only. A service with two loadBalancers entries for one container on two containerPorts runs its task and registers that task's IP in both target groups, each on its own port.
  Emulator: 'timed out after -1s waiting for the service\u2019s task to run' — the task never reaches RUNNING (the negative budget also shows the wait was entered with no time left because earlier steps consumed it).
  Why:      multi-port container registration — the normal shape for a container serving app and admin ports — cannot be exercised at all.
  Fix:      the ECS task lifecycle (RunTask/RUNNING transition) and the multi-entry loadBalancers registration that depends on it.
  Traces:   ecs__elbv2.one-container-registers-in-two-target-groups-on-its-two-ports

Cause 6 of 6: an ECS gateway's httpDesync never reaches the ALB it manages.
  AWS:      recorded behavior only. A gateway created with hostSharedAlb.httpDesync 'monitor' manages an internal application load balancer whose DescribeLoadBalancerAttributes reports routing.http.desync_mitigation_mode = 'monitor'; an UpdateGateway carrying httpDesync 'strictest' moves that attribute to 'strictest', and an UpdateGateway with no configuration at all is refused with ('InvalidParameterException', 'configuration is required') leaving the attribute untouched.
  Emulator: the managed ALB's routing.http.desync_mitigation_mode stays at the service default 'defensive' — the gateway's httpDesync is never propagated to the balancer in either direction (one check also exhausts its 60 s budget waiting for it).
  Why:      the gateway's documented control over its managed balancer is inert; a caller that sets a desync mitigation mode through ECS gets a balancer that silently keeps 'defensive'.
  Fix:      the ECS gateway handler's propagation of hostSharedAlb.httpDesync onto the managed load balancer's attributes.
  Traces:   ecs__elbv2.update-gateway-without-configuration-leaves-its-alb-desync-mode, ecs__elbv2.update-gateway-without-max-alb-count-resets-it-to-ten-and-sets-the-managed-alb-desync-mode

## Evidence
Cause 1: 'AssertionError: the green task registered in the group not serving production not reached within 19s; last read set()' and 'AssertionError: the green task is not healthy in the alternate target group'.
Cause 2: 'AssertionError: the first service deployment finishing did not happen within 1 s' (both checks).
Cause 3: 'AssertionError: during the test phase production/test served (4, 4); expected (1, 2): production on blue, test on green'; 'AssertionError: test rule weights while paused are {\'primary\': 1, \'alternate\': 0}; expected all test traffic on the group the new revision fills'.
Cause 4: 'AssertionError: pause hook held at \'PRE_PRODUCTION_TRAFFIC_SHIFT\'' (expected lifecycleStage 'PRODUCTION_TRAFFIC_SHIFT', then production shares [(100, 0), (50, 50)]).
Cause 5: 'AssertionError: timed out after -1s waiting for the service\'s task to run'.
Cause 6: 'AssertionError: waited 20s for the managed load balancer to carry the created desync mode; last read \'defensive\'' (expected 'monitor', then 'strictest' after UpdateGateway); the companion check ends 'Check timed out after 60.0s'.

## Steps to Reproduce
Replay the ecs__elbv2 checks in trace_ids. Minimal repros: (1) create a BLUE_GREEN service with a valid advancedConfiguration, trigger a new revision and DescribeTargetHealth the alternate target group; (2) poll DescribeServiceDeployments for that deployment's terminal status; (3) create a test listener (or test listener rule) and compare the bodies served through the production and test paths during the test phase; (4) create a LINEAR service with 50 % steps and a pause hook, read lifecycleStage from DescribeServiceDeployments and the production rule's ForwardConfig weights; (5) create a service with two loadBalancers entries for one container on two ports and wait for its task; (6) CreateGateway with hostSharedAlb.httpDesync='monitor', then DescribeLoadBalancerAttributes on the gateway's managed ALB, then UpdateGateway with httpDesync='strictest'.
