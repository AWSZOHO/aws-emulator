Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codedeploy__ecs__elbv2.ecs-blue-green-deployment-moves-listener-from-blue-to-green
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: ebf7eb769b29483587fbc5c881961ef8144e24b9

# An ECS blue/green CodeDeploy deployment never completes, so the ALB listener's default rule never moves from the blue to the green target group

> _Note: this issue was identified against the code base at commit `ebf7eb769b29483587fbc5c881961ef8144e24b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeployment

## Description
Cause 1 of 1: a CodeDeploy ECS blue/green deployment never reaches a terminal status, so the listener cutover it is supposed to perform never happens.

AWS: CreateDeployment against an ECS deployment group whose loadBalancerInfo names a blue and a green target group and a production listener creates a replacement task set, shifts production traffic to the green target group, and the deployment reaches the terminal status 'Succeeded'. GetDeployment then reports that status, and DescribeRules on the production listener shows the default rule's forward action pointing at the GREEN target group rather than the blue one it pointed at before the deployment. Smithy (codedeploy, services/service-com-amazonaws-codedeploy-codedeploy-20141006): CreateDeployment returns only deploymentId and models none of the progression itself; GetDeployment returns deploymentInfo and models DeploymentDoesNotExistException / DeploymentIdRequiredException / InvalidDeploymentIdException only. The progression and the listener swap are therefore recorded behavior only: the requirement is that the deployment reaches a terminal status and that a 'Succeeded' ECS blue/green deployment has actually re-pointed the listener's default forward action at the green target group.

Emulator: the deployment never settles. The check polls GetDeployment for a status in {Succeeded, Failed, Stopped} and the whole check process is killed at its budget before any terminal status is seen — 'Error: the check timed out: its process outlived its 60s budget and was killed'. Because the poll never returns, neither the terminal-status assertion nor the DescribeRules assertion on the listener's default rule is ever graded: no terminal deployment status and no blue-to-green listener move is observable. Note the replay captured only the kill, not an emulator response body, so the failing call inside the poll is not pinned down by the report; what IS established is that the scenario produces no terminal status inside the window.

Why: any client that drives an ECS blue/green release and waits for the deployment to finish — the AWS CLI's deployment waiters, CDK/CodePipeline ECS blue-green deploy stages, or a release script polling GetDeployment — blocks indefinitely against the emulator instead of completing or failing. Worse, a client that only checks for 'Succeeded' and then assumes traffic moved would, if the status were ever reported, still be serving the blue revision, because the listener's default forward action is never re-pointed at the green target group.

Fix: the deployment lifecycle behind the codedeploy CreateDeployment/GetDeployment handlers, and the ELBv2 listener state it must drive for an ECS blue/green deployment group — the deployment must reach a terminal status, and on success the production listener's default forward action must be rewritten from the blue target group to the green one.

Related but not covering: 20261217T010516Z-codedeploy-ec2-ecs-elbv2-iam-an-ecs-all-at-once-blue-green-codedeploy.md reports the same family of non-progression for the all-at-once variant, asserted on the ECS primary task set under a different service heading; it does not carry this check's replay key and does not cover the listener-rule cutover asserted here.

Traces: codedeploy__ecs__elbv2.ecs-blue-green-deployment-moves-listener-from-blue-to-green.

## Evidence
Expected (AWS): after CreateDeployment on an ECS blue/green deployment group, GetDeployment eventually reports deploymentInfo.status == 'Succeeded', and DescribeRules(ListenerArn=<production listener>) then shows the IsDefault rule's forward action with TargetGroupArn == the GREEN target group ARN (it was the BLUE target group ARN before the deployment, which the check verifies as a precondition and which held).

Actual (emulator): the GetDeployment poll for a terminal status in {Succeeded, Failed, Stopped} never settles; the check process is killed at its budget — 'Error: the check timed out: its process outlived its 60s budget and was killed'. No terminal status is ever reported and the listener's default forward action is never observed moving to the green target group. The report records the kill only, with no emulator response body for the hanging call.

## Steps to Reproduce
1. Create a VPC with subnets and a security group, and an ALB with a production listener whose default rule forwards to a BLUE target group, plus a second GREEN target group.
2. Create an ECS cluster and a service using the CODE_DEPLOY deployment controller, registered behind the blue target group, and wait for a running task and a healthy blue target.
3. Confirm DescribeRules on the listener shows the default rule forwarding to the blue target group.
4. Create a CodeDeploy service role, an application with computePlatform ECS, and an ECS deployment group naming the cluster, the service, the blue and green target group names and the production listener ARN.
5. Register a new task-definition revision and call CreateDeployment with an ECS revision naming it.
6. Poll GetDeployment for a terminal status: observe it never reaches Succeeded/Failed/Stopped, and DescribeRules still shows the default rule forwarding to the blue target group.
