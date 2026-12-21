Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 9d0ba5c251f503c7ed4cd97900a03cbce9ba20e2

# ecr__eks__logs: the ECR-read-only managed node group pull-through-cache scenario still reaches no verdict — the check is killed at its 60s budget with nothing graded

> _Note: this issue was identified against the code base at commit `9d0ba5c251f503c7ed4cd97900a03cbce9ba20e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
One net-new root cause, grounded in the single failing behavioral check under the suite heading '### ecr__eks__logs' that the replay report marks neither 'ALREADY FILED' nor 'OWNED by' any open issue. It is also the ONLY unclaimed failure in the entire report (219 listed failures, 218 of them OWNED).

Cause 1 of 1: a CloudFormation-deployed EKS cluster plus AWS::EKS::Nodegroup whose node role carries AmazonEC2ContainerRegistryReadOnly never produces a node a pod can be scheduled on, so the whole ECR pull-through-cache image-pull differential never reaches a single assertion.
Failing check id for this cause: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy

  AWS: Smithy (eks, services/service-com-amazonaws-eks-awswesleyfrontend/smithy-model/com-amazonaws-eks-awswesleyfrontend.json): CreateNodegroup POST /clusters/{clusterName}/node-groups -> 200 {nodegroup}, required clusterName (httpLabel), nodegroupName, subnets, nodeRole; optional scalingConfig, instanceTypes, amiType (enum AMITypes), capacityType, launchTemplate; errors ClientException 400, InvalidParameterException 400, InvalidRequestException 400, ResourceInUseException 409, ResourceLimitExceededException 400, ServerException 500, ServiceUnavailableException 503. DescribeNodegroup GET /clusters/{clusterName}/node-groups/{nodegroupName} -> 200 {nodegroup} reads the Nodegroup back, whose status walks CREATING -> ACTIVE; DescribeCluster GET /clusters/{name} -> 200 {cluster} publishes the endpoint and certificateAuthority a kubeconfig is built from. The rest is recorded behavior only (the model describes no Kubernetes-side effect): on AWS the deployed estate settles — the stack reaches CREATE_COMPLETE, `aws eks update-kubeconfig --name <cluster>` yields a kubeconfig that reaches the cluster's published endpoint, `kubectl get nodes -o json` lists at least one node carrying a condition {type: "Ready", status: "True"}, and a one-shot pod whose image is a private pull-through-cache repository URI (host taken from the proxyEndpoint that ecr GetAuthorizationToken returns, path <cache-prefix>/amazonlinux/amazonlinux:latest) is pulled using the node role's AmazonEC2ContainerRegistryReadOnly plus the inline ecr:BatchImportUpstreamImage/ecr:CreateRepository grant and reaches status.phase == "Succeeded". The check's own waits are generous relative to that (1800 s for the stack, 420 s for a Ready node, 900 s for a terminal pod phase). The cluster name, node/cluster role names, nodegroup name, cache prefix, subnet ids, proxy host and pod name are per-run values filling a template and are not part of the requirement; the fixed parts are the Nodegroup status progression to ACTIVE, the Ready=True node condition, and the terminal pod phase "Succeeded".
  Emulator: the check produces no assertion, no refusal and no Python frame — the report's only detail is `Error: the check timed out: its process outlived its 60s budget and was killed`. No HTTP status, error code or error message of the emulator diverges here: every call the check managed to make was answered, and nothing is being graded as a refusal. What is missing is the asynchronous settlement and its side effects: nothing in the chain (stack settle -> nodegroup ACTIVE -> a Ready node visible to the cluster's Kubernetes API -> an authorized image pull) ever becomes observable. Hypothesis (not attributable from this replay output): the nodegroup is recorded but no worker node object is ever registered with the served cluster data plane, so `kubectl get nodes` stays empty indefinitely and the pod is never scheduled; the replay does not state which wait stalled.
  Why: a client cannot distinguish a cluster that is still converging from one that will never converge. Any consumer that provisions a managed node group and then waits for capacity — an IaC deploy, a CI job that schedules a pod, a cluster autoscaler, `eksctl`/CDK waiting on nodegroup readiness — blocks forever instead of proceeding, and the ECR permission contract this check exists to grade (that AmazonEC2ContainerRegistryReadOnly plus the pull-through-cache import permissions suffice for a real private-registry image pull) is unverifiable in either direction.
  Fix: the EKS nodegroup lifecycle and the served cluster data plane in the eks crate — the CreateNodegroup handler's state machine and whatever registers node objects with the cluster's Kubernetes surface must settle a managed node group into ACTIVE and surface a node with Ready=True to the cluster API within the caller's poll window, and the kubelet image-pull path must authorize against the node role so a pull-through-cache repository URI resolves and the pod terminates Succeeded. Open issues that describe this same scenario but do NOT carry this check's replay key (the report marks the check neither OWNED nor ALREADY FILED), named so one fix can be shared and the duplicates closed together: 20261217T063817Z-ecr-eks-logs-the-ecr-read-only-managed.md (carries this exact check in Issue-Trace-Ids but no Issue-Key, so it does not own the replay key), 20261217T032104Z-ecr-eks-logs-an-eks-managed-node-group.md, 20261217T001232Z-ecr-eks-logs-a-managed-node-group-whose.md, 20261216T161935Z-ecr-eks-logs-the-managed-node-group-with.md. Adjacent open issues on the same data plane: 20261205T215834Z-ecr-eks-logs-2-net-new-root-causes--r3.md (control-plane logging and Container Insights never settle), 20261205T033635Z-eks-5-net-new-root-causes-no-multi.md (no multi-stage cluster/nodegroup lifecycle flow).
  Traces: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy ('the check timed out: its process outlived its 60s budget and was killed').

## Evidence
Suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 1373/1613 passed (85.1%), 194 mismatched, 46 errored, 0 skipped, bootstrap_signal false. Service heading '### ecr__eks__logs': 12/17 (71%), 5 failed. Four of the five are marked OWNED (20261205T215834Z-ecr-eks-logs-2-net-new-root-causes--r3.md x3 and 20261207T205006Z-ecr-eks-logs-the-fargate-pod-execution-role--r2.md x1); the fifth, below, carries no ownership marker and is the only unclaimed failure in the whole report.

Failing check, verbatim from the report:
  #### [mismatch] ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
  Error: the check timed out: its process outlived its 60s budget and was killed

No Python frame and no assertion message accompanies it: the process was killed while still polling, so the emulator never produced a graded answer for any step of the scenario.

Expected (AWS): the CFN stack carrying ClusterRole / NodeRole / AWS::EKS::Cluster / AWS::EKS::Nodegroup / AWS::ECR::PullThroughCacheRule reaches CREATE_COMPLETE; `kubectl get nodes -o json` lists an item with a condition {type: "Ready", status: "True"} within 420 s; a pod whose image is <proxyEndpoint-host>/<cache-prefix>/amazonlinux/amazonlinux:latest reaches status.phase == "Succeeded" within 900 s. On failure the check's own message is 'pod <name> ended in phase <phase> instead of Succeeded -- the node role's AmazonEC2ContainerRegistryReadOnly permissions did not enable a real ECR image pull' (fixed text; <name> and <phase> come from the run), which was never even reached.
Actual (emulator): nothing observable — the run is terminated at the harness cap with no step graded. No node is ever Ready, so neither the pull nor its permission gate is exercised.

Smithy consulted (eks): CreateNodegroup POST /clusters/{clusterName}/node-groups -> 200 {nodegroup}; required clusterName/nodegroupName/subnets/nodeRole; errors ClientException 400, InvalidParameterException 400, InvalidRequestException 400, ResourceInUseException 409, ResourceLimitExceededException 400, ServerException 500, ServiceUnavailableException 503. DescribeNodegroup GET /clusters/{clusterName}/node-groups/{nodegroupName} -> 200 {nodegroup} (adds ResourceNotFoundException 404). DescribeCluster GET /clusters/{name} -> 200 {cluster}. The Ready-node condition, the pull-through-cache repository URI shape and the pod's terminal phase are recorded behavior only.

## Steps to Reproduce
Build and boot the emulator from this checkout and replay ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy; it reproduces as 'Error: the check timed out: its process outlived its 60s budget and was killed'.

1. ec2 DescribeVpcs/DescribeSubnets to pick >= 2 subnets in distinct AZs of the shared VPC (EKS requires >= 2 AZs).
2. cloudformation CreateStack (Capabilities CAPABILITY_IAM, CAPABILITY_NAMED_IAM) with: AWS::IAM::Role ClusterRole (trust eks.amazonaws.com, AmazonEKSClusterPolicy); AWS::IAM::Role NodeRole (trust ec2.amazonaws.com, AmazonEKSWorkerNodePolicy + AmazonEKS_CNI_Policy + AmazonEC2ContainerRegistryReadOnly, plus an inline Allow of ecr:BatchImportUpstreamImage and ecr:CreateRepository on repository/<cache-prefix>/*); AWS::EKS::Cluster (RoleArn = ClusterRole, ResourcesVpcConfig.SubnetIds across the two AZs, EndpointPublicAccess true, AccessConfig API_AND_CONFIG_MAP with BootstrapClusterCreatorAdminPermissions true); AWS::EKS::Nodegroup (ClusterName = Ref Cluster, NodeRole = GetAtt NodeRole.Arn, Subnets, ScalingConfig Min/Max/Desired 1, InstanceTypes [t3.medium], AmiType AL2023_x86_64_STANDARD); AWS::ECR::PullThroughCacheRule (EcrRepositoryPrefix <cache-prefix>, UpstreamRegistryUrl public.ecr.aws). Poll DescribeStacks until CREATE_COMPLETE (budget 1800 s) and record the latency.
   -> AWS: CREATE_COMPLETE.
   -> Emulator: record the status reached and how long each resource costs.
3. eks DescribeNodegroup(clusterName, nodegroupName) until status == ACTIVE.
   -> AWS: reaches ACTIVE.
   -> Emulator: record the statuses observed and whether it ever settles.
4. ecr GetAuthorizationToken -> authorizationData[0].proxyEndpoint; build the image URI <host>/<cache-prefix>/amazonlinux/amazonlinux:latest.
5. `aws eks update-kubeconfig --name <cluster> --region <region> --kubeconfig <path>`, then poll `kubectl --kubeconfig <path> get nodes -o json` every 15 s for 420 s.
   -> AWS: an item with condition type=Ready, status="True".
   -> Emulator: observe whether any node object is ever listed (expected today: none).
6. `kubectl apply` a one-shot pod (restartPolicy Never, command ["sh","-c","echo pulled-ok"]) on that image URI, then poll `kubectl get pod <name> -o jsonpath={.status.phase}` every 10 s for 900 s.
   -> AWS: phase Succeeded.
   -> Emulator: unreachable today — the run is killed at its budget before any of this is graded.
7. Re-replay exactly the id in trace_ids with per-wait timing recorded, to confirm the fix and to settle which wait stalls.
