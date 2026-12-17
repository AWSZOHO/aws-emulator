Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# ecr__eks__logs: a managed node group whose node role carries AmazonEC2ContainerRegistryReadOnly never yields a Ready node, so no pod can pull from an ECR pull-through cache

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
Cause 1 of 1: the EKS managed node group never produces a joinable, Ready worker node.
AWS: a CloudFormation-deployed EKS cluster plus managed node group whose node role has AmazonEC2ContainerRegistryReadOnly registers a node that `kubectl get nodes` reports as Ready; a pod scheduled onto it pulls its image from a private ECR pull-through cache repository and runs to the Succeeded phase.
Emulator: the node never becomes Ready, so the pod is never scheduled and the check is killed at its 60 s cap before reaching any assertion about the pull or the pod phase.
Why: the data-plane consequence of an ECR-readonly node role cannot be observed at all — a client cannot tell an authorized pull from an unauthorized one, because no pod ever runs.
Fix: the EKS managed-nodegroup component (bring the group's instances to a registered, Ready node in the cluster's kubernetes view) and the node-role/ECR authorization path a kubelet pull takes through it.
Note: open issue 20261216T161935Z-ecr-eks-logs-the-managed-node-group-with.md describes the same missing signal; it did not carry this check's replay key, so it is recorded here. This check also shells out to kubectl and the aws CLI and deploys a CloudFormation stack with an 1800 s budget, so its 60 s harness cap is part of why no verdict is reached — the absent Ready node is the emulator-side half.
Traces: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

## Evidence
ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy — 'Error: the check timed out: its process outlived its 60s budget and was killed'. The check deploys the cluster/nodegroup stack, writes a kubeconfig with `aws eks update-kubeconfig`, then polls `kubectl get nodes -o json` for a Ready node (its own budget 420 s) before applying the test pod and polling its phase; it never passes the node-Ready poll.

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite (kubectl and the aws CLI must be on PATH).
2. Deploy a CloudFormation stack with an AWS::EKS::Cluster and an AWS::EKS::Nodegroup whose node role carries AmazonEC2ContainerRegistryReadOnly; run `aws eks update-kubeconfig` and `kubectl get nodes -o json` -> no node ever reports Ready, so the pull-through-cache pod is never applied.
