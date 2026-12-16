Issue-Source: trace-sweep-divergence
Issue-Trace: codedeploy-update-deployment-group-target-validation-errors
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codedeploy-update-deployment-group-target-validation-errors
Issue-Shape-Id: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Key: codedeploy|UpdateDeploymentGroup|4xx->2xx|$
Issue-Key: codedeploy|UpdateDeploymentGroup|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Commit: 7b20a58c3f6296f9bcefadf670f304fb553393eb

# CodeDeploy UpdateDeploymentGroup accepts a WITH_TRAFFIC_CONTROL group whose elbInfoList names no load balancer

> _Note: this issue was identified against the code base at commit `7b20a58c3f6296f9bcefadf670f304fb553393eb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDeploymentGroup

## Description
One net-new cause in UpdateDeploymentGroup's validation of loadBalancerInfo.elbInfoList for a deployment group whose deploymentStyle.deploymentOption is WITH_TRAFFIC_CONTROL.

Cause 1 of 1 - an elbInfoList entry that names no Classic Load Balancer is accepted instead of refused.

AWS: Smithy (services/service-com-amazonaws-codedeploy-codedeploy-20141006/smithy-model/com-amazonaws-codedeploy-codedeploy-20141006.json) binds InvalidLoadBalancerInfoException to UpdateDeploymentGroup (errorKind client, httpError 400, doc: 'An invalid load balancer name, or no load balancer name, was specified.'). LoadBalancerInfo.elbInfoList is documented as 'An array that contains information about the load balancers to use for load balancing in a deployment. If you're using Classic Load Balancers, specify those load balancers in this array.', and ELBInfo.name as 'For blue/green deployments, the name of the Classic Load Balancer that is used to route traffic from original instances to replacement instances in a blue/green deployment. For in-place deployments, the name of the Classic Load Balancer that instances are deregistered from...'. DeploymentStyle.deploymentOption 'Indicates whether to route deployment traffic behind a load balancer.' So when the deployment group routes traffic behind a load balancer (deploymentOption WITH_TRAFFIC_CONTROL) and the supplied elbInfoList carries an entry whose name is absent or empty, AWS refuses the whole call with HTTP 400, error code (JSON 1.1 $.__type) 'InvalidLoadBalancerInfoException' and the message 'The specification for load balancing in the deployment group is invalid. The deploymentOption value is set to WITH_TRAFFIC_CONTROL, but no load balancer name has been specified in elbInfoList.' Every word of that message is FIXED text for this error class - it names the member path (elbInfoList) and the enum value (WITH_TRAFFIC_CONTROL) as constants of the rule, not as values echoed from the request; there is no variable part interpolated from the request or from state. Nothing is written: the group keeps whatever loadBalancerInfo it already held.

Emulator: the same request answers HTTP 200 with an EMPTY JSON body ({}) - no error code, no message, and not even the modeled UpdateDeploymentGroupOutput member - and the nameless entry is persisted, so the following GetDeploymentGroup reports deploymentGroupInfo.loadBalancerInfo = {'elbInfoList': [{'name': ''}]}, a shape AWS would never hold.

Why: a client cannot discover that its traffic-control configuration is unusable. The refusal is the only signal that WITH_TRAFFIC_CONTROL requires a named load balancer, so IaC/CI validated against the emulator passes and then fails on the first real UpdateDeploymentGroup; a negative test asserting 'this configuration must be rejected' passes vacuously; and because the malformed value REPLACES the group's previously valid loadBalancerInfo, every later read of the group and every deployment created from it carries a load-balancer specification with no load balancer. An SDK caller also sees a success whose body is empty rather than the modeled output.

Fix: the UpdateDeploymentGroup handler's loadBalancerInfo validation in services/service-com-amazonaws-codedeploy-codedeploy-20141006 - cross-check deploymentStyle.deploymentOption against elbInfoList before any state is written, raise the modeled InvalidLoadBalancerInfoException (400) with AWS's message, and leave the stored loadBalancerInfo untouched on refusal. The same rule belongs on CreateDeploymentGroup, which shares this validation.

Related open issues that do NOT cover this cause or carry its replay key: 20261211T040515Z-codedeploy-updatedeploymentgroup-accepts-malformed-ecs-loadbalancerinfo-neither-the-traffic.md (the ECS targetGroupPairInfoList traffic-route and target-group-pair rules, a different member and different modeled errors) and 20261209T141401Z-codedeploy-deployment-group-responses-serialize-empty-members-aws.md (how GetDeploymentGroup serializes the already-stored value, not the missing refusal that let it be stored).

Traces: codedeploy-update-deployment-group-target-validation-errors#task#7.

## Evidence
Wire replay of simparity-wire-aws-v1 (74 fixtures, 577 steps, 496 passed, 81 mismatched).

[mismatch] fixture codedeploy-update-deployment-group-target-validation-errors, step task#7, operation UpdateDeploymentGroup
  expected_status 400, actual_status 200
  detail: status: expected 400, got 200
          $: empty_body (expected {'__type': 'InvalidLoadBalancerInfoException', 'message': 'The specification for load balancing in the deployment group is invalid. The deploymentOption value is set to WITH_TRAFFIC_CONTROL, but no load balancer name has been specified in elbInfoList.'}, got {})

Expected (AWS): HTTP 400, $.__type 'InvalidLoadBalancerInfoException', $.message 'The specification for load balancing in the deployment group is invalid. The deploymentOption value is set to WITH_TRAFFIC_CONTROL, but no load balancer name has been specified in elbInfoList.' (entirely fixed text for this error class).
Observed: HTTP 200 with body {} and the nameless elbInfoList entry stored - visible in the same fixture at task#8/task#10, where GetDeploymentGroup returns deploymentGroupInfo.loadBalancerInfo {'elbInfoList': [{'name': ''}]}.

Earlier steps of the fixture perform accepted UpdateDeploymentGroup calls that read back correctly, so the divergence is specific to the missing refusal rather than to the operation as a whole.

## Steps to Reproduce
1. Boot the emulator and replay fixture codedeploy-update-deployment-group-target-validation-errors.
2. codedeploy CreateApplication(computePlatform='Server'); CreateDeploymentGroup with a service role and deploymentStyle={'deploymentType':'IN_PLACE','deploymentOption':'WITH_TRAFFIC_CONTROL'}.
3. Step task#7: UpdateDeploymentGroup(applicationName=<app>, currentDeploymentGroupName=<group>, deploymentStyle={'deploymentOption':'WITH_TRAFFIC_CONTROL', ...}, loadBalancerInfo={'elbInfoList':[{'name':''}]}) - i.e. an elbInfoList entry that names no Classic Load Balancer.
4. Expect HTTP 400 with $.__type 'InvalidLoadBalancerInfoException' and $.message 'The specification for load balancing in the deployment group is invalid. The deploymentOption value is set to WITH_TRAFFIC_CONTROL, but no load balancer name has been specified in elbInfoList.'; observe HTTP 200 with an empty body {}.
5. Call GetDeploymentGroup for the same group: the refusal must have written nothing, but the emulator reports loadBalancerInfo {'elbInfoList': [{'name': ''}]}.
6. Re-replay codedeploy-update-deployment-group-target-validation-errors#task#7 to confirm the fix.
