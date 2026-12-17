Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# ecr__eks__logs: the ECR-read-only managed node group scenario reaches no verdict — the check is killed at its 60s budget with nothing graded

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
One net-new root cause, grounded in a failing behavioral check that the replay report marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: a CloudFormation-deployed EKS cluster + AWS::EKS::Nodegroup whose node role carries AmazonEC2ContainerRegistryReadOnly never produces a node a pod can be scheduled on, so the whole ECR-pull-through-cache pull differential never reaches an assertion at all.
Failing check: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy

AWS: Smithy (com-amazonaws-eks) models CreateNodegroup -> Nodegroup{status} progressing CREATING -> ACTIVE, and DescribeCluster publishing the endpoint/certificateAuthority a kubeconfig is built from. On AWS the deployed estate settles: the stack reaches CREATE_COMPLETE, `aws eks update-kubeconfig` yields a kubeconfig that talks to the cluster's published endpoint, `kubectl get nodes` lists a node whose Ready condition is True, and a pod whose image is a private pull-through-cache repository URI (built from the proxyEndpoint ECR's GetAuthorizationToken returns) is pulled with the node role's AmazonEC2ContainerRegistryReadOnly + ecr:BatchImportUpstreamImage/ecr:CreateRepository permissions and runs to phase Succeeded. The check's own waits are generous (1800s for the stack, 420s for a Ready node, 900s for a terminal pod phase) — recorded behavior shows the estate settling well inside them.
Emulator: the check produces no assertion and no traceback — `Error: the check timed out: its process outlived its 60s budget and was killed`. Nothing in the chain (stack settle -> Ready node -> pod pull) ever becomes observable, so the emulator never answers the question the check asks. Hypothesis: the nodegroup is recorded but no worker node is ever registered with the served cluster data plane, so `kubectl get nodes` stays empty forever; the replay output does not state which step stalled.
Why: a client cannot tell a cluster that is still converging from one that will never converge. Any consumer that provisions a managed node group and then waits for capacity (an IaC deploy, a CI job that schedules a pod, an autoscaler) blocks indefinitely, and the ECR pull-permission contract this check exists to grade — that AmazonEC2ContainerRegistryReadOnly plus the pull-through-cache import permissions are enough for a real image pull — is unverifiable.
Fix: the EKS nodegroup lifecycle and the served cluster data plane in the eks crate — the CreateNodegroup handler's state machine and whatever registers node objects with the cluster's Kubernetes surface — must settle a managed node group into ACTIVE and surface a Ready node to the cluster's API, and the kubelet image-pull path must authorize against the node role so a pull-through-cache image URI resolves. Related OPEN issues that describe this same scenario but do NOT carry this check's replay key, so they do not cover it: 20261216T161935Z-ecr-eks-logs-the-managed-node-group-with.md, 20261217T001232Z-ecr-eks-logs-a-managed-node-group-whose.md, 20261217T032104Z-ecr-eks-logs-an-eks-managed-node-group.md.
Traces: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

## Evidence
Replay report (suite simparity-behavioral-aws-v1, 1372/1613 passed), service ecr__eks__logs 12/17 (71%), 5 failed — four of the five are OWNED by open issues; this one is not.

  [mismatch] ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
  Error: the check timed out: its process outlived its 60s budget and was killed

No Python frame and no assertion message is reported: the process was killed while still polling, so the emulator never produced a graded answer for any step of the scenario.

Expected (AWS): CFN stack with ClusterRole/NodeRole/AWS::EKS::Cluster/AWS::EKS::Nodegroup/AWS::ECR::PullThroughCacheRule reaches CREATE_COMPLETE; `kubectl get nodes` lists a node with condition type=Ready status="True" within 420s; a pod on image <proxyEndpoint-host>/<cache-prefix>/amazonlinux/amazonlinux:latest reaches status.phase == "Succeeded" within 900s.
Actual:   nothing observable — the run is terminated at the harness cap with no step graded.

## Steps to Reproduce
Boot the emulator from this checkout and replay ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

1. ec2.DescribeSubnets to pick >=2 subnets in distinct AZs of the shared VPC.
2. cloudformation.CreateStack with: AWS::IAM::Role ClusterRole (eks.amazonaws.com trust, AmazonEKSClusterPolicy); AWS::IAM::Role NodeRole (ec2.amazonaws.com trust, AmazonEKSWorkerNodePolicy + AmazonEKS_CNI_Policy + AmazonEC2ContainerRegistryReadOnly, plus an inline Allow of ecr:BatchImportUpstreamImage/ecr:CreateRepository on repository/<cache-prefix>/*); AWS::EKS::Cluster (API_AND_CONFIG_MAP, EndpointPublicAccess true); AWS::EKS::Nodegroup (Min/Max/Desired 1, t3.medium, AL2023_x86_64_STANDARD); AWS::ECR::PullThroughCacheRule (prefix <cache-prefix>, upstream public.ecr.aws). Poll DescribeStacks for CREATE_COMPLETE.
3. ecr.GetAuthorizationToken -> take authorizationData[0].proxyEndpoint; build image URI <host>/<cache-prefix>/amazonlinux/amazonlinux:latest.
4. `aws eks update-kubeconfig --name <cluster>` then poll `kubectl get nodes -o json` -> expect an item with a Ready=True condition; observe none.
5. `kubectl apply` a one-shot pod on that image and poll .status.phase -> expect Succeeded; unreachable today — the run is killed at its budget before any of this is graded.
