Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task ecs.e2e-daemon-instance-join-schedules-task-consequence
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: f5df0a6e2e9d15140fe65fdf5373a4012dd038d4

# ecs: a CloudFormation ASG-backed AWS::ECS::CapacityProvider never registers a container instance, so RunTask with its capacityProviderStrategy never places a task

> _Note: this issue was identified against the code base at commit `f5df0a6e2e9d15140fe65fdf5373a4012dd038d4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
One net-new root cause under the `### ecs` heading of this replay. The failing check carried neither an ALREADY FILED nor an OWNED by marker, so the replay placed it on no existing issue; every other `### ecs` failure in this run was marked OWNED and skipped.

Cause 1 of 1: EC2 capacity declared through an ASG-backed capacity provider never materialises as usable capacity. No container instance ever registers into the cluster the provider is associated with, so RunTask naming that provider in its capacityProviderStrategy never places a task and the whole scenario produces no verdict before its budget is spent.

AWS:      recorded behavior only — no Smithy constraint governs convergence. Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113): RunTask.capacityProviderStrategy -> CapacityProviderStrategy (list), output {tasks: Tasks, failures: Failures}, errors ClientException/400, ClusterNotFoundException/400, InvalidParameterException/400, ConflictException/400, UnsupportedFeatureException/400, AccessDeniedException/403, ServerException/500; ListContainerInstances takes status -> ContainerInstanceStatus and returns containerInstanceArns. The recording stands up a CloudFormation stack holding AWS::ECS::Cluster, an AWS::EC2::LaunchTemplate over the AMI published at SSM parameter /aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id, an AWS::AutoScaling::AutoScalingGroup of one instance (Min/Max/Desired 1), an AWS::ECS::CapacityProvider over that ASG (ManagedScaling ENABLED, TargetCapacity 100, ManagedTerminationProtection DISABLED) and AWS::ECS::ClusterCapacityProviderAssociations binding provider to cluster. The ASG's instance then joins the cluster: ListContainerInstances(cluster=<cluster>, status='ACTIVE') returns an ARN, and DescribeContainerInstances for it reads status 'ACTIVE' with agentConnected true. A RunTask(cluster=<cluster>, taskDefinition=<bridge-mode family>, count=1, capacityProviderStrategy=[{capacityProvider:<provider name>, weight:1}]) then answers 200 with an empty `failures` list, and the returned task settles at lastStatus 'RUNNING' with launchType 'EC2' and containerInstanceArn equal to that registered instance.

Emulator: the scenario never reaches any of those assertions. Replay verdict: `[mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task — Error: the check timed out: its process outlived its 60s budget and was killed`. The check's container-instance poll (ListContainerInstances(status='ACTIVE') + DescribeContainerInstances, capped at 600 s) never observes an ACTIVE, agent-connected instance for the provider's ASG, so RunTask and the placement assertions are never executed. No error code and no refusal are produced — the cluster simply stays empty of container instances indefinitely while the stack reports success.

Why:      a client that declares EC2 capacity through a capacity provider gets a cluster that reports a healthy stack and a healthy provider association but holds no capacity. Any RunTask or CreateService that names the provider sits in PENDING forever with an empty `failures` list, so there is nothing for the client to branch on: there is neither a placed task nor a documented refusal. Every capacity-provider-driven workflow (provider-backed RunTask, provider-default cluster strategies, scale-from-ASG deployments) stalls silently instead of placing work or failing loudly.

