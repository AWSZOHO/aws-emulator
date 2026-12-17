Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 416aeee9c2d579319757d5262cc5b931365ecf91

# ecr__eks__logs: an EKS managed node group whose node role carries AmazonEC2ContainerRegistryReadOnly never settles into a runnable data plane, so the ECR pull-through-cache pod e2e reaches no verdict inside its budget

> _Note: this issue was identified against the code base at commit `416aeee9c2d579319757d5262cc5b931365ecf91`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
ONE net-new root cause under the suite heading '### ecr__eks__logs' (12/17, 5 failed). The other four failures under that heading are marked OWNED (20261205T215834Z-ecr-eks-logs-2-net-new-root-causes--r3.md and 20261207T205006Z-ecr-eks-logs-the-fargate-pod-execution-role--r2.md) and are excluded here; this check is marked neither 'OWNED by' nor 'ALREADY FILED', so no open issue carries its replay key.

Cause 1 of 1: a CloudFormation-deployed AWS::EKS::Cluster + AWS::EKS::Nodegroup never produces a Kubernetes worker node that reports Ready, and no pod scheduled onto it ever reaches a terminal phase, so the behaviour under test — a node role carrying AmazonEC2ContainerRegistryReadOnly letting a pod pull its image from a private ECR pull-through-cache repository and run to completion — is never observable.
Failing check id for this cause: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

  AWS: Smithy (eks, services/service-com-amazonaws-eks-awswesleyfrontend/smithy-model/com-amazonaws-eks-awswesleyfrontend.json): CreateNodegroup POST /clusters/{clusterName}/node-groups -> 200 {nodegroup} (required clusterName, nodegroupName, subnets, nodeRole; errors ClientException/InvalidParameterException/InvalidRequestException 400, ResourceInUseException 409, ResourceLimitExceededException 400, ServerException 500, ServiceUnavailableException 503); DescribeNodegroup GET /clusters/{clusterName}/node-groups/{nodegroupName} -> 200 {nodegroup} reads it back, and Nodegroup.status settles from CREATING to ACTIVE. DescribeCluster publishes the endpoint and certificateAuthority that `aws eks update-kubeconfig` turns into a working kubeconfig. The data-plane consequence is recorded behavior only (the model describes no Kubernetes object): once the node group is ACTIVE its instances join the cluster and `kubectl get nodes -o json` reports at least one node carrying condition {type: "Ready", status: "True"}; a one-container pod whose image is <proxyEndpoint host>/<cache-prefix>/amazonlinux/amazonlinux:latest — host from ecr GetAuthorizationToken authorizationData[0].proxyEndpoint, prefix from the AWS::ECR::PullThroughCacheRule in the request — is pulled through the cache under the node role's AmazonEC2ContainerRegistryReadOnly grant and reaches phase Succeeded. Cluster/role/node-group names, subnet ids, the cache prefix and the pod name in any one run are per-run values and are not requirements; the requirement is that a Ready node and a Succeeded pod become observable.
  Emulator: the check reaches no assertion at all — the replay detail is, verbatim, 'Error: the check timed out: its process outlived its 60s budget and was killed'. Nothing was refused: every call the check managed to make was answered, so NO HTTP status, error code or error message diverges here; what is missing is the asynchronous settlement and the served data plane. Hypothesis (not attributable from this replay alone): the stack's cluster/node-group CREATE_COMPLETE wait and the 420 s `kubectl get nodes` Ready poll never converge because the emulated cluster serves no node object for an ACTIVE node group, and beyond that no pod runtime exists, so the 900 s terminal-phase poll could not have passed with a larger budget either.
  Why: a client cannot run any workload on EKS in this emulator and cannot test the commonest EKS/ECR wiring there is — whether a node role's ECR permissions actually permit an image pull. A correctly authorized node role and an unauthorized one are indistinguishable, because neither ever yields a running pod; every tutorial, CDK construct or CI job that deploys a node group and waits for a Ready node hangs instead of failing with a diagnosis.
  Fix: the eks node-group and served-cluster data-plane component — the CREATING -> ACTIVE settlement of a node group (and the CloudFormation AWS::EKS::Nodegroup handler that drives it), plus the served cluster API that must publish a Ready node object for an ACTIVE node group and admit and run a pod, with the image pull authorized through the node role's ECR grant against the pull-through-cache prefix. Adjacent OPEN issues named so one fix can be shared (none of them carries this check's replay key, so none covers it): 20261217T083901Z-ecr-eks-logs-the-eks-managed-nodegroup-ecr.md, 20261217T080224Z-ecr-eks-logs-the-ecr-read-only-managed-cb0265.md, 20261217T063817Z-ecr-eks-logs-the-ecr-read-only-managed.md, 20261217T032104Z-ecr-eks-logs-an-eks-managed-node-group.md, 20261217T001232Z-ecr-eks-logs-a-managed-node-group-whose.md, 20261216T161935Z-ecr-eks-logs-the-managed-node-group-with.md and 20261205T033635Z-eks-5-net-new-root-causes-no-multi.md (no multi-stage cluster/node-group lifecycle, asynchronous settlement); the pull-through-cache mirroring cause this check's image URI depends on is in 20261024T014332Z-ecr-asynchronous-effects-never-occur-and-several-enforcement.md (cause 1).
  Traces: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy ('the check timed out: its process outlived its 60s budget and was killed').

