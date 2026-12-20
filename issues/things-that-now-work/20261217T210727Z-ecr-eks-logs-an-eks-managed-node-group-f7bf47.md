Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# ecr__eks__logs: an EKS managed node group whose node role carries AmazonEC2ContainerRegistryReadOnly never settles into an observable runnable data plane, so the ECR pull-through deploy-and-pull flow reaches no verdict

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
ONE net-new root cause, in the eks emulator's managed node-group settlement and the Kubernetes data plane it serves for a cluster (crate services/service-com-amazonaws-eks-awswesleyfrontend). This is the only failing check in this sweep that the suite report marks NEITHER "ALREADY FILED" NOR "OWNED by" — every other one of the 118 listed failures carries an owning open issue and was skipped.

Cause 1 of 1: a managed node group created over a node role that carries arn:aws:iam::aws:policy/AmazonEC2ContainerRegistryReadOnly never reaches a terminal, client-observable state — the node group does not walk CREATING -> ACTIVE within a client's session, no instance of the group ever registers in the served cluster as a node whose condition Ready is True, and so no pod scheduled onto it ever reaches a terminal phase. The whole ECR-read-only deploy-and-pull flow is killed at its budget with nothing graded.
Failing check: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

AWS:      Smithy (com.amazonaws.eks#AWSWesleyFrontend): CreateNodegroup is POST /clusters/{clusterName}/node-groups, success code 200, required input members clusterName (httpLabel), nodegroupName, subnets and nodeRole, output member `nodegroup` (shape Nodegroup); modelled errors ClientException 400, InvalidParameterException 400, InvalidRequestException 400, ResourceLimitExceededException 400, ResourceInUseException 409, ServerException 500, ServiceUnavailableException 503. DescribeNodegroup is GET /clusters/{clusterName}/node-groups/{nodegroupName} -> 200 with the same `nodegroup` member, or ResourceNotFoundException 404. On AWS the created group answers with nodegroup.status CREATING and advances to ACTIVE on its own with no further prompting, each DescribeNodegroup poll being terminal-bound; once ACTIVE the group's instances register in the cluster as nodes carrying condition type "Ready" with status "True", and a pod whose image lives in a private ECR repository in the same account pulls it successfully precisely because the node role carries AmazonEC2ContainerRegistryReadOnly. The model says nothing about settlement timing or about the Kubernetes-side node/pod objects, so for those: recorded behavior only — the recording shows the node reaching Ready=True and the pod reaching terminal phase "Succeeded".
Emulator: no verdict is reached at all. The check is killed with 'the check timed out: its process outlived its 60s budget and was killed'. No CreateNodegroup/DescribeNodegroup status transition to ACTIVE, no registered Ready node and no image-pull outcome is observed inside the client's session, so the consequence this flow exists to confirm is never graded either way. (The 60s figure is this run's harness budget and is not itself a requirement; the defect is that the terminal state is never reached, not that it took longer than one particular number.)
Why:      a client cannot distinguish a correctly-permissioned node group from an unpermissioned one — the single consequence under test, that attaching AmazonEC2ContainerRegistryReadOnly to the node role is what makes a kubelet image pull from Amazon ECR succeed, is unobservable. Any IaC or CLI client that waits on a node group becoming ACTIVE and its nodes becoming Ready (cdk/eksctl/`aws eks wait`) hangs instead of converging, and no workload can ever be scheduled against the emulated cluster.
Fix:      the eks crate's managed node-group lifecycle (the CREATING -> ACTIVE transition reported by CreateNodegroup/DescribeNodegroup must be reached promptly and without further prompting) and the cluster data plane it serves (the group's instances must appear as registered nodes with condition Ready=True, and a pod scheduled on them must reach a terminal phase). The ECR pull-through path the node role is granted ecr:BatchImportUpstreamImage/ecr:CreateRepository for must be reachable from that node so the mirrored repository materialises on first pull.
Related open issues of the same family — each describes this same scenario, but the report marks this failure neither ALREADY FILED nor OWNED, so none of them carries its replay key: 20261216T161935Z-ecr-eks-logs-the-managed-node-group-with.md, 20261217T001232Z-ecr-eks-logs-a-managed-node-group-whose.md, 20261217T032104Z-ecr-eks-logs-an-eks-managed-node-group.md, 20261217T063817Z-ecr-eks-logs-the-ecr-read-only-managed.md, 20261217T080224Z-ecr-eks-logs-the-ecr-read-only-managed-cb0265.md, 20261217T083901Z-ecr-eks-logs-the-eks-managed-nodegroup-ecr.md, 20261217T141759Z-ecr-eks-logs-the-eks-managed-node-group.md and 20261217T154823Z-ecr-eks-logs-an-eks-managed-node-group-b11351.md. The two issues that DO own the other ecr__eks__logs failures (20261205T215834Z-ecr-eks-logs-2-net-new-root-causes--r3.md for control-plane logging, 20261207T205006Z-ecr-eks-logs-the-fargate-pod-execution-role--r2.md for the Fargate pod-execution-role differential) cover different causes.
Traces:   ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