Fix:      the capacity-provider reconciliation path of the ecs service — associating an ASG-backed provider with a cluster must lead to container-instance registration (DescribeContainerInstances reporting status ACTIVE and agentConnected true for the ASG's instances), and RunTask's capacityProviderStrategy resolution must place onto those instances with launchType EC2 and containerInstanceArn set, or else answer with a modeled refusal/`failures` entry rather than remaining PENDING.

Traces:   ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.

Related but not covering: open issues 20261218T150504Z-ecs-a-cloudformation-provisioned-asg-backed-capacity-provider.md, 20261219T150317Z-ecs-a-cloudformation-asg-backed-aws-ecs-capacityprovider.md and 20261220T043316Z-ecs-2-net-new-causes-a-cfn-asg.md describe this same scenario in prose and even list this check among their Issue-Trace-Ids, but none of them carries this check's replay key (their Issue-Key lines name other checks), so the replay left it unowned and it is still failing; 20261028T235427Z-cloudformation-ecs-the-cdk-l2-ecs-asg-capacity.md covers the CDK L2 variant under the cloudformation__ecs heading; 20261108T150857Z-ecs-2-net-new-causes-updatecapacityprovider-is-a.md covers UpdateCapacityProvider's own semantics, not provider-backed placement; 20261207T081619Z-ecs-a-service-whose-capacity-provider-strategy-can.md covers a service recording no failed launches, not the missing registration.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 901/1109 passed (81.2%), 146 mismatched, 62 errored, 0 skipped; bootstrap_signal false. Heading `### ecs`: 551/636 (87%), 84 failed — 83 of them marked OWNED by an existing issue and skipped; the one below carries no marker.

[mismatch] ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task
  Error: the check timed out: its process outlived its 60s budget and was killed

  Expected (recording):
    - ListContainerInstances(cluster=<ClusterName>, status='ACTIVE') -> containerInstanceArns = [<arn of the ASG instance>]
    - DescribeContainerInstances(cluster=<ClusterName>, containerInstances=[<arn>]) -> status 'ACTIVE', agentConnected true
    - RunTask(cluster=<ClusterName>, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider:<CapacityProviderName>, weight:1}]) -> 200, failures = []
    - DescribeTasks -> lastStatus 'RUNNING', launchType 'EC2', containerInstanceArn = <arn>

  Actual (emulator):
    - ListContainerInstances(cluster=<ClusterName>, status='ACTIVE') -> containerInstanceArns = [] on every poll for the whole wait; no instance ever appears, so DescribeContainerInstances is never reached with a candidate.
    - The RunTask / DescribeTasks assertions are never executed; the check process is killed at its 60 s budget with nothing graded.
    - No HTTP error, no error code and no `failures` entry are produced at any point — the divergence is the absence of registration, not a wrong refusal.

  Smithy citations: RunTask.capacityProviderStrategy -> CapacityProviderStrategy; RunTaskResponse {tasks, failures}; ListContainerInstances.status -> ContainerInstanceStatus. Cluster names, provider names, task-definition families, AMI ids and ARNs in this replay are per-run values and are not part of the requirement.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Read the ECS-optimized AMI id from SSM parameter /aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id, and pick a subnet and default security group from the shared VPC.
3. CreateStack (Capabilities=[CAPABILITY_IAM], OnFailure=DELETE) with: AWS::ECS::Cluster; AWS::IAM::Role + AWS::IAM::InstanceProfile for the instance; AWS::EC2::LaunchTemplate over that AMI (UserData writing ECS_CLUSTER=<cluster> into /etc/ecs/ecs.config); AWS::AutoScaling::AutoScalingGroup with Min/Max/DesiredCapacity 1 over that launch template; AWS::ECS::CapacityProvider with AutoScalingGroupProvider {AutoScalingGroupArn: <Ref Asg>, ManagedScaling {Status ENABLED, TargetCapacity 100}, ManagedTerminationProtection DISABLED}; AWS::ECS::ClusterCapacityProviderAssociations binding the cluster to that provider with a DefaultCapacityProviderStrategy of weight 1. Wait for CREATE_COMPLETE.
4. Poll ListContainerInstances(cluster=<cluster>, status='ACTIVE') and DescribeContainerInstances on anything it returns — observed: the list stays empty, no instance ever reaches status ACTIVE with agentConnected true.
5. RegisterTaskDefinition(family=<family>, networkMode='bridge', one 128 MiB essential container) and call RunTask(cluster=<cluster>, taskDefinition=<family>, count=1, capacityProviderStrategy=[{capacityProvider:<provider>, weight:1}]); poll DescribeTasks — observed: no placement, no failures entry, lastStatus never leaves PENDING.
6. Re-replay ecs.deploy-ecs-capacity-provider-cfn-usable-for-run-task.
