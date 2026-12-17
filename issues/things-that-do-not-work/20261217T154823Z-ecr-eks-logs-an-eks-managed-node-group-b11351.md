Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 3031902b7299a0edff30ea03fc68c40dd66a8d45

# ecr__eks__logs: an EKS managed node group created with AmazonEC2ContainerRegistryReadOnly never settles into an observable runnable data plane, so the ECR-pull deploy flow reaches no verdict

> _Note: this issue was identified against the code base at commit `3031902b7299a0edff30ea03fc68c40dd66a8d45`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
ONE net-new root cause, in the eks emulator's managed node-group settlement and the cluster data plane it serves (crate services/service-com-amazonaws-eks-awswesleyfrontend). The suite report marks this failing check neither "ALREADY FILED" nor "OWNED by", so no open issue carries its replay key; it is the only failure in this sweep that the report leaves unclaimed.

Cause 1 of 1: a managed node group whose node role carries AmazonEC2ContainerRegistryReadOnly never reaches a terminal, client-observable state (node group ACTIVE, then a registered Ready node able to pull an image), so the entire ECR-read-only deploy-and-pull flow is killed before anything is graded.
Failing check: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

AWS:      Smithy (com.amazonaws.eks#AWSWesleyFrontend): CreateNodegroup is POST /clusters/{clusterName}/node-groups with success code 200, required members clusterName, nodegroupName, subnets and nodeRole, and output member nodegroup (shape Nodegroup); its modelled errors are ClientException/InvalidParameterException/InvalidRequestException/ResourceLimitExceededException 400, ResourceInUseException 409, ServerException 500, ServiceUnavailableException 503. DescribeNodegroup is GET /clusters/{clusterName}/node-groups/{nodegroupName} -> 200 with the same nodegroup member, or ResourceNotFoundException 404. On AWS the created group answers CREATING and walks to ACTIVE on its own, with no further prompting, and each poll of DescribeNodegroup is terminal-bound; once ACTIVE, the group's instances register in the cluster as Ready nodes and a pod scheduled on them pulls its image from an ECR repository in the same account precisely because the node role carries AmazonEC2ContainerRegistryReadOnly. Beyond the status walk itself the model says nothing about timing, so: recorded behavior only — the recording shows the flow completing, with the node reaching Ready and the pod reaching the terminal phase Succeeded.
Emulator: the check reaches no verdict at all — 'the check timed out: its process outlived its 60s budget and was killed'. No CreateNodegroup/DescribeNodegroup status transition, no node registration and no image-pull outcome is observed in the client's session, so nothing about the ECR-read-only node group is graded either way. The check drives the CloudFormation deploy of ClusterRole/NodeRole/Cluster/Nodegroup/PullThroughCacheRule and then polls the served cluster for a Ready node, so the kill means that whole prefix plus node-group settlement never produced an observable terminal state.
Why:      a client cannot distinguish a correctly-permissioned node group from an unpermissioned one. The one consequence this flow exists to confirm — that attaching AmazonEC2ContainerRegistryReadOnly to the node role is what makes a kubelet image pull from Amazon ECR succeed — is unobservable, and any IaC deploy that waits on a node group becoming ACTIVE and its nodes becoming Ready hangs instead of converging.
Fix:      the eks crate's managed node-group settlement and the cluster data plane it serves: the CREATING -> ACTIVE transition reported by CreateNodegroup/DescribeNodegroup must be reached promptly, and the group's instances must then appear as registered, Ready nodes in the served cluster so a scheduled pod can reach a terminal phase. The ECR pull-through path (the mirrored repository the node role is granted ecr:BatchImportUpstreamImage/ecr:CreateRepository for) must be reachable from that node.
Related open issues of the same family — each describes this same scenario but none carries this check's replay key, and the report marks this failure neither ALREADY FILED nor OWNED: 20261216T161935Z-ecr-eks-logs-the-managed-node-group-with.md, 20261217T001232Z-ecr-eks-logs-a-managed-node-group-whose.md, 20261217T032104Z-ecr-eks-logs-an-eks-managed-node-group.md, 20261217T063817Z-ecr-eks-logs-the-ecr-read-only-managed.md, 20261217T080224Z-ecr-eks-logs-the-ecr-read-only-managed-cb0265.md, 20261217T083901Z-ecr-eks-logs-the-eks-managed-nodegroup-ecr.md and 20261217T141759Z-ecr-eks-logs-the-eks-managed-node-group.md. The two issues that DO own other failures of this service (20261205T215834Z-ecr-eks-logs-2-net-new-root-causes--r3.md and 20261207T205006Z-ecr-eks-logs-the-fargate-pod-execution-role--r2.md) cover control-plane logging and the Fargate pod-execution-role differential, not this one.
Traces:   ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

## Evidence
Suite simparity-behavioral-aws-v1: 1373/1613 passed (85.1%); service ecr__eks__logs 12/17 (71%) with 5 failures, of which this is the only one the report marks neither "ALREADY FILED" nor "OWNED by".

[mismatch] ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): CreateNodegroup -> 200 with nodegroup.status CREATING; DescribeNodegroup -> 200 and the status reaches ACTIVE without further prompting; the group's instances then register in the cluster as nodes carrying condition type "Ready" with status "True"; a pod whose image is a private ECR pull-through-cache repository in the same account reaches terminal phase "Succeeded" because the node role carries arn:aws:iam::aws:policy/AmazonEC2ContainerRegistryReadOnly.
Actual (emulator): the client process is killed at its budget with none of those observed — no node-group status, no Ready node and no pull outcome. The fixed text of the failure is "the check timed out: its process outlived its 60s budget and was killed"; the 60s figure is this run's harness budget, not part of the requirement.

