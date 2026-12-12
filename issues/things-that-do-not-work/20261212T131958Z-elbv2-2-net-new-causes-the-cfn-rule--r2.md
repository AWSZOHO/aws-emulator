Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2.deploy-elbv2-1-rule-update-tg-replace-deletion-protection elbv2.elbv2attr-deep-elbv2-1-server-header-removed-and-hsts-injected
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2.deploy-elbv2-1-rule-update-tg-replace-deletion-protection|_wait_stack#39|Timeout|time.sleep(interval_s)
Issue-Key: elbv2.elbv2attr-deep-elbv2-1-server-header-removed-and-hsts-injected|_poll_until#27|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 9ccdedbbba3183e652ebc633b41520f798538b1a

# elbv2: 2 net-new causes — the CFN rule-update/TG-replace/deletion-protection lifecycle and the listener response-header (Server/HSTS) attribute scenario both reach no verdict inside the per-check budget

> _Note: this issue was identified against the code base at commit `9ccdedbbba3183e652ebc633b41520f798538b1a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyListenerAttributes

## Description
Two net-new root causes in the ELBv2 emulator. In both, a multi-leg scenario is killed at the harness' 60 s per-check budget with no leg ever satisfied: the emulator's control plane accepts the calls but the ALB data plane it publishes never converges on the configured response, so the check's convergence polls (which allow 300–420 s on real AWS) never see a single matching answer and the check produces no graded step at all. Neither cause is covered by an existing open issue: the closest open items are 20261206T204249Z-elbv2-3-net-new-causes-createloadbalancer-publishes-dnsname.md and 20261212T022042Z-elbv2-loadbalancer-dnsname-published-as-elb-localhost-host.md (DNSName published as an unserved authority), 20261127T000000Z-elbv2-an-instance-targets-own-server-and-an-nlb-node-address.md and 20261116T083232Z-elbv2-2-net-new-causes-the-alb-data.md (ALB data plane never answers) and 20261210T001948Z-elbv2-the-cloudformation-listenerrule-priority-collision-update-lifecycle.md (a different CFN ListenerRule lifecycle); none of them carries the two replay keys below, so these two scenarios are still unexercised.

Cause 1 of 2: the CloudFormation ALB rule-update / target-group-replacement / deletion-protection lifecycle never reaches its first graded leg.
AWS: recorded behavior only for the data-plane legs, plus the modeled control plane. On real AWS the stack reaches CREATE_COMPLETE; two listener rules matching the same path let the LOWER priority number win, so GET http://<AlbDns>/a answers 200 with the winning rule's fixed-response body and GET http://<AlbDns>/unmatched answers 503 (the listener default action forwards to a target group with no registered targets, and the load balancer itself answers 503). An in-place ListenerRule property update keeps the same RuleArn while the live answer changes; a TargetGroup Name change replaces the group (new TargetGroupArn, listener default action repointed, the old group gone — DescribeTargetGroups then refuses with TargetGroupNotFound and the fixed message "One or more target groups not found"); with deletion_protection.enabled=true a DeleteStack ends DELETE_FAILED with the Alb resource DELETE_FAILED and the load balancer still active, an UpdateStack on that stack is refused ValidationError "Stack:<stackId> is in DELETE_FAILED state and can not be updated." (fixed text, with the stack id taken from the request), and after ModifyLoadBalancerAttributes clears protection the retried delete reaches DELETE_COMPLETE.
Emulator: the check is killed at 60 s before any of those legs is graded. The scenario spends its whole budget polling the stack and then the published ALB endpoint, and nothing converges: no HTTP answer matching 200/<body> or 503 is ever observed, so the first data-plane assertion (the priority-10 rule winning on /a) is never satisfied.
Why: a client that provisions an ALB with listener rules through CloudFormation and then drives traffic through it gets no traffic at all on the emulator; rule priority, in-place rule update, target-group replacement and deletion-protection semantics are all unverifiable, and an application test suite that asserts on the served body or on the 503 of an empty target group hangs rather than failing fast.
Fix: the ELBv2 data plane — the listener/rule forwarding and fixed-response path that serves the published load-balancer endpoint, and its wiring to the CloudFormation-provisioned listener rules and target groups; secondarily the load-balancer deletion-protection handling in DeleteLoadBalancer/CloudFormation stack delete.
Traces: elbv2.deploy-elbv2-1-rule-update-tg-replace-deletion-protection ([mismatch] "Check timed out after 60.0s").

Cause 2 of 2: the HTTPS listener's response-header attributes (routing.http.response.server.enabled, routing.http.response.strict_transport_security.header_value) are never observable on the wire.
AWS: Smithy: DescribeListenerAttributes/ModifyListenerAttributes (input ListenerArn required, Attributes list of ListenerAttribute; errors ListenerNotFound, InvalidConfigurationRequest). Recorded behavior for the data-plane effect: a fresh HTTPS listener reads back routing.http.response.server.enabled="true" and routing.http.response.strict_transport_security.header_value=""; with the defaults the load balancer adds Server: awselb/2.0 to responses the target did not set Server on and to its own fixed-response answers, and passes a target's own Server value through unchanged. After setting server.enabled=false and an HSTS value, every response on that listener drops the awselb/2.0 Server header, a target's own Server header still passes through, and the configured Strict-Transport-Security value is added exactly once beside any HSTS header the target sent. Restoring both attributes restores the defaults.
Emulator: the check is killed at 60 s with the default (control) leg never satisfied — the listener serves none of the three paths (a Lambda-target forward on /bare and /own, a fixed-response rule on /fixed) with the expected status/body, so the attribute effect on Server and Strict-Transport-Security is never reached.
Why: a client relying on the ALB to strip its Server header and to inject HSTS (a common security-header requirement) sees neither behavior, and cannot tell from the emulator whether its ModifyListenerAttributes call had any effect, because the response headers the attributes govern are never produced.
Fix: the ELBv2 HTTPS listener data plane (TLS termination plus forward-to-lambda and fixed-response actions) and the response-header injection/removal stage that reads the listener attributes; the attribute store itself reads back correctly.
Traces: elbv2.elbv2attr-deep-elbv2-1-server-header-removed-and-hsts-injected ([mismatch] "Check timed out after 60.0s").

## Evidence
Suite report (behavioral replay, 597/676 passed):

### elbv2
#### [mismatch] elbv2.deploy-elbv2-1-rule-update-tg-replace-deletion-protection
Error: Check timed out after 60.0s
#### [mismatch] elbv2.elbv2attr-deep-elbv2-1-server-header-removed-and-hsts-injected
Error: Check timed out after 60.0s

Neither check is marked ALREADY FILED or OWNED by an open issue in the report.

Cause 1 expected (real AWS), per the check's graded legs:
- GET http://<AlbDns>/a -> 200, body = the fixed-response MessageBody of the rule with the lower Priority number ("v1", then "v1b" after the in-place update), five consecutive matching GETs.
- GET http://<AlbDns>/unmatched -> 503 from the load balancer (default action forwards to an empty target group).
- in-place rule update: RuleArn unchanged, DescribeRules Priority "5", FixedResponseConfig.MessageBody "v1b".
- TargetGroup Name change: new TargetGroupArn, listener default action repointed to it, same ListenerArn, DescribeTargetGroups on the old ARN -> TargetGroupNotFound / "One or more target groups not found".
- deletion_protection.enabled=true: DeleteStack -> DELETE_FAILED, Alb resource DELETE_FAILED, load balancer State.Code "active"; UpdateStack -> ValidationError "Stack:<stackId> is in DELETE_FAILED state and can not be updated."; after clearing protection, DELETE_COMPLETE, then LoadBalancerNotFound / "One or more load balancers not found".
Cause 1 actual (emulator): no leg graded — the check consumed its whole 60 s budget; no matching HTTP answer was ever observed at the published load-balancer endpoint.

Cause 2 expected (real AWS):
- defaults: /bare -> 200 "TARGET:/bare" with Server: [awselb/2.0] and no Strict-Transport-Security; /own -> 200 "TARGET:/own" with the target's own Server: sim2real-origin/7.3 and its own HSTS value; /fixed -> 200 "ALB-FIXED" with Server: [awselb/2.0].
- after ModifyListenerAttributes(routing.http.response.server.enabled=false, routing.http.response.strict_transport_security.header_value=<value>): no Server header on /bare and /fixed, the target's own Server still present on /own, and the configured HSTS value present exactly once on every response.
- after restoring both attributes: the default behavior returns.
Cause 2 actual (emulator): DescribeListenerAttributes reads back the expected defaults, but the listener serves none of the three paths, so the control leg is never satisfied and the check is killed at 60 s with no header assertion reached.

## Steps to Reproduce
Cause 1 (elbv2.deploy-elbv2-1-rule-update-tg-replace-deletion-protection):
1. CreateStack a template owning a VPC, two subnets in two available AZs, an IGW + default route, a security group open on 80, an internet-facing AWS::ElasticLoadBalancingV2::LoadBalancer, a TargetGroup, an HTTP:80 Listener whose default action forwards to the (empty) target group, and two ListenerRules on path-pattern /a with Priority 10 and 50 returning different fixed-response bodies. Wait for CREATE_COMPLETE.
2. GET http://<Outputs.AlbDns>/a — expect 200 with the Priority-10 rule's body, repeatedly; GET http://<Outputs.AlbDns>/unmatched — expect 503. On the emulator neither ever answers as expected and the scenario burns its budget here.
3. UpdateStack changing only the first rule's priority (10 -> 5) and body — expect UPDATE_COMPLETE, the same RuleArn, DescribeRules Priority "5", and the new body served.
4. UpdateStack changing the TargetGroup Name — expect UPDATE_COMPLETE, a new TargetGroupArn, the same ListenerArn repointed, and DescribeTargetGroups on the old ARN refused TargetGroupNotFound "One or more target groups not found".
5. UpdateStack setting deletion_protection.enabled=true, then DeleteStack — expect DELETE_FAILED with the Alb resource DELETE_FAILED and the load balancer still active; UpdateStack on it — expect ValidationError "Stack:<stackId> is in DELETE_FAILED state and can not be updated."; ModifyLoadBalancerAttributes to false, DeleteStack again — expect DELETE_COMPLETE.

Cause 2 (elbv2.elbv2attr-deep-elbv2-1-server-header-removed-and-hsts-injected):
1. Import a self-signed server certificate; create a Lambda function that answers 200 "TARGET:<path>" and, on /own only, sets its own Server and Strict-Transport-Security headers; create a lambda-type target group, grant elasticloadbalancing.amazonaws.com lambda:InvokeFunction and RegisterTargets the function.
2. Create an own VPC/subnets/SG open on 443 and an internet-facing ALB; wait for active; CreateListener HTTPS:443 with that certificate, default action forward to the lambda target group, plus a Priority-10 rule on path-pattern /fixed returning fixed-response 200 "ALB-FIXED".
3. DescribeListenerAttributes — routing.http.response.server.enabled is "true" and routing.http.response.strict_transport_security.header_value is "".
4. HTTPS GET /bare, /own and /fixed at the load balancer's published endpoint and inspect Server and Strict-Transport-Security. On the emulator none of the three paths answers 200 with the expected body, so the check never gets past this control leg.
5. ModifyListenerAttributes setting routing.http.response.server.enabled=false and routing.http.response.strict_transport_security.header_value=<value>, re-GET the three paths and check the headers, then restore both attributes and check the defaults return.
