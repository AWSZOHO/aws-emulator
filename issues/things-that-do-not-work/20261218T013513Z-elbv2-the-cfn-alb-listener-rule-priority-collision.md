Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2.deploy-elbv2-2-rule-priority-collision-update-rejected
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2.deploy-elbv2-2-rule-priority-collision-update-rejected|_poll_stable#42|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 1121c74f901901d4ba4682c73dd70e3a91fbfa72

# elbv2: the CFN ALB listener-rule priority-collision scenario never settles — the check is killed at its 60s budget with no terminal stack status and no served rule body

> _Note: this issue was identified against the code base at commit `1121c74f901901d4ba4682c73dd70e3a91fbfa72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetRulePriorities

## Description
Cause 1 of 1: a CloudFormation-managed ELBv2 estate (VPC + internet-facing ALB + HTTP listener + two fixed-response ListenerRules at priorities 10 and 20) never reaches the point where the priority-collision rejection and its rollback can be observed. The replayed check `elbv2.deploy-elbv2-2-rule-priority-collision-update-rejected` is killed at its 60s budget having graded nothing.

AWS: a ListenerRule may not take a priority another rule on the same listener already holds. Smithy (elasticloadbalancing-v10): `SetRulePriorities` declares `PriorityInUseException` (errorKind client, httpError 400, awsQueryError code `PriorityInUse`); `ModifyRule` declares `RuleNotFoundException`/`OperationNotPermittedException` but no priority member, so a priority move goes through SetRulePriorities. Consequently an `UpdateStack` that moves `RuleA` from priority 10 onto RuleB's priority 20 fails that resource: CloudFormation records an `UPDATE_FAILED` event for the logical id whose `ResourceStatusReason` carries the closed HandlerErrorCode vocabulary value `AlreadyExists` (fixed text `HandlerErrorCode: AlreadyExists`; the elbv2 prose inside the reason and the RequestToken are variable), and the stack ends `UPDATE_ROLLBACK_COMPLETE`. The effect is absent after rollback: the rule keeps its ARN, its priority string "10" and its declared MessageBody, the other rule keeps priority "20", and the ALB keeps serving HTTP 200 with the unchanged body at the rule's path. A second update that moves the same rule to a FREE priority ends `UPDATE_COMPLETE` on the same rule ARN, DescribeRules reports the new priority, and the ALB serves the new body.

Emulator: the scenario produces no verdict at all. The replay ends with `Error: Check timed out after 60.0s` — the emulator never drove the create/update/rollback sequence plus the ALB data-plane body to a point the check could assert on, so neither the `AlreadyExists`/`PriorityInUse` refusal, the `UPDATE_ROLLBACK_COMPLETE` status, the untouched rule state, nor the positive control (free-priority update serving the new body on the same rule ARN) is reachable. The check's first blocking wait after CREATE_COMPLETE is a stable-body poll of `http://<ALB DNSName>/a`, so a DNSName that is not served and/or a stack that never leaves `*_IN_PROGRESS` both land here.

Why: a client that relies on CloudFormation to refuse a colliding listener-rule priority gets no refusal and no rollback it can depend on — a template error that AWS surfaces as a failed update with the original rules intact instead appears to hang, and the production rule's priority/body after a failed update is unknowable. Rollback-safety tests and blue/green rule-priority choreography cannot be exercised at all.

Fix: the ELBv2 listener-rule priority validation (SetRulePriorities / the CloudFormation `AWS::ElasticLoadBalancingV2::ListenerRule` update handler) must refuse a taken priority with `PriorityInUse` (HTTP 400) and the CloudFormation stack engine must map that handler failure to `UPDATE_FAILED` with `HandlerErrorCode: AlreadyExists` and drive the stack to `UPDATE_ROLLBACK_COMPLETE`; the ALB listener data plane must serve the winning rule's fixed response at the published DNSName so the "effect absent" and positive-control legs can be graded.

Related open issues that do NOT cover this check (none carries its replay key): 20261206T204249Z-cloudformation-elbv2-the-deployed-stack-s-alb-publishes.md and 20261217T011029Z-elbv2-8-net-new-causes-dnsname-published-as.md (DNSName published as an unserved host:port authority), 20261217T011029Z-cloudformation-elbv2-7-net-new-causes-cross-zone.md (other ListenerRule/Listener CFN causes).

Traces: elbv2.deploy-elbv2-2-rule-priority-collision-update-rejected.

## Evidence
Expected (AWS): CreateStack -> CREATE_COMPLETE; GET http://<AlbDNSName>/a answers 200 with the priority-10 rule's MessageBody 5x in a row; UpdateStack moving RuleA 10 -> 20 ends UPDATE_ROLLBACK_COMPLETE with an UPDATE_FAILED event for RuleA whose reason contains 'HandlerErrorCode: AlreadyExists' (the underlying elbv2 refusal is PriorityInUse, HTTP 400); after rollback DescribeRules shows exactly the two non-default rules with priorities '10' and '20', RuleA's ARN and body unchanged, and the ALB still serves the old body; a follow-up update to free priority 15 ends UPDATE_COMPLETE on the same RuleA ARN with DescribeRules priority '15' and the new body served.

Actual (emulator): no leg is graded. Suite report under '### elbv2': '[mismatch] elbv2.deploy-elbv2-2-rule-priority-collision-update-rejected / Error: Check timed out after 60.0s'. No stack status, no UPDATE_FAILED reason and no HTTP answer were obtained within the budget.

## Steps to Reproduce
1. Create a stack containing a VPC/IGW/two subnets/SG, an internet-facing application load balancer, an HTTP:80 listener with a fixed-response default action, and two ListenerRules: RuleA at priority 10 (path /a, fixed-response 200 body 'a1') and RuleB at priority 20.
2. Wait for CREATE_COMPLETE, then GET http://<Alb DNSName>/a and expect 200 'a1' repeatedly.
3. UpdateStack with the same template except RuleA priority 20 (RuleB's priority) and body 'a2'.
4. Poll DescribeStacks: expect UPDATE_ROLLBACK_COMPLETE, and DescribeStackEvents to contain an UPDATE_FAILED event for RuleA with 'HandlerErrorCode: AlreadyExists'.
5. DescribeRules on the listener: expect RuleA's ARN/priority '10'/body 'a1' and RuleB priority '20' unchanged, and the ALB still serving 'a1'.
6. UpdateStack moving RuleA to priority 15 with body 'a2': expect UPDATE_COMPLETE, same RuleA ARN, priority '15', and 'a2' served.
Observed: the run never reaches step 4 — it is killed at the suite's 60s budget with nothing graded.