What the check does, in order: deploys a CloudFormation template declaring AWS::IAM::Role (eks.amazonaws.com trust + AmazonEKSClusterPolicy), AWS::IAM::Role (ec2.amazonaws.com trust + AmazonEKSWorkerNodePolicy + AmazonEKS_CNI_Policy + AmazonEC2ContainerRegistryReadOnly + an inline ecr:BatchImportUpstreamImage/ecr:CreateRepository grant scoped to the cache prefix), AWS::EKS::Cluster, AWS::EKS::Nodegroup (ScalingConfig 1/1/1, InstanceTypes t3.medium, AmiType AL2023_x86_64_STANDARD) and AWS::ECR::PullThroughCacheRule (UpstreamRegistryUrl public.ecr.aws); then reads the registry host from ecr.get_authorization_token()["authorizationData"][0]["proxyEndpoint"], polls the served cluster for a node with Ready=True, applies a pod using <registry>/<prefix>/amazonlinux/amazonlinux:latest and polls the pod phase. Nothing after the deploy is reached.

## Steps to Reproduce
Boot the emulator from this checkout and point boto3 cloudformation/iam/eks/ec2/ecr/logs clients (and the cluster-facing CLI the check shells out to) at it.
1. iam.create_role for the control plane (eks.amazonaws.com trust) with AmazonEKSClusterPolicy, and iam.create_role for the nodes (ec2.amazonaws.com trust) with AmazonEKSWorkerNodePolicy, AmazonEKS_CNI_Policy and AmazonEC2ContainerRegistryReadOnly plus an inline grant of ecr:BatchImportUpstreamImage and ecr:CreateRepository on repository/<cache-prefix>/*.
2. eks.create_cluster over the default VPC subnets with EndpointPublicAccess true; poll eks.describe_cluster until status ACTIVE.
3. ecr.create_pull_through_cache_rule(ecrRepositoryPrefix=<cache-prefix>, upstreamRegistryUrl="public.ecr.aws").
4. eks.create_nodegroup(clusterName=..., nodegroupName=..., nodeRole=<node role arn>, subnets=[...], scalingConfig={minSize:1,maxSize:1,desiredSize:1}, instanceTypes=["t3.medium"], amiType="AL2023_x86_64_STANDARD") -> expect 200 with nodegroup.status CREATING; poll eks.describe_nodegroup until ACTIVE.
5. Confirm the group's instances register in the served cluster as a node with condition Ready=True, then schedule a pod whose image is <proxyEndpoint-host>/<cache-prefix>/amazonlinux/amazonlinux:latest and poll its phase until Succeeded or Failed.
Against the emulator the client never gets past step 4/5 within its session and is killed at its budget.
Replay ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.
