Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 1121c74f901901d4ba4682c73dd70e3a91fbfa72

# ecr__eks__logs: the ECR-read-only managed node group still never settles into an observable runnable data plane, so the pull-through-cache deploy-and-pull flow reaches no verdict

> _Note: this issue was identified against the code base at commit `1121c74f901901d4ba4682c73dd70e3a91fbfa72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
ONE net-new root cause in the eks crate's managed node-group settlement and the Kubernetes data plane it serves (services/service-com-amazonaws-eks-awswesleyfrontend), grounded in the only failing ecr__eks__logs check this run that the report marks neither "ALREADY FILED" nor "OWNED by" — the other four ecr__eks__logs failures are owned by 20261205T215834Z-ecr-eks-logs-2-net-new-root-causes--r3.md (control-plane logging) and 20261207T205006Z-ecr-eks-logs-the-fargate-pod-execution-role--r2.md (the Fargate differential), which are different causes.

Cause 1 of 1: a managed node group whose node role carries arn:aws:iam::aws:policy/AmazonEC2ContainerRegistryReadOnly never reaches a terminal, client-observable state — the group does not walk CREATING -> ACTIVE within one client session, none of its instances registers in the served cluster as a node whose condition Ready is True, and so no pod scheduled onto it ever reaches a terminal phase. The entire deploy-and-pull flow (CloudFormation stack with the two IAM roles, AWS::EKS::Cluster, AWS::EKS::Nodegroup and AWS::ECR::PullThroughCacheRule, then `aws eks update-kubeconfig`, then a pod pulling from the mirrored private repository) is killed at its budget with nothing graded. Failing check: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.
Related open issues of the same family — each describes this same scenario, but the report marks this failure neither ALREADY FILED nor OWNED, so none of them carries its replay key and the cause would otherwise be lost: 20261216T161935Z-ecr-eks-logs-the-managed-node-group-with.md, 20261217T001232Z-ecr-eks-logs-a-managed-node-group-whose.md, 20261217T032104Z-ecr-eks-logs-an-eks-managed-node-group.md, 20261217T063817Z-ecr-eks-logs-the-ecr-read-only-managed.md, 20261217T080224Z-ecr-eks-logs-the-ecr-read-only-managed-cb0265.md, 20261217T083901Z-ecr-eks-logs-the-eks-managed-nodegroup-ecr.md, 20261217T134422Z-ecr-eks-logs-an-eks-managed-node-group-0eac74.md, 20261217T141759Z-ecr-eks-logs-the-eks-managed-node-group.md, 20261217T154823Z-ecr-eks-logs-an-eks-managed-node-group-b11351.md and 20261217T210727Z-ecr-eks-logs-an-eks-managed-node-group-f7bf47.md.

AWS:      Smithy (com.amazonaws.eks#AWSWesleyFrontend): CreateNodegroup is POST /clusters/{clusterName}/node-groups, success code 200, required members clusterName (httpLabel), nodegroupName, subnets and nodeRole, output member `nodegroup`; modelled errors ClientException 400, InvalidParameterException 400, InvalidRequestException 400, ResourceInUseException 409, ResourceLimitExceededException 400, ServerException 500, ServiceUnavailableException 503. DescribeNodegroup is GET /clusters/{clusterName}/node-groups/{nodegroupName} -> 200 with the same `nodegroup` member or ResourceNotFoundException 404. On AWS the create answers with nodegroup.status "CREATING" and the group advances to "ACTIVE" on its own with no further prompting, every DescribeNodegroup poll being terminal-bound. The model says nothing about the Kubernetes-side objects or settlement timing, so for those: recorded behavior only — the recording shows the group's instances registering in the cluster as nodes carrying a status condition of type "Ready" with status "True", and a pod whose image is <proxyEndpoint-host>/<cache-prefix>/amazonlinux/amazonlinux:latest reaching terminal phase "Succeeded" precisely because the node role carries AmazonEC2ContainerRegistryReadOnly.
Emulator: no verdict is reached at all. The replay detail is "the check timed out: its process outlived its 60s budget and was killed" — no CreateNodegroup/DescribeNodegroup transition to ACTIVE, no registered Ready node and no image-pull outcome is observed inside the client's session. (The 60s is this run's harness budget, a per-run value; the defect is that the terminal state is never reached, not that it exceeded one particular number.)
Why:      a client cannot distinguish a correctly-permissioned node group from an unpermissioned one — the consequence under test, that AmazonEC2ContainerRegistryReadOnly on the node role is what makes a kubelet pull from Amazon ECR succeed, is unobservable. Any IaC or CLI client that waits for a node group to become ACTIVE and its nodes Ready (cdk, eksctl, `aws eks wait nodegroup-active`) hangs instead of converging, and no workload can be scheduled against the emulated cluster at all.
Fix:      the eks crate's managed node-group lifecycle (the CREATING -> ACTIVE transition reported by CreateNodegroup/DescribeNodegroup must be reached promptly and without further prompting) and the cluster data plane it serves (the group's instances must appear as registered node objects with condition Ready=True, and a pod scheduled on them must reach a terminal phase). The ECR pull-through path the node role is granted ecr:BatchImportUpstreamImage/ecr:CreateRepository for must be reachable from that node so the mirrored repository materialises on first pull.
Traces:   ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

## Evidence
Suite simparity-behavioral-aws-v1: 362/441 passed (82.1%). Service ecr__eks__logs 12/17 (71%) with 5 failures, of which this is the only one the report marks neither "ALREADY FILED" nor "OWNED by".

[mismatch] ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS):
  - CreateNodegroup -> HTTP 200 with nodegroup.status "CREATING".
  - DescribeNodegroup -> HTTP 200 and nodegroup.status reaches "ACTIVE" with no further prompting.
  - `kubectl get nodes -o json` against the served cluster lists at least one node with a status condition of type "Ready" and status "True".
  - A pod whose image is <proxyEndpoint-host>/<cache-prefix>/amazonlinux/amazonlinux:latest with command ["sh","-c","echo pulled-ok"] and restartPolicy Never reaches terminal phase "Succeeded".

Actual (emulator):
  The client is killed at its budget with none of the above observed — no node-group status transition, no Ready node, no pull outcome. The detail's fixed text is "the check timed out: its process outlived its 60s budget and was killed"; the 60s is this run's harness budget and the cluster/nodegroup/prefix names are per-run values.

What the check drives, in order: a CloudFormation stack declaring AWS::IAM::Role (eks.amazonaws.com trust + AmazonEKSClusterPolicy), AWS::IAM::Role (ec2.amazonaws.com trust + AmazonEKSWorkerNodePolicy + AmazonEKS_CNI_Policy + AmazonEC2ContainerRegistryReadOnly plus an inline grant of ecr:BatchImportUpstreamImage/ecr:CreateRepository scoped to the cache prefix), AWS::EKS::Cluster over >=2 AZ subnets, AWS::EKS::Nodegroup (ScalingConfig 1/1/1, t3.medium, AL2023_x86_64_STANDARD) and AWS::ECR::PullThroughCacheRule (upstream public.ecr.aws); then reads the registry host from ecr.get_authorization_token()["authorizationData"][0]["proxyEndpoint"], runs `aws eks update-kubeconfig`, polls for a Ready node and then for the pod phase. Nothing past the node-group settlement is reached.

## Steps to Reproduce
Boot the emulator from this checkout and point boto3 cloudformation/iam/eks/ec2/ecr/logs clients — and the kubeconfig the AWS CLI writes for the cluster — at it.
1. iam.create_role for the control plane (eks.amazonaws.com trust) with AmazonEKSClusterPolicy; iam.create_role for the nodes (ec2.amazonaws.com trust) with AmazonEKSWorkerNodePolicy, AmazonEKS_CNI_Policy and AmazonEC2ContainerRegistryReadOnly plus an inline policy allowing ecr:BatchImportUpstreamImage and ecr:CreateRepository on repository/<cache-prefix>/*.
2. eks.create_cluster over >=2 subnets in distinct AZs with EndpointPublicAccess true and AccessConfig {AuthenticationMode: API_AND_CONFIG_MAP, BootstrapClusterCreatorAdminPermissions: true}; poll eks.describe_cluster until ACTIVE.
3. ecr.create_pull_through_cache_rule(ecrRepositoryPrefix=<cache-prefix>, upstreamRegistryUrl="public.ecr.aws").
4. eks.create_nodegroup(clusterName=..., nodegroupName=..., nodeRole=<node role arn>, subnets=[...], scalingConfig={minSize:1,maxSize:1,desiredSize:1}, instanceTypes=["t3.medium"], amiType="AL2023_x86_64_STANDARD"). Expect 200 with nodegroup.status "CREATING", then poll eks.describe_nodegroup until "ACTIVE".
5. `aws eks update-kubeconfig --name <cluster> --region <region>`, then `kubectl get nodes -o json` and expect at least one node with condition type "Ready", status "True".
6. `kubectl apply` a Pod whose image is <proxyEndpoint-host>/<cache-prefix>/amazonlinux/amazonlinux:latest; poll .status.phase and expect "Succeeded".
Against the emulator the client never gets past steps 4-5 inside its session and is killed at its budget with nothing graded.
Replay: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.
