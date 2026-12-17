Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codedeploy__ecs__elbv2.ecs-blue-green-deployment-moves-listener-from-blue-to-green
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# codedeploy__ecs__elbv2: the blue/green deployment that moves the listener from blue to green never completes — the check exhausts its budget

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeployment

## Description
Cause 1 of 1: the CodeDeploy ECS deployment never reaches a terminal status and the listener is never moved.
  AWS:      recorded behavior only. A CodeDeploy ECS blue/green deployment reaches a terminal status (Succeeded) and rewrites the production listener's default action from the blue target group to the green one.
  Emulator: the check's process outlives its 60 s budget and is killed — none of the terminal statuses ('Succeeded', 'Failed', 'Stopped') is ever reached, so the listener move cannot be observed.
  Why:      the central CodeDeploy-to-ELBv2 state transition is unavailable; a caller polling GetDeployment hangs and traffic is never cut over.
  Fix:      the CodeDeploy deployment state machine for the ECS compute platform and the ModifyListener cutover it performs.
  Traces:   codedeploy__ecs__elbv2.ecs-blue-green-deployment-moves-listener-from-blue-to-green

## Evidence
Error: the check timed out: its process outlived its 60s budget and was killed. The check polls for one of ('Succeeded','Failed','Stopped'); none is reached, and the listener's default action is never observed moving from the blue to the green target group.

## Steps to Reproduce
Create an ECS service with the CODE_DEPLOY controller plus blue/green target groups and a production listener, register a CodeDeploy application and deployment group, CreateDeployment with a new revision, and poll GetDeployment for a terminal status while reading DescribeListeners for the default action's target group.
