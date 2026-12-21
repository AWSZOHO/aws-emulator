Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: c27e1fbf71f3bbb06e6b6460eeaf625bf5d2d6a6

# ecr__eks__logs: the ECR-read-only managed node group deploy-and-pull scenario reaches no verdict — the check is killed at its 60s budget

> _Note: this issue was identified against the code base at commit `c27e1fbf71f3bbb06e6b6460eeaf625bf5d2d6a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
ONE root cause.

Cause 1 of 1: an EKS managed node group whose node role carries AmazonEC2ContainerRegistryReadOnly never settles into an observable runnable data plane, so the whole deploy-and-pull scenario is killed before it can assert anything.
AWS: recorded behavior only — the model says nothing about settlement timing. The recording shows a CloudFormation stack that declares an AWS::IAM::Role for the cluster (AmazonEKSClusterPolicy), an AWS::IAM::Role for the nodes (AmazonEC2ContainerRegistryReadOnly among its managed policies), an AWS::EKS::Cluster and an AWS::EKS::Nodegroup reaching CREATE_COMPLETE; the cluster becoming ACTIVE with a reachable API endpoint; the node group becoming ACTIVE with at least one node reported Ready to kubectl; and a pod whose image comes from a private ECR pull-through cache repository being scheduled onto that node and running to completion. Every one of those is an observable the check polls for.
Emulator: the check's process outlives its 60 s budget and is killed — "the check timed out: its process outlived its 60s budget and was killed". No assertion in the check is ever reached, so the scenario produces no verdict at all. The check's own waits are far longer than the budget, which means the emulator never reaches the first settled state the check polls for rather than reaching a wrong one.
Why: a client that provisions an EKS managed node group and then waits for a Ready node — which is what every eksctl/CDK/CloudFormation EKS workflow and every CI job doing an ECR pull on a node does — waits forever. The scenario cannot distinguish "the node role grants ECR read" from "it does not", so the capability this check exists to prove is untestable against the emulator and anything built on a node group hangs instead of failing.
Fix: the EKS node-group lifecycle in the eks service state (node-group and cluster status progression to ACTIVE and the registration of a Ready node into the served cluster data plane), and whatever drives the pod schedule-and-pull on that node.
Traces: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

The suite did not mark this check as owned by any open issue, so it is filed here. Open issues that describe a similar symptom for sibling checks of this family and are named for context, not as coverage: 20261205T215834Z-ecr-eks-logs-2-net-new-root-causes--r3.md (EKS control-plane logging produces no log group — a different observable), 20261217T001232Z-ecr-eks-logs-a-managed-node-group-whose.md, 20261217T083901Z-ecr-eks-logs-the-eks-managed-nodegroup-ecr.md and 20261218T045734Z-ecr-eks-logs-an-eks-managed-node-group-326960.md.

## Evidence
Replayed against the emulator (suite simparity-behavioral-aws-v1).

ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy [mismatch]:
  Error: the check timed out: its process outlived its 60s budget and was killed

No assertion message was produced, because the process never got past its polling loops. The check (SERVICES = ["ecr", "eks", "logs"], tags axis:happy-path, cap:c3, cap:c4, concern:deploy, concern:e2e, dp:native) calls simparity.require_tools("kubectl", "aws") first and did NOT fail there, so the runner had both tools: the hang is in waiting on emulator state, not on a missing tool. It then creates a CloudFormation stack with ClusterRole (arn:aws:iam::aws:policy/AmazonEKSClusterPolicy), NodeRole (arn:aws:iam::aws:policy/AmazonEC2ContainerRegistryReadOnly), an AWS::EKS::Cluster and an AWS::EKS::Nodegroup over the default-VPC subnets, and waits for a Ready node and a pod that pulls from a private ECR pull-through cache repository.

## Steps to Reproduce
Boot the emulator with kubectl and the aws CLI available to the client.

1. cfn = boto3.client("cloudformation", endpoint_url=<emulator>); create a stack whose template declares: an AWS::IAM::Role trusting eks.amazonaws.com with ManagedPolicyArns [arn:aws:iam::aws:policy/AmazonEKSClusterPolicy]; an AWS::IAM::Role trusting ec2.amazonaws.com with AmazonEC2ContainerRegistryReadOnly among its ManagedPolicyArns; an AWS::EKS::Cluster over the default VPC subnets; and an AWS::EKS::Nodegroup on that cluster using the node role.
2. Wait for the stack to reach CREATE_COMPLETE, then eks.describe_cluster(name=<cluster>) must report status ACTIVE with an endpoint and certificateAuthority usable in a kubeconfig, and eks.describe_nodegroup(...) must report status ACTIVE.
3. `kubectl get nodes` against that cluster must report at least one node in Ready state.
4. Create an ECR pull-through cache repository, then schedule a pod whose image is that repository and wait for it to run to completion.

Expected: each step settles and the pod completes. Observed: the flow never settles; the check process is killed at its 60 s budget with no assertion reached.
