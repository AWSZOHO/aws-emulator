Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: d9015e5ed28d54d74ffee430ba4f9065c5b3eb85

# ecr__eks__logs: an EKS managed node group whose node role carries AmazonEC2ContainerRegistryReadOnly still never settles into an observable runnable data plane, so the ECR pull-through-cache pod flow reaches no verdict

> _Note: this issue was identified against the code base at commit `d9015e5ed28d54d74ffee430ba4f9065c5b3eb85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
Cause 1 of 1: a CloudFormation-provisioned EKS cluster plus managed node group whose node role carries AmazonEKSWorkerNodePolicy / AmazonEKS_CNI_Policy / AmazonEC2ContainerRegistryReadOnly never produces an observable runnable data plane, so the pull of an image through an AWS::ECR::PullThroughCacheRule from a pod scheduled on that node group can never be graded.

AWS: once the stack reaches CREATE_COMPLETE, the EKS model's Nodegroup.status reaches ACTIVE (Smithy: eks#DescribeNodegroup -> Nodegroup.status, NodegroupStatus enum including CREATING/ACTIVE; eks#CreateNodegroup with clusterName/nodegroupName/nodeRole/subnets/scalingConfig/amiType) and Cluster.status reaches ACTIVE (eks#DescribeCluster -> Cluster.status, ClusterStatus). `aws eks update-kubeconfig --name <cluster>` then yields a kubeconfig whose server is Cluster.endpoint and whose CA is Cluster.certificateAuthority.data, `kubectl get nodes -o json` reports at least one node object with condition type Ready, status "True", and a pod whose image is <proxyEndpoint-host>/<prefix>/amazonlinux/amazonlinux:latest pulls through the pull-through cache rule — ECR creates the mirrored repository <prefix>/amazonlinux/amazonlinux on first pull (ecr#BatchImportUpstreamImage / ecr#CreateRepository, the two actions the node role's inline grant names) — and the pod runs its command to the terminal phase Succeeded. The in-cluster half (node Ready condition, pod phase) is recorded behavior only: no Smithy model covers kubectl-observable node/pod state.

Emulator: the check never reaches any assertion. The replay verdict is 'the check timed out: its process outlived its 60s budget and was killed'. No node with Ready=True is ever observed by `kubectl get nodes` and no pod ever reaches a terminal phase, so neither the node group's settling to a runnable node nor the pull-through-cache pull can be judged at all. There is no diverging status code, error code or error message to quote — the flow produces no response that is graded; it is cut off inside a wait.

This same scenario is described by a long run of still-open issues (for example 20261216T161935Z-ecr-eks-logs-the-managed-node-group-with.md, 20261217T032104Z-ecr-eks-logs-an-eks-managed-node-group.md, 20261218T143829Z-ecr-eks-logs-the-ecr-read-only-managed-7a36d2.md, 20261219T040353Z-ecr-eks-logs-the-eks-managed-node-group-60e6d5.md), and two issues that were resolved claimed this ground (20261217T001232Z-ecr-eks-logs-a-managed-node-group-whose.md and 20261217T063817Z-ecr-eks-logs-the-ecr-read-only-managed.md). None of the open ones carries this replay's key and the suite report marks this check neither OWNED nor ALREADY FILED, so it is filed here rather than left unrun; the fixer should close it together with those. It is not described as a refusal regression: the emulator does not refuse any call here, it simply never settles.

Why: a client that provisions a managed node group and then schedules a workload on it — the entire purpose of a managed node group — can never see a node join the cluster nor a pod pull its image, so the AmazonEC2ContainerRegistryReadOnly node-role grant and the ECR pull-through cache it feeds are unusable and untestable against the emulator; any CI or IaC flow that waits for a Ready node hangs until its own budget ends.

Fix: the EKS managed-node-group lifecycle handler and the served cluster data plane — the node group's progression to ACTIVE and the Node object it registers in the Kubernetes API the emulator serves, plus the pod-image pull path that resolves an ECR pull-through-cache reference and creates the mirrored repository on first pull — together with the settling time that whole path consumes, which must fit inside a normal client session.

Traces: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

## Evidence
[mismatch] ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy — 'Error: the check timed out: its process outlived its 60s budget and was killed'.

Expected (AWS): stack CREATE_COMPLETE; DescribeNodegroup reports status ACTIVE; `aws eks update-kubeconfig --name <cluster> --region <region>` succeeds; `kubectl get nodes -o json` returns at least one item with status.conditions[] containing {type: "Ready", status: "True"} within the 420s window; `kubectl apply` of a pod whose image is <ecr-proxy-host>/<prefix>/amazonlinux/amazonlinux:latest running `sh -c 'echo pulled-ok'` reaches status.phase == "Succeeded".

Actual (emulator): no node with Ready=True and no terminal pod phase is observed; the check process is killed at its budget before any of the above assertions is evaluated, so the scenario produces no verdict.

The check deploys: AWS::IAM::Role (cluster role, AmazonEKSClusterPolicy), AWS::IAM::Role (node role with AmazonEKSWorkerNodePolicy + AmazonEKS_CNI_Policy + AmazonEC2ContainerRegistryReadOnly and an inline grant of ecr:BatchImportUpstreamImage and ecr:CreateRepository on arn:<partition>:ecr:<region>:<account>:repository/<prefix>/*), AWS::EKS::Cluster (AccessConfig AuthenticationMode API_AND_CONFIG_MAP, BootstrapClusterCreatorAdminPermissions true, EndpointPublicAccess true, over >=2 subnets in distinct AZs), AWS::EKS::Nodegroup (ScalingConfig Min/Max/Desired 1, InstanceTypes [t3.medium], AmiType AL2023_x86_64_STANDARD) and AWS::ECR::PullThroughCacheRule (UpstreamRegistryUrl public.ecr.aws). The registry host used for the pod image is taken from ecr#GetAuthorizationToken authorizationData[0].proxyEndpoint, not built from the region.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral check ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.
2. By hand: CreateStack with (a) a cluster IAM role trusting eks.amazonaws.com with AmazonEKSClusterPolicy, (b) a node IAM role trusting ec2.amazonaws.com with AmazonEKSWorkerNodePolicy, AmazonEKS_CNI_Policy and AmazonEC2ContainerRegistryReadOnly plus an inline grant of ecr:BatchImportUpstreamImage and ecr:CreateRepository on repository/<prefix>/*, (c) an AWS::EKS::Cluster over >=2 subnets in distinct AZs with AuthenticationMode API_AND_CONFIG_MAP, (d) an AWS::EKS::Nodegroup with MinSize/MaxSize/DesiredSize 1, t3.medium, AL2023_x86_64_STANDARD, and (e) an AWS::ECR::PullThroughCacheRule with EcrRepositoryPrefix <prefix> and UpstreamRegistryUrl public.ecr.aws.
3. Wait for CREATE_COMPLETE, then DescribeNodegroup and observe whether status ever becomes ACTIVE.
4. Run `aws eks update-kubeconfig --name <cluster> --region <region> --kubeconfig <path>` then poll `kubectl --kubeconfig <path> get nodes -o json` for an item with condition Ready=True (poll up to 420s).
5. Take the registry host from `aws ecr get-authorization-token` authorizationData[0].proxyEndpoint, then `kubectl apply` a Pod (restartPolicy Never) whose single container image is <host>/<prefix>/amazonlinux/amazonlinux:latest with command ["sh","-c","echo pulled-ok"], and poll `kubectl get pod <name> -o jsonpath={.status.phase}` for a terminal phase.
6. Observe that no Ready node and no terminal pod phase ever appear and the flow consumes the whole client budget without producing a verdict.
