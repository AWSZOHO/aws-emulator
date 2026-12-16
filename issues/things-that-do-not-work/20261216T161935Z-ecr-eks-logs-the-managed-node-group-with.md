Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: f13c9ffd9ac688682750734e00fb598299bd77e1

# ecr__eks__logs: the managed node group with AmazonEC2ContainerRegistryReadOnly never reaches a runnable node, so the ECR pull-through pod check reaches no verdict

> _Note: this issue was identified against the code base at commit `f13c9ffd9ac688682750734e00fb598299bd77e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
Cause 1 of 1 — the CloudFormation-deployed EKS cluster + managed node group estate whose node role carries AmazonEC2ContainerRegistryReadOnly plus ecr:BatchImportUpstreamImage never reaches the point where a pod can be scheduled and pull from the private pull-through-cache repository: the check is killed at its budget with no assertion evaluated. Failing check: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

AWS: recorded behavior only — on AWS the recording completes: CreateStack for AWS::IAM::Role + AWS::EKS::Cluster + AWS::EKS::Nodegroup reaches CREATE_COMPLETE, DescribeNodegroup reports status ACTIVE with its nodes registered, and a pod whose image is the private <registryId>.dkr.ecr.<region>.<suffix>/<prefix>/... reference pulls through the cache and runs to completion. The required observables are the stack settling, the node group becoming ACTIVE with a node that joins the cluster, and the pod completing after a successful pull.

Emulator: the check runs `require_tools("kubectl", "aws")` first (so the runner's tooling is present and this is not a missing-tool failure) and is then killed at its 60 s budget with no assertion result — the deploy/node-group/pod chain produces no observable transition in that window, while other checks in the same group do complete. Nothing is refused: no operation answers an error code, the estate simply never settles.

Why: a client cannot verify that node-role permissions govern image pulls at all — neither the positive path (a node role with ECR read access pulls and runs the pod) nor the contrast it is designed to establish is observable, so EKS node-group IAM wiring is untestable against the emulator.

Fix: the EKS node-group lifecycle (the component that moves a Nodegroup to ACTIVE and registers its nodes with the served cluster) together with the CloudFormation handlers for AWS::EKS::Cluster/AWS::EKS::Nodegroup that must settle the stack, and the cluster data plane that must schedule the pod and perform the ECR pull.

Related already-open issues on this heading, which the replay report does not record as carrying this check's replay key: 20261205T215834Z-ecr-eks-logs-2-net-new-root-causes--r3.md and 20261207T205006Z-ecr-eks-logs-the-fargate-pod-execution-role--r2.md.

Traces: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

## Evidence
[mismatch] ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Error: the check timed out: its process outlived its 60s budget and was killed

The check requires kubectl and aws to be present (require_tools), then deploys a template containing ClusterRole (AmazonEKSClusterPolicy), NodeRole (AmazonEKSWorkerNodePolicy + AmazonEKS_CNI_Policy + AmazonEC2ContainerRegistryReadOnly + an inline ecr:BatchImportUpstreamImage/ecr:CreateRepository policy scoped to <prefix>/*), Cluster and Nodegroup, and then runs a pod off the private pull-through-cache URI.

Expected (AWS): the stack reaches CREATE_COMPLETE, DescribeNodegroup reports ACTIVE with joined nodes, and the pod pulls the cached image and runs to completion.
Actual (emulator): the process is killed at its budget before any of those observables appear; no refusal or error code is produced along the way.

The cluster/node-group/role names and the cache prefix in the recording are per-run generated values, not requirements.

## Steps to Reproduce
1. Build and boot the emulator from this checkout (kubectl and the aws CLI available to the runner).
2. CreateStack with an IAM cluster role, an IAM node role carrying AmazonEKSWorkerNodePolicy, AmazonEKS_CNI_Policy and AmazonEC2ContainerRegistryReadOnly plus ecr:BatchImportUpstreamImage/ecr:CreateRepository on arn:<partition>:ecr:<region>:<account>:repository/<prefix>/*, an AWS::EKS::Cluster and an AWS::EKS::Nodegroup over the default VPC subnets.
3. Poll DescribeStacks until it settles, then DescribeNodegroup until status ACTIVE and `kubectl get nodes` until a node is Ready.
4. Apply a pod whose image is the private pull-through-cache URI and wait for it to complete.
   -> AWS: stack CREATE_COMPLETE, node group ACTIVE with a Ready node, pod completes after the pull.
   -> Emulator: no observable transition in the budget; the check is killed with no verdict.
5. Re-replay ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.
