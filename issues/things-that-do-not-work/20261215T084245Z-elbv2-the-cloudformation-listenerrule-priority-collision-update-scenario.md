Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2.deploy-elbv2-2-rule-priority-collision-update-rejected
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2.deploy-elbv2-2-rule-priority-collision-update-rejected|_poll_stable#42|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: e72dbe99eccd8201eed0e94490399c8026b048ad

# elbv2: the CloudFormation ListenerRule priority-collision update scenario reaches no verdict — nothing of the stack/ALB lifecycle is observable inside the per-check budget

> _Note: this issue was identified against the code base at commit `e72dbe99eccd8201eed0e94490399c8026b048ad`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetRulePriorities

## Description
One net-new root cause (Cause 1 of 1).

Cause 1 of 1: a CloudFormation-provisioned ALB with two listener rules never produces an observable step, so neither the live rule-priority routing nor the colliding-priority update rejection is ever reached.
Failing check id: elbv2.deploy-elbv2-2-rule-priority-collision-update-rejected.

AWS: Smithy for the control plane the resource handler drives — SetRulePriorities (input RulePriorities required; errors PriorityInUseException/awsQueryError code PriorityInUse HTTP 400, RuleNotFoundException, OperationNotPermittedException) and ModifyRule (errors RuleNotFound, InvalidLoadBalancerAction, ... HTTP 400). Recorded behavior for the rest: the stack reaches CREATE_COMPLETE; with two path-pattern rules on the same path the LOWER priority number wins, so GET http://<AlbDns>/a answers 200 with that rule's fixed-response MessageBody on five consecutive requests. An UpdateStack that moves RuleA onto RuleB's already-taken priority must FAIL: the stack ends UPDATE_ROLLBACK_COMPLETE, the RuleA resource emits an UPDATE_FAILED event whose ResourceStatusReason carries CloudFormation's closed handler classification `HandlerErrorCode: AlreadyExists` (the elbv2 prose relayed inside the reason is the service's own "One or more priorities not found"-class wording and is not itself the code). After the rollback nothing of the failed update persists: the same RuleArn, RuleA back at priority "10" with its old MessageBody, RuleB undisturbed at "20", the same two non-default rules on the listener, and the wire still serving the old body. A follow-up update of the same rule to a FREE priority (15) with the new body then reaches UPDATE_COMPLETE in place (same RuleArn, DescribeRules Priority "15") and the new body is served.

Emulator: the check is killed at the harness' 60 s per-check cap having graded nothing — `Error: Check timed out after 60.0s`. No leg is reached: neither the five-in-a-row 200/<body> convergence on the published ALB endpoint after CREATE_COMPLETE, nor the UPDATE_ROLLBACK_COMPLETE verdict, nor the RuleA UPDATE_FAILED reason with `HandlerErrorCode: AlreadyExists`, nor the post-rollback rule state, nor the free-priority positive control. The scenario spends its whole budget polling the stack and then the ALB with no matching answer.

Why: a client that provisions an ALB with listener rules through CloudFormation gets no traffic at all through the emulated load balancer, and an update that must be refused for a priority collision is indistinguishable from one that succeeds: the client cannot learn that its rule move clashed, cannot rely on the stack rolling back, and cannot verify that a failed update left the rule's priority and action untouched.

Why this is net-new rather than covered: the report marks this check neither ALREADY FILED nor OWNED by an open issue. The open issue 20261212T131958Z-elbv2-2-net-new-causes-the-cfn-rule--r2.md covers the sibling checks deploy-elbv2-1-rule-update-tg-replace-deletion-protection and elbv2attr-deep-elbv2-1-server-header-removed-and-hsts-injected and does not carry this check's replay key. Items that previously claimed this exact scenario are RESOLVED, not open, and a resolved issue does not cover a live failure: 20261210T001948Z-elbv2-the-cloudformation-listenerrule-priority-collision-update-lifecycle.md, 20261125T111720Z-elbv2-the-cloudformation-listener-rule-priority-collision-update.md, 20261028T123303Z-elbv2-listener-rule-priority-collision-update-never-resolves.md and 20261024T182404Z-elbv2-listener-rule-priority-collision-update-path-never.md — their fix did not hold, the same check still reaches no verdict.