## Evidence
Suite simparity-behavioral-aws-v1: 387/530 passed (73.0%). Service ecr__eks__logs 12/17 (71%) with 5 failures, of which this is the only one the report marks neither "ALREADY FILED" nor "OWNED by".

[mismatch] ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS):
  - CreateNodegroup -> HTTP 200 with nodegroup.status "CREATING".
  - DescribeNodegroup -> HTTP 200, and nodegroup.status reaches "ACTIVE" with no further prompting.
  - The group's instances then register in the served cluster: `kubectl get nodes -o json` lists at least one node with a status condition of type "Ready" and status "True".
  - A pod whose image is <proxyEndpoint-host>/<cache-prefix>/amazonlinux/amazonlinux:latest reaches terminal phase "Succeeded", because the node role carries arn:aws:iam::aws:policy/AmazonEC2ContainerRegistryReadOnly.

Actual (emulator):
  The client process is killed at its budget with none of the above observed — no node-group status transition, no Ready node, no pull outcome. Fixed text of the failure: "the check timed out: its process outlived its 60s budget and was killed"; the "60s" is this run's harness budget (a per-run value), not part of the requirement.

What the check drives, in order: a CloudFormation stack declaring AWS::IAM::Role (eks.amazonaws.com trust + AmazonEKSClusterPolicy), AWS::IAM::Role (ec2.amazonaws.com trust + AmazonEKSWorkerNodePolicy + AmazonEKS_CNI_Policy + AmazonEC2ContainerRegistryReadOnly plus an inline grant of ecr:BatchImportUpstreamImage/ecr:CreateRepository scoped to arn:<partition>:ecr:<region>:<account>:repository/<cache-prefix>/*), AWS::EKS::Cluster (ResourcesVpcConfig over >=2 AZ subnets, EndpointPublicAccess true, AccessConfig API_AND_CONFIG_MAP with BootstrapClusterCreatorAdminPermissions true), AWS::EKS::Nodegroup (ScalingConfig 1/1/1, InstanceTypes [t3.medium], AmiType AL2023_x86_64_STANDARD) and AWS::ECR::PullThroughCacheRule (UpstreamRegistryUrl public.ecr.aws); then reads the registry host from ecr.get_authorization_token()["authorizationData"][0]["proxyEndpoint"], runs `aws eks update-kubeconfig`, polls the served cluster for a Ready node (420s budget, 15s interval), applies a single-container Pod with restartPolicy Never and command ["sh","-c","echo pulled-ok"], and polls the pod phase (900s budget, 10s interval) asserting it is "Succeeded". Nothing past the node-group settlement is reached.

## Steps to Reproduce
Boot the emulator from this checkout and point boto3 cloudformation/iam/eks/ec2/ecr/logs clients — and the kubeconfig the AWS CLI writes for the cluster — at it.
1. iam.create_role for the control plane (eks.amazonaws.com trust) with managed policy AmazonEKSClusterPolicy; iam.create_role for the nodes (ec2.amazonaws.com trust) with AmazonEKSWorkerNodePolicy, AmazonEKS_CNI_Policy and AmazonEC2ContainerRegistryReadOnly, plus an inline policy allowing ecr:BatchImportUpstreamImage and ecr:CreateRepository on repository/<cache-prefix>/*.
2. eks.create_cluster over >=2 subnets in distinct AZs with EndpointPublicAccess true and AccessConfig {AuthenticationMode: API_AND_CONFIG_MAP, BootstrapClusterCreatorAdminPermissions: true}; poll eks.describe_cluster until status ACTIVE.
3. ecr.create_pull_through_cache_rule(ecrRepositoryPrefix=<cache-prefix>, upstreamRegistryUrl="public.ecr.aws").
4. eks.create_nodegroup(clusterName=..., nodegroupName=..., nodeRole=<node role arn>, subnets=[...], scalingConfig={minSize:1,maxSize:1,desiredSize:1}, instanceTypes=["t3.medium"], amiType="AL2023_x86_64_STANDARD"). Expect HTTP 200 with nodegroup.status "CREATING", then poll eks.describe_nodegroup until status "ACTIVE".
5. `aws eks update-kubeconfig --name <cluster> --region <region> --kubeconfig <path>`, then `kubectl get nodes -o json` and expect at least one node with condition type "Ready", status "True".
6. `kubectl apply` a Pod whose image is <proxyEndpoint-host>/<cache-prefix>/amazonlinux/amazonlinux:latest with command ["sh","-c","echo pulled-ok"] and restartPolicy Never; poll `.status.phase` and expect "Succeeded".
Against the emulator the client never gets past steps 4-5 inside its session and is killed at its budget with nothing graded.
Replay: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.
