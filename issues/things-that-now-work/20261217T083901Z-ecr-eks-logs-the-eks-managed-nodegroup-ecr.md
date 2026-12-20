Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 942b98dfc0f40e999d61621659ed6f0246a1311c

# ecr__eks__logs: the EKS managed-nodegroup ECR-pull e2e reaches no verdict — no worker node ever becomes Ready and no pod ever reaches a terminal phase, so the node role's AmazonEC2ContainerRegistryReadOnly pull is unobservable

> _Note: this issue was identified against the code base at commit `942b98dfc0f40e999d61621659ed6f0246a1311c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
ONE net-new root cause under the suite heading '### ecr__eks__logs' (12/17, 5 failed). The other four failures in that heading are marked OWNED (20261205T215834Z-ecr-eks-logs-2-net-new-root-causes--r3.md and 20261207T205006Z-ecr-eks-logs-the-fargate-pod-execution-role--r2.md) and are excluded here; this check is marked neither 'OWNED by' nor 'ALREADY FILED'.

Cause 1 of 1: a CloudFormation-deployed EKS cluster + AWS::EKS::Nodegroup never yields a Kubernetes worker node that reports Ready, and no pod scheduled onto it ever reaches a terminal phase, so the behaviour under test — a node role carrying AmazonEC2ContainerRegistryReadOnly letting a pod pull its image from a private ECR pull-through-cache repository and run to completion — is never observable.
Failing check id for this cause: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy.

  AWS: Smithy (eks, services/service-com-amazonaws-eks-awswesleyfrontend/smithy-model/com-amazonaws-eks-awswesleyfrontend.json): CreateNodegroup POST /clusters/{clusterName}/node-groups -> 200 {nodegroup}; Nodegroup.status is NodegroupStatus (CREATING|ACTIVE|UPDATING|DELETING|CREATE_FAILED|DELETE_FAILED|DEGRADED) and settles to ACTIVE; DescribeNodegroup GET /clusters/{clusterName}/node-groups/{nodegroupName} reads it back; DescribeCluster exposes the cluster's endpoint and certificateAuthority, which `aws eks update-kubeconfig` turns into a working kubeconfig. The data-plane consequence is recorded behavior only (the model describes no Kubernetes object): once the nodegroup is ACTIVE its EC2 instances join the cluster and `kubectl get nodes` reports at least one node with condition type Ready / status "True"; a pod whose image is <registry>/<prefix>/amazonlinux/amazonlinux:latest, where <registry> is the proxyEndpoint host GetAuthorizationToken returns and <prefix> is the pull-through-cache prefix from the request, is pulled through the cache by the node role's AmazonEC2ContainerRegistryReadOnly grant and reaches phase Succeeded. The cluster name, nodegroup name, role names, subnet ids and cache prefix in any one run are per-run values and are not requirements; the requirement is that a Ready node and a Succeeded pod become observable.
  Emulator: the check reaches no assertion at all — the replay detail is, verbatim, 'Error: the check timed out: its process outlived its 60s budget and was killed'. Nothing was refused: every call the check was able to make was answered, so NO HTTP status, error code or error message diverges here; what is missing is the asynchronous settlement and the served data plane. Hypothesis (not attributable from this replay): the CFN stack's EKS cluster/nodegroup CREATE_COMPLETE wait and the 420 s `kubectl get nodes` Ready poll never converge because the emulated cluster serves no Kubernetes node object, and beyond that no pod runtime exists, so the 900 s terminal-phase poll could not have passed with more budget either.
  Why: a client cannot run any workload on EKS in this emulator and cannot test the single most common EKS/ECR wiring there is — whether a node role's ECR permissions actually permit an image pull. An unauthorized node role and a correctly authorized one are indistinguishable, because neither ever produces a running pod; every tutorial, CDK construct and CI job that deploys a nodegroup and waits for a Ready node hangs instead of failing with a diagnosis.
  Fix: the eks nodegroup/data-plane component — the nodegroup's CREATING -> ACTIVE settlement (and the CloudFormation AWS::EKS::Nodegroup handler that drives it) plus the served cluster API that must publish a Ready node object for an ACTIVE nodegroup and admit/run a pod, with the image pull authorized through the node role's ECR grant against the pull-through-cache prefix. Adjacent OPEN issues that carry neither this check id nor its replay key, named so one fix can be shared: 20261205T033635Z-eks-5-net-new-root-causes-no-multi.md (no multi-stage cluster/nodegroup lifecycle flow, asynchronous settlement), 20261205T215834Z-ecr-eks-logs-2-net-new-root-causes--r3.md (the same serial ACTIVE waits in the same service heading), and the pull-through-cache mirroring cause in 20261024T014332Z-ecr-asynchronous-effects-never-occur-and-several-enforcement.md (cause 1), which this check's image URI depends on.
  Traces: ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy ('the check timed out: its process outlived its 60s budget and was killed').

## Evidence
Suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 387/530 passed (73.0%), 105 mismatched, 38 errored, 0 skipped, bootstrap_signal false. Service heading '### ecr__eks__logs': 12/17 (71%), 5 failed; four of the five are marked OWNED by an open issue, this one is not.

Failing check, verbatim from the report:
[mismatch] ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy — Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS):
- CreateStack with an IAM cluster role (AmazonEKSClusterPolicy), an IAM node role (AmazonEKSWorkerNodePolicy + AmazonEKS_CNI_Policy + AmazonEC2ContainerRegistryReadOnly plus an inline allow of ecr:BatchImportUpstreamImage/ecr:CreateRepository on arn:aws:ecr:<region>:<account>:repository/<prefix>/*), an AWS::EKS::Cluster (AccessConfig API_AND_CONFIG_MAP, BootstrapClusterCreatorAdminPermissions true), an AWS::EKS::Nodegroup (t3.medium, AL2023_x86_64_STANDARD, min/max/desired 1) and an AWS::ECR::PullThroughCacheRule for public.ecr.aws reaches CREATE_COMPLETE.
- `aws eks update-kubeconfig --name <cluster>` yields a kubeconfig with which `kubectl get nodes -o json` reports, within 420 s, at least one node carrying a condition {type: "Ready", status: "True"}.
- `kubectl apply` of a one-container pod whose image is <proxyEndpoint host>/<prefix>/amazonlinux/amazonlinux:latest and whose command is `sh -c echo pulled-ok`, with restartPolicy Never, reaches phase Succeeded within 900 s (the check's own failure text for the wrong outcome is: "pod <name> ended in phase <phase> instead of Succeeded -- the node role's AmazonEC2ContainerRegistryReadOnly permissions did not enable a real ECR image pull" — fixed text, with <name> and <phase> taken from the request and the served state).
Actual (emulator): no assertion is reached; the check's process is killed at the 60 s replay ceiling. No Ready node, no pod phase, and no refusal to grade — no HTTP status, error code or error message of the emulator is being graded as divergent here.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay ecr__eks__logs.deploy-eks-nodegroup-with-ecr-readonly-policy; it reproduces as 'the check timed out: its process outlived its 60s budget and was killed'.
2. Pick two subnet ids in distinct AZs of the run's shared VPC (ec2 DescribeVpcs + DescribeSubnets).
3. cloudformation.create_stack with Capabilities CAPABILITY_IAM/CAPABILITY_NAMED_IAM and the template described in Evidence (cluster role, node role with AmazonEC2ContainerRegistryReadOnly, AWS::EKS::Cluster, AWS::EKS::Nodegroup 1x t3.medium AL2023_x86_64_STANDARD, AWS::ECR::PullThroughCacheRule for public.ecr.aws); poll describe_stacks every 5 s and record how long the stack takes to reach CREATE_COMPLETE and whether it ever does.
4. eks describe_nodegroup(clusterName=<cluster>, nodegroupName=<ng>) — record the status sequence and whether it reaches ACTIVE.
5. ecr get_authorization_token() and take authorizationData[0].proxyEndpoint as the registry host; build image_uri = <host>/<prefix>/amazonlinux/amazonlinux:latest.
6. Run `aws eks update-kubeconfig --name <cluster> --region <region> --kubeconfig <path>`, then poll `kubectl --kubeconfig <path> get nodes -o json` every 15 s for 420 s.
   -> AWS: at least one node reports condition Ready=True.
   -> Emulator: record whether any node object is ever served.
7. `kubectl apply -f -` a pod {restartPolicy: Never, containers: [{image: image_uri, command: ["sh","-c","echo pulled-ok"]}]} in namespace default, then poll `kubectl get pod <name> -o jsonpath={.status.phase}` every 10 s for 900 s.
   -> AWS: the phase reaches Succeeded (the image was pulled through the cache under the node role's ECR grant).
   -> Emulator: record whether any phase is ever reported.
8. Re-replay exactly the id in trace_ids, with per-wait timing recorded, to confirm the fix and to settle which wait blocks.