Fix: primarily the ELBv2 listener/rule data plane that serves the published load-balancer endpoint (path-pattern matching, priority ordering and the fixed-response action) and its wiring to CloudFormation-provisioned AWS::ElasticLoadBalancingV2::ListenerRule resources; secondarily the ListenerRule resource handler's update path, which must surface the priority collision raised by SetRulePriorities/ModifyRule (PriorityInUse, HTTP 400) as an UPDATE_FAILED reason classified `HandlerErrorCode: AlreadyExists` and roll the rule's priority and action back unchanged.

Traces: elbv2.deploy-elbv2-2-rule-priority-collision-update-rejected ([mismatch] "Check timed out after 60.0s").

## Evidence
Suite report (behavioral replay, 600/676 passed), section `### elbv2`:

#### [mismatch] elbv2.deploy-elbv2-2-rule-priority-collision-update-rejected
Error: Check timed out after 60.0s

Not marked ALREADY FILED, not marked OWNED by an open issue.

Expected (real AWS), per the check's graded legs:
- CreateStack -> CREATE_COMPLETE; GET http://<Outputs.AlbDns>/a -> 200 with the Priority-10 rule's MessageBody, five consecutive matching GETs (the priority-10 rule beats priority-20 on live traffic).
- UpdateStack moving RuleA from priority 10 to 20 (RuleB's priority) and changing its body -> stack ends UPDATE_ROLLBACK_COMPLETE; the RuleA logical resource emits an UPDATE_FAILED event whose ResourceStatusReason matches `HandlerErrorCode: AlreadyExists` (the elbv2 refusal relayed in the reason is a PriorityInUse-class 400 from SetRulePriorities/ModifyRule; the prose is not asserted).
- After the rollback: DescribeStacks Outputs still carry the original RuleAArn; DescribeRules on the listener shows exactly the two non-default rules {RuleA, RuleB}; RuleA Priority "10" with its ORIGINAL MessageBody (no leaked body change); RuleB Priority "20"; the wire still serves 200 with the original body.
- Positive control: UpdateStack moving the same rule to the FREE priority 15 with the new body -> UPDATE_COMPLETE, same RuleAArn, DescribeRules Priority "15", and the new body served.

Actual (emulator): no leg graded. The check consumes its whole 60 s budget and is killed; no HTTP answer matching 200/<body> is ever observed at the published load-balancer endpoint and no rollback/UPDATE_FAILED verdict is reached.

## Steps to Reproduce
1. CreateStack a template that owns its VPC, two subnets in two AZs, an IGW + default route, a security group open on tcp/80, an internet-facing AWS::ElasticLoadBalancingV2::LoadBalancer, a TargetGroup, an HTTP:80 Listener, and two AWS::ElasticLoadBalancingV2::ListenerRule resources on path-pattern /a — RuleA at Priority 10 with fixed-response body "a1" and RuleB at Priority 20 with a different body. Wait for CREATE_COMPLETE.
2. GET http://<Outputs.AlbDns>/a repeatedly — expect 200 "a1" on five consecutive requests (lower priority number wins). On the emulator no matching answer is ever served and the scenario burns its budget here.
3. UpdateStack with RuleA's priority changed 10 -> 20 (RuleB's taken priority) and its body "a1" -> "a2". Expect the stack to end UPDATE_ROLLBACK_COMPLETE and a RuleA UPDATE_FAILED event whose ResourceStatusReason contains `HandlerErrorCode: AlreadyExists`.
4. Verify the failed update left no effect: same RuleAArn in Outputs; DescribeRules shows exactly RuleA and RuleB as the non-default rules; RuleA Priority "10" and MessageBody "a1"; RuleB Priority "20"; GET /a still 200 "a1".
5. UpdateStack moving RuleA to the free priority 15 with body "a2" — expect UPDATE_COMPLETE, the same RuleAArn, DescribeRules Priority "15", and GET /a serving 200 "a2".
6. Replay elbv2.deploy-elbv2-2-rule-priority-collision-update-rejected: it is cut off at the 60 s harness cap with nothing observed.