## Evidence
Suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 387/530 passed (73.0%), 105 mismatched, 38 errored, 0 skipped, bootstrap_signal false. Service heading '### ecr__eks__logs': 12/17 (71%), 5 failed; four of the five are marked OWNED by an open issue, this one is marked neither OWNED nor ALREADY FILED.

Failing check, verbatim from the report:
[mismatch] ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy — Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS):
- CreateStack with an IAM cluster role (AmazonEKSClusterPolicy), an IAM node role (AmazonEKSWorkerNodePolicy + AmazonEKS_CNI_Policy + AmazonEC2ContainerRegistryReadOnly plus an inline allow of ecr:BatchImportUpstreamImage / ecr:CreateRepository on arn:<partition>:ecr:<region>:<account>:repository/<prefix>/*), an AWS::EKS::Cluster (AccessConfig API_AND_CONFIG_MAP, BootstrapClusterCreatorAdminPermissions true), an AWS::EKS::Nodegroup (t3.medium, AL2023_x86_64_STANDARD, min/max/desired 1) and an AWS::ECR::PullThroughCacheRule for public.ecr.aws reaches CREATE_COMPLETE, and DescribeNodegroup reports status ACTIVE.
- `aws eks update-kubeconfig --name <cluster>` yields a kubeconfig with which `kubectl get nodes -o json` reports, within 420 s, at least one node carrying condition {type: "Ready", status: "True"}.
- `kubectl apply` of a pod {restartPolicy: Never, containers: [{image: <proxyEndpoint host>/<prefix>/amazonlinux/amazonlinux:latest, command: ["sh","-c","echo pulled-ok"]}]} reaches phase Succeeded within 900 s. The check's own wrong-outcome text is: "pod <name> ended in phase <phase> instead of Succeeded -- the node role's AmazonEC2ContainerRegistryReadOnly permissions did not enable a real ECR image pull" — fixed text, with <name> and <phase> taken from the request and the served state.
Actual (emulator): no assertion is reached; the check's process is killed at the 60 s replay ceiling. No Ready node is ever served, no pod phase is ever reported, and nothing is refused — so no HTTP status, error code or error message of the emulator is graded as divergent here; the divergence is the missing asynchronous settlement and the absent served data plane.

Per-service bootstrap gate: get_bootstrap_status() reports pending: [] (nothing is pending) and the constituent services of this heading are stood up (service-com-amazonaws-ecr-amazonec2containerregistry-v20150921, service-com-amazonaws-eks-awswesleyfrontend, service-com-amazonaws-cloudwatchlogs-logs-20140328), so this is filed, not deferred.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy; it reproduces as 'the check timed out: its process outlived its 60s budget and was killed'.
2. Pick two subnet ids in distinct AZs of the run's shared VPC (ec2 DescribeVpcs + DescribeSubnets).
3. cloudformation.create_stack with Capabilities CAPABILITY_IAM/CAPABILITY_NAMED_IAM and the template described in Evidence (cluster role, node role with AmazonEC2ContainerRegistryReadOnly, AWS::EKS::Cluster, AWS::EKS::Nodegroup 1x t3.medium AL2023_x86_64_STANDARD, AWS::ECR::PullThroughCacheRule for public.ecr.aws); poll describe_stacks every 5 s and record how long the stack takes to reach CREATE_COMPLETE and whether it ever does.
4. eks describe_nodegroup(clusterName=<cluster>, nodegroupName=<ng>) — record the status sequence and whether it ever reaches ACTIVE.
5. ecr get_authorization_token() and take authorizationData[0].proxyEndpoint as the registry host; build image_uri = <host>/<prefix>/amazonlinux/amazonlinux:latest.
6. Run `aws eks update-kubeconfig --name <cluster> --region <region> --kubeconfig <path>`, then poll `kubectl --kubeconfig <path> get nodes -o json` every 15 s.
   -> AWS: at least one node reports condition Ready=True.
   -> Emulator: record whether any node object is ever served.
7. `kubectl apply -f -` a pod {restartPolicy: Never, containers: [{image: image_uri, command: ["sh","-c","echo pulled-ok"]}]} in namespace default, then poll `kubectl get pod <name> -n default -o jsonpath={.status.phase}` every 10 s.
   -> AWS: the phase reaches Succeeded (the image was pulled through the cache under the node role's ECR grant).
   -> Emulator: record whether any phase is ever reported.
8. Re-replay exactly the id in trace_ids, with per-wait timing recorded, to confirm the fix and to settle which wait blocks.
