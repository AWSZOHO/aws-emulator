Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 889e0823b1614be8147bbf8bf4712c835182aed2

# ecr__eks__logs: an EKS managed node group carrying AmazonEC2ContainerRegistryReadOnly never settles into an observable runnable data plane, so the ECR pull-through-cache pod scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `889e0823b1614be8147bbf8bf4712c835182aed2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
Cause 1 of 1: an EKS managed node group created through CloudFormation (AWS::EKS::Nodegroup -> eks:CreateNodegroup) never becomes an observable, runnable Kubernetes data plane, so the check that proves a node role carrying AmazonEC2ContainerRegistryReadOnly can pull an image from a private ECR pull-through-cache repository is killed at its budget before it can assert anything.

AWS: Smithy: eks CreateNodegroup (POST /clusters/{clusterName}/node-groups, 200) returns a Nodegroup and DescribeNodegroup (GET /clusters/{clusterName}/node-groups/{nodegroupName}) reports its status; AWS drives that nodegroup from CREATING to ACTIVE and registers its instances with the cluster, after which `kubectl get nodes` reports at least one node with condition type Ready / status True and a pod scheduled onto it reaches a terminal phase (Succeeded or Failed). The model says nothing about node readiness or pod phase — that part is recorded behavior only: the recording shows the nodegroup settling and the pod reaching Succeeded after pulling <registry>/<cache-prefix>/amazonlinux/amazonlinux:latest through the AWS::ECR::PullThroughCacheRule.

Emulator: the check never gets past bring-up. The replay reports `the check timed out: its process outlived its 60s budget and was killed` — the whole per-check budget is consumed with no node ever reported Ready (the check polls `kubectl get nodes` for up to 420s and the pod phase for up to 900s, and reaches neither), so no assertion in the scenario is ever evaluated. No refusal, no error code: the operations are accepted and the state they promise never materialises.

Why: a client that deploys a managed node group and then waits for a Ready node — every eksctl/CDK/kubectl workflow does — waits forever against the emulator. The ECR pull-through-cache path (BatchImportUpstreamImage on first pull, mirrored repository <prefix>/<upstream-path> created on demand) is consequently unverifiable, and any check or product flow that needs a scheduled pod silently hangs instead of failing fast.

Fix: the EKS nodegroup lifecycle in the eks service state/handler (CreateNodegroup/DescribeNodegroup status progression) plus whatever stands up the cluster's observable node registry behind `aws eks update-kubeconfig` + the Kubernetes API the nodegroup's instances should join. Note the look-alike open issues 20261218T040451Z-ecr-eks-logs-the-ecr-read-only-managed-487108.md and 20261217T032104Z-ecr-eks-logs-an-eks-managed-node-group.md describe the same area; neither carries this check's replay key, so this is filed separately and should be de-duplicated against them.

Traces: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

## Evidence
Expected: eks CreateNodegroup/DescribeNodegroup drive the nodegroup to ACTIVE, `kubectl get nodes` reports a node with condition Ready=True within the check's 420s poll, and the test pod using the pull-through-cache image reaches phase Succeeded within its 900s poll.
Actual: [mismatch] ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy — `the check timed out: its process outlived its 60s budget and was killed`. No node ever reports Ready, no pod phase is ever observed, and the scenario reaches no verdict at all. Sibling checks in the same service that DO report (deploy-eks-cluster-without-logging-config-no-log-groups, eks-disabled-log-type-produces-no-log-group) time out the same way, so the stall is in bring-up rather than in one assertion.

## Steps to Reproduce
1. CreateStack with AWS::IAM::Role (cluster role with AmazonEKSClusterPolicy; node role with AmazonEKSWorkerNodePolicy + AmazonEKS_CNI_Policy + AmazonEC2ContainerRegistryReadOnly), AWS::EKS::Cluster, AWS::EKS::Nodegroup (ScalingConfig Min/Max/Desired = 1, InstanceTypes [t3.medium], AmiType AL2023_x86_64_STANDARD) and AWS::ECR::PullThroughCacheRule (UpstreamRegistryUrl public.ecr.aws).
2. `aws eks update-kubeconfig --name <cluster>` then poll `kubectl get nodes -o json` for a node with conditions[?type==Ready].status == "True".
3. Observe that no node ever becomes Ready; apply a pod using <proxyEndpoint-host>/<cache-prefix>/amazonlinux/amazonlinux:latest and observe that its phase never reaches Succeeded or Failed.
4. Re-replay: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
