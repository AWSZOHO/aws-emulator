Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__elbv2.blue-green-advanced-configuration-without-role-rejected ecs__elbv2.create-linear-service-without-load-balancer-role-rejected ecs__elbv2.blue-green-alternate-target-group-equal-to-primary-rejected ecs__elbv2.create-linear-service-alternate-target-group-same-as-primary-rejected ecs__elbv2.canary-percent-above-one-hundred-rejected ecs__elbv2.service-with-six-target-groups-rejected ecs__elbv2.listener-without-a-port-rejected
Issue-Key: ecs__elbv2.blue-green-advanced-configuration-without-role-rejected|_refusal#25|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ecs__elbv2.create-linear-service-without-load-balancer-role-rejected|_error#6|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: ecs__elbv2.blue-green-alternate-target-group-equal-to-primary-rejected|_refusal#30|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ecs__elbv2.create-linear-service-alternate-target-group-same-as-primary-rejected|_error#6|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: ecs__elbv2.canary-percent-above-one-hundred-rejected|_error#21|AssertionError|raise AssertionError(f"the call was accepted: {str(result)[:200]}")
Issue-Key: ecs__elbv2.service-with-six-target-groups-rejected|run#30|AssertionError|assert message == _EXPECTED_MESSAGE, (
Issue-Key: ecs__elbv2.listener-without-a-port-rejected|_refused#16|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# ecs__elbv2: 5 net-new causes — CreateService accepts invalid blue/green, linear and canary load-balancer configurations, and CreateListener accepts no Port

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
Five independent validation root causes on the ECS/ELBv2 control path. Every one is an operation that AWS refuses and the emulator accepts (or refuses with the wrong message), so invalid state is created.

Cause 1 of 5: advancedConfiguration without roleArn is accepted.
  AWS:      recorded behavior only (the ECS Smithy model carries advancedConfiguration as a structure with no required-member constraint on roleArn). AWS refuses CreateService whose loadBalancers[].advancedConfiguration omits roleArn with code ClientException and the message 'roleArn is required but was blank for <target-group-arn>' — fixed text 'roleArn is required but was blank for', then the primary targetGroupArn from the request — and creates no service (DescribeServices answers failures [{reason: MISSING}]).
  Emulator: returns HTTP 200 and creates an ACTIVE service whose loadBalancers[0].advancedConfiguration carries alternateTargetGroupArn and productionListenerRule with no roleArn, for both BLUE_GREEN and LINEAR strategies.
  Why:      a service that ECS could never run (it has no role to mutate the listener rule) is reported ACTIVE; the deployment then fails opaquely instead of the create being refused.
  Fix:      CreateService validation of loadBalancers[].advancedConfiguration.
  Traces:   ecs__elbv2.blue-green-advanced-configuration-without-role-rejected, ecs__elbv2.create-linear-service-without-load-balancer-role-rejected

Cause 2 of 5: alternateTargetGroupArn equal to the primary targetGroupArn is accepted.
  AWS:      recorded behavior only. AWS refuses with code ClientException and the message 'Duplicate alternateTargetGroupArn found: <target-group-arn>' — fixed text 'Duplicate alternateTargetGroupArn found: ' followed by the duplicated group ARN from the request — and creates no service.
  Emulator: returns HTTP 200 and creates an ACTIVE service whose advancedConfiguration.alternateTargetGroupArn is byte-identical to loadBalancers[0].targetGroupArn, under both BLUE_GREEN and LINEAR.
  Why:      a blue/green or linear deployment with one group for both colours can never shift traffic; the caller only discovers it mid-deployment.
  Fix:      CreateService validation — reject when alternateTargetGroupArn equals the primary targetGroupArn.
  Traces:   ecs__elbv2.blue-green-alternate-target-group-equal-to-primary-rejected, ecs__elbv2.create-linear-service-alternate-target-group-same-as-primary-rejected

