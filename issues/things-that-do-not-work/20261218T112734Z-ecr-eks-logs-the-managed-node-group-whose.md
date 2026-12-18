Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 25208730feb4a9edc212952d5e0098fe67f1a24d

# ecr__eks__logs: the managed node group whose node role carries AmazonEC2ContainerRegistryReadOnly never settles into an observable runnable data plane, so the ECR pull-through-cache deploy-and-pull flow reaches no verdict

> _Note: this issue was identified against the code base at commit `25208730feb4a9edc212952d5e0098fe67f1a24d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
Cause 1 of 1: the deploy-and-pull flow over an EKS managed node group whose node role has AmazonEC2ContainerRegistryReadOnly produces no observable answer — the check is killed at its process budget before any arm is asserted.
AWS: a CloudFormation stack that creates the cluster role, the node role with AmazonEKSWorkerNodePolicy/AmazonEKS_CNI_Policy/AmazonEC2ContainerRegistryReadOnly, the cluster and the managed node group reaches CREATE_COMPLETE; the node group becomes ACTIVE with a node that registers Ready in the cluster's Kubernetes API; a pod whose image is an ECR pull-through cache repository then pulls that image and runs to a terminal phase (Succeeded). Recorded behavior only — the recording completes the deploy, the pull and the pod's terminal phase in one session.
Emulator: nothing of that chain is observable. The replay reports 'the check timed out: its process outlived its 60s budget and was killed' — no stack status, node-group status, node readiness or pod phase is produced, so neither the ECR read-only permission's effect nor the pull itself reaches a verdict.
Why: a client that provisions a node group and waits for a workload cannot tell whether its nodes came up or whether the node role let the kubelet pull from ECR; it polls forever instead of being told either success or a permission failure.
Fix: the EKS CreateNodegroup handler and the node-group -> served-cluster data-plane projection (node registration/readiness and pod scheduling against the published Kubernetes API), so a managed node group settles into an observable runnable state within a client session, and the ECR pull path for a pull-through cache repository is reachable from it. Many open issues report this same symptom and none carries this check's replay key — this filing binds it: 20261218T071440Z-ecr-eks-logs-the-ecr-read-only-managed--r2.md, 20261218T045734Z-ecr-eks-logs-an-eks-managed-node-group-326960.md, 20261218T040451Z-ecr-eks-logs-the-ecr-read-only-managed-487108.md, 20261218T031108Z-ecr-eks-logs-the-ecr-read-only-managed-b3722f.md, 20261218T030255Z-ecr-eks-logs-an-eks-managed-node-group-f7d018.md, 20261218T015133Z-ecr-eks-logs-the-ecr-read-only-managed-b90d05.md, 20261217T210727Z, 20261217T154823Z, 20261217T141759Z, 20261217T134422Z, 20261217T083901Z, 20261217T080224Z, 20261217T032104Z, 20261216T161935Z (all ecr__eks__logs).
Traces: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

## Evidence
Check ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy:
  Error: the check timed out: its process outlived its 60s budget and was killed
Expected (from the check body): the CFN stack creating ClusterRole/NodeRole (with AmazonEC2ContainerRegistryReadOnly)/Cluster/Nodegroup reaches CREATE_COMPLETE, the node group becomes ACTIVE, a node registers Ready, and a pod using an ECR pull-through-cache image reaches a terminal Succeeded phase.
Actual: no status, phase or error is recorded at all — the process was killed at its budget, so the whole deploy-and-pull flow reaches no verdict.

## Steps to Reproduce
1. Deploy a CloudFormation stack with AWS::IAM::Role (cluster role trusting eks.amazonaws.com), AWS::IAM::Role (node role trusting ec2.amazonaws.com with AmazonEKSWorkerNodePolicy, AmazonEKS_CNI_Policy and AmazonEC2ContainerRegistryReadOnly), AWS::EKS::Cluster over two default-VPC subnets, and AWS::EKS::Nodegroup.
2. Wait for the stack to reach CREATE_COMPLETE and the node group to reach ACTIVE.
3. Through the cluster's Kubernetes API, wait for a node to report Ready, then apply a pod whose image is an ECR pull-through cache repository and wait for a terminal phase.
4. Observe the flow never completes within a client session and is killed at its budget with no node, pod or node-group state observable.
