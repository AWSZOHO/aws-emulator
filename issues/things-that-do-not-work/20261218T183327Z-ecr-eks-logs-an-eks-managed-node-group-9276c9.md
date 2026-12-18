Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: ff42e7579fdc8ba24403fdeefa377100f38698a1

# ecr__eks__logs: an EKS managed node group whose node role carries AmazonEC2ContainerRegistryReadOnly never settles into an observable runnable data plane, so the ECR pull-through-cache pod flow reaches no verdict

> _Note: this issue was identified against the code base at commit `ff42e7579fdc8ba24403fdeefa377100f38698a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
Cause 1 of 1: a CloudFormation-provisioned EKS managed node group whose node role carries AmazonEKSWorkerNodePolicy + AmazonEKS_CNI_Policy + AmazonEC2ContainerRegistryReadOnly never becomes a node a Kubernetes client can observe as Ready, so the deploy-and-pull scenario spends its whole client session polling and is killed before any assertion is evaluated. Failing check: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

AWS: recorded behavior only for the settlement itself — the EKS Smithy model defines the lifecycle surface (Nodegroup.status targets NodegroupStatus with values CREATING | ACTIVE | UPDATING | DELETING | CREATE_FAILED | DELETE_FAILED | DEGRADED, and Nodegroup.nodeRole is documented as "The IAM role associated with your node group. The Amazon EKS node kubelet daemon makes calls to Amazon Web Services APIs on your behalf. Nodes receive permissions for these API calls through an IAM instance profile and associated policies"), but models no timing. No refusal is involved: every modelled call in this flow succeeds on AWS. What the recording shows is the consequence chain — a stack creating an AWS::EKS::Cluster plus an AWS::EKS::Nodegroup (ScalingConfig Min/Max/Desired 1, AmiType AL2023_x86_64_STANDARD) reaches CREATE_COMPLETE, the node group reaches ACTIVE, DescribeCluster publishes an endpoint and certificateAuthority a kubeconfig can be built from, `kubectl get nodes -o json` then reports at least one item whose status.conditions contains {type: "Ready", status: "True"}, and a pod whose image is the private ECR pull-through-cache repository URI reaches status.phase == "Succeeded" because the node role's ECR read-only grant authorises the kubelet image pull.

Emulator: none of those observables is ever reached. The suite reports [mismatch] with 'Error: the check timed out: its process outlived its 60s budget and was killed'. The check's own polling bounds are 420s for "EKS worker node reaching Ready" and 900s for "pod ... reaching a terminal phase", so the whole session is consumed waiting for a node that never becomes observably Ready; the node-Ready assertion and the `phase == "Succeeded"` assertion are both unreached. Note for the fixer: because the harness kills the process at 60s while the scenario's own bounds exceed that, part of this is a budget interaction — the emulator must settle the node group into an observably runnable data plane far faster than real AWS does for this flow to reach any verdict at all.

Why: a client that provisions a managed node group and then waits for capacity (eksctl, the CDK, `kubectl wait --for=condition=Ready node`, Karpenter bootstrap) hangs against the emulator instead of receiving the node it asked for. No pod can ever be scheduled, so every workload-level behavior that depends on worker capacity — including whether the node role's ECR permissions actually gate an image pull from a pull-through-cache repository — is unobservable.

Fix: the EKS node group lifecycle state machine and the served cluster data plane. Whatever advances a created node group to ACTIVE must also register a corresponding node object with the served Kubernetes API and give it a Ready condition, and the kubelet-side image-pull path must resolve private ECR repository URIs so a pod reaches a terminal phase. The CloudFormation resource handler is not the component at fault — the stack side of the recording completes.

Related open issues describe the same scenario but were NOT reported by the suite as owning this check's replay key, so this check is filed here rather than skipped: 20261218T143829Z-ecr-eks-logs-the-ecr-read-only-managed-7a36d2.md, 20261218T112734Z-ecr-eks-logs-the-managed-node-group-whose.md, 20261218T071440Z-ecr-eks-logs-the-ecr-read-only-managed--r2.md, 20261216T161935Z-ecr-eks-logs-the-managed-node-group-with.md.

Traces: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

## Evidence
Expected (recorded AWS behavior): after CREATE_COMPLETE of the cluster + node role + node group, DescribeNodegroup reports status ACTIVE (NodegroupStatus enum), `kubectl get nodes -o json` returns at least one item whose status.conditions contains {type: "Ready", status: "True"} within the poll bound, and the test pod whose image is the private ECR pull-through-cache repository URI (<proxyEndpoint-host>/<prefix>/amazonlinux/amazonlinux:latest) reaches status.phase == "Succeeded".

Actual (emulator): no assertion is ever reached. The suite reports for ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy:
  [mismatch] Error: the check timed out: its process outlived its 60s budget and was killed
No node ever reports a Ready condition, so the first poll ("EKS worker node reaching Ready", 420s bound, 15s interval) never succeeds; the pod-phase poll ("pod ... reaching a terminal phase", 900s bound, 10s interval) and the final `assert phase == "Succeeded"` are never reached. The ECR read-only pull consequence is therefore left entirely unverified.

## Steps to Reproduce
1. CreateStack a template containing: an AWS::IAM::Role trusting eks.amazonaws.com with AmazonEKSClusterPolicy; an AWS::IAM::Role trusting ec2.amazonaws.com with AmazonEKSWorkerNodePolicy, AmazonEKS_CNI_Policy and AmazonEC2ContainerRegistryReadOnly plus an inline policy allowing ecr:BatchImportUpstreamImage and ecr:CreateRepository on repository/<prefix>/*; an AWS::EKS::Cluster over >=2 subnets of the shared VPC with EndpointPublicAccess true and AccessConfig API_AND_CONFIG_MAP; an AWS::EKS::Nodegroup (ScalingConfig 1/1/1, InstanceTypes [t3.medium], AmiType AL2023_x86_64_STANDARD); and an AWS::ECR::PullThroughCacheRule with UpstreamRegistryUrl public.ecr.aws.
2. Wait for the stack to reach CREATE_COMPLETE and DescribeNodegroup to report status ACTIVE.
3. Run `aws eks update-kubeconfig --name <cluster>` and then `kubectl get nodes -o json`.
4. Observe that no node ever carries a Ready condition with status "True" — the poll never succeeds and the scenario is killed at the client's session budget (60s) with no verdict.
5. Consequently `kubectl apply` of a pod whose image is <registry>/<prefix>/amazonlinux/amazonlinux:latest never reaches a terminal phase, so the assertion that the node role's ECR read-only grant enables a real image pull is never evaluated.