Cause 3 of 5: canaryPercent above 100.0 is accepted.
  AWS:      recorded behavior only. deploymentConfiguration.canaryConfiguration.canaryPercent is bounded at 100.0 inclusive; 100.1 is refused with code InvalidParameterException and the message 'Canary percent must be between 0.1 and 100.0 inclusive' (entirely fixed text), and no service is created. Exactly 100.0 is accepted and reads back as 100.0.
  Emulator: returns HTTP 200 and creates the service for canaryPercent 100.1.
  Why:      a nonsensical canary share is persisted; the traffic shift is undefined and the caller never learns its request was out of range.
  Fix:      CreateService validation of canaryConfiguration.canaryPercent.
  Traces:   ecs__elbv2.canary-percent-above-one-hundred-rejected

Cause 4 of 5: six load-balancer configurations are refused with the wrong code and message.
  AWS:      recorded behavior only. AWS refuses more than five loadBalancers entries on one ECS service with the message 'Maximum 5 load balancer configurations allowed per ECS service.  Currently 6 load balancer configurations in request.' — fixed text 'Maximum 5 load balancer configurations allowed per ECS service.  Currently ' (note the two spaces after the first sentence), the count taken from the request, then ' load balancer configurations in request.'
  Emulator: refuses with the generic constraint message 'load balancers can have at most 5 items.' — a Smithy list-length message, not the ECS service message.
  Why:      the message is a requirement; a caller matching the ECS wording, or a human reading it, gets a generic model-shaped string that names neither the limit's subject nor the submitted count.
  Fix:      the CreateService handler's loadBalancers cardinality validation message (do not let the generic list-length constraint produce the refusal).
  Traces:   ecs__elbv2.service-with-six-target-groups-rejected

Cause 5 of 5: CreateListener without Port is accepted.
  AWS:      Smithy: CreateListener.Port is a Port integer with range min 1 max 65535 and is NOT required by the model, but AWS refuses an HTTP listener submitted without one with code ValidationError and the message 'A listener port must be specified' (entirely fixed text), creating no listener.
  Emulator: returns HTTP 200 and creates a listener with no Port member in the response at all (Protocol 'HTTP', no 'Port' key).
  Why:      a portless listener is persisted and later reads back without Port, so every consumer that indexes listeners by port — and the data plane itself — has an unroutable listener.
  Fix:      CreateListener validation in the elbv2 handler.
  Traces:   ecs__elbv2.listener-without-a-port-rejected

## Evidence
Cause 1: CreateService(...advancedConfiguration without roleArn) -> HTTP 200, service '<name>-norole' status ACTIVE; expected ('ClientException', 'roleArn is required but was blank for <blue-target-group-arn>').
Cause 2: CreateService(alternateTargetGroupArn == targetGroupArn) -> HTTP 200, ACTIVE service echoing the same ARN twice; expected ('ClientException', 'Duplicate alternateTargetGroupArn found: <target-group-arn>').
Cause 3: CreateService(canaryConfiguration.canaryPercent=100.1) -> 'AssertionError: the call was accepted: {serviceArn: ...}'; expected ('InvalidParameterException', 'Canary percent must be between 0.1 and 100.0 inclusive').
Cause 4: 'AssertionError: six target groups were refused with message \'load balancers can have at most 5 items.\', expected \'Maximum 5 load balancer configurations allowed per ECS service.  Currently 6 load balancer configurations in request.\''
Cause 5: CreateListener(LoadBalancerArn, Protocol='HTTP', DefaultActions=[forward]) with no Port -> HTTP 200 and a listener whose response has no 'Port' key; expected ('ValidationError', 'A listener port must be specified').

## Steps to Reproduce
Replay the ecs__elbv2 checks in trace_ids. Minimal repros: (1) CreateService with deploymentConfiguration.strategy BLUE_GREEN (and again LINEAR) and loadBalancers[0].advancedConfiguration carrying alternateTargetGroupArn + productionListenerRule but no roleArn; (2) the same request with alternateTargetGroupArn set to the primary targetGroupArn; (3) the same with canaryConfiguration.canaryPercent = 100.1 under strategy CANARY; (4) CreateService with six loadBalancers entries; (5) elbv2 CreateListener on an ALB with Protocol=HTTP and DefaultActions but no Port.
