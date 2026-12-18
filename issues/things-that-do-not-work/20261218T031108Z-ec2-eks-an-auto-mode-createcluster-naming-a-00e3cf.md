Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 8d7c19d79747f7a8673131ab108f37a02984d986

# ec2__eks: an Auto Mode CreateCluster naming a node role IAM does not hold never answers — both arms of the auto-mode flow reach no verdict

> _Note: this issue was identified against the code base at commit `8d7c19d79747f7a8673131ab108f37a02984d986`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
ONE net-new root cause in the eks crate's CreateCluster auto-mode (computeConfig) path, grounded in the only failing ec2__eks check this run that the report marks neither "ALREADY FILED" nor "OWNED by" — the other 13 ec2__eks failures are owned by 20261217T004949Z-ec2-eks-createcluster-accepts-five-invalid-vpc-tag.md, 20261217T004949Z-ec2-eks-a-managed-node-group-s-instances.md or 20261217T141759Z-ec2-eks-the-eks-cluster-activation-prefix-consumes.md and were skipped.

Cause 1 of 1: an EKS Auto Mode cluster create — computeConfig {enabled: true, nodePools: ["general-purpose"], nodeRoleArn: <role>} together with kubernetesNetworkConfig.elasticLoadBalancing.enabled and storageConfig.blockStorage.enabled — produces no client-observable outcome in either arm: neither the positive control (a live node role, which must be accepted and read back) nor the negative arm (a node role IAM no longer holds, which must be refused) is ever reached, and the flow's own cleanup (delete_cluster followed by polling until DescribeCluster is not-found) never converges either. The client is killed at its budget with nothing graded.
Failing check: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

AWS:      Smithy (com.amazonaws.eks#AWSWesleyFrontend): CreateCluster is POST /clusters, success code 200, required members name (ClusterName, length 1-100, pattern ^[0-9A-Za-z][A-Za-z0-9\\-_]*$), roleArn and resourcesVpcConfig, optional computeConfig (ComputeConfigRequest), storageConfig, kubernetesNetworkConfig, accessConfig and bootstrapSelfManagedAddons, output member `cluster`; modelled errors ClientException 400, InvalidParameterException 400, ResourceInUseException 409, ResourceLimitExceededException 400, UnsupportedAvailabilityZoneException 400, ServerException 500, ServiceUnavailableException 503. The model does not state the node-role existence rule, so for that: recorded behavior only — the accepted create answers 200 with cluster.status "CREATING" and cluster.computeConfig.nodeRoleArn echoing the request's node role; the identical create whose computeConfig.nodeRoleArn names a role IAM does not hold is refused 400 InvalidParameterException with the message "Provided NodeRole does not exist" (the whole sentence is fixed text, no variable part), and leaves no cluster behind — DescribeCluster for that name then answers 404 ResourceNotFoundException with "No cluster found for name: <name>.", whose fixed text is "No cluster found for name: " plus the trailing period and whose variable part is the cluster name taken from the request. Both arms complete well inside one client session.
Emulator: no answer of any kind is observed. The replay detail is "the check timed out: its process outlived its 60s budget and was killed" — no 200 with CREATING, no InvalidParameterException refusal, and no terminal/absent cluster state is ever read, so the flow does not settle and the client is cut off mid-call. (The 60s is this run's harness budget, a per-run value; the requirement is that the create answers and the cluster reaches — or, after a delete, leaves — a terminal state without further prompting.)
Why:      a client that creates an EKS Auto Mode cluster gets neither a cluster nor a diagnosis. Its own timeout and retry logic never fires because the operation never answers, so nothing distinguishes "the node role is wrong" from "the service is unreachable"; eksctl/cdk/`aws eks wait cluster-active` orchestration hangs instead of converging, and the one rule this flow exists to prove — that Auto Mode validates computeConfig.nodeRoleArn against IAM before creating anything — is unobservable.
Fix:      the EKS CreateCluster handler's auto-mode (computeConfig) path in the eks crate — validate computeConfig.nodeRoleArn against IAM on the request and answer InvalidParameterException "Provided NodeRole does not exist" without writing any cluster state — plus the cluster activation/deletion settlement machinery of the cluster slice, so an accepted auto-mode create reaches a terminal status and a deleted cluster stops being describable promptly for a polling client.
Relation to what is already filed: 20261217T212524Z-ec2-eks-eks-auto-mode-cluster-whose-node-role-does.md and 20261218T015133Z-ec2-eks-an-auto-mode-createcluster-naming-a.md describe this same scenario, but the report marks this failure neither ALREADY FILED nor OWNED, so neither carries its replay key; it is re-filed here so the cause is not lost.
Traces:   ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
Suite simparity-behavioral-aws-v1: 362/441 passed (82.1%). Service ec2__eks 8/22 (36%) with 14 failures, of which this is the only one the report marks neither "ALREADY FILED" nor "OWNED by".

[mismatch] ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (Smithy + recorded behavior):
  - Control arm: CreateCluster with computeConfig {enabled: true, nodePools: ["general-purpose"], nodeRoleArn: <live role>} -> HTTP 200, cluster.status == "CREATING", cluster.computeConfig.nodeRoleArn == the request's node role.
  - Negative arm: the identical request whose computeConfig.nodeRoleArn names a role deleted from IAM (iam.GetRole answers NoSuchEntity for it) -> HTTP 400 InvalidParameterException, Message == "Provided NodeRole does not exist" (all fixed text).
  - After the refusal: DescribeCluster(name=<refused name>) -> 404 ResourceNotFoundException, Message == "No cluster found for name: <name>." — fixed text around the cluster name taken from the request.
  - Cleanup: DeleteCluster on the accepted cluster, after which DescribeCluster stops answering 200 and settles on ResourceNotFoundException.

Actual (emulator):
  Nothing is answered. The check is killed at its budget before any of the above is observed — no status code, no error code, no terminal or absent cluster state. The "60s" and the per-run cluster/role names are environment values, not requirements.

## Steps to Reproduce
Boot the emulator from this checkout and point boto3 ec2/iam/eks clients at it.
1. Create a VPC with two subnets in distinct availability zones.
2. iam.create_role for the control plane (eks.amazonaws.com trust) with AmazonEKSClusterPolicy; iam.create_role twice for nodes (ec2.amazonaws.com trust) with AmazonEKSWorkerNodePolicy; delete the second node role and confirm iam.get_role answers NoSuchEntity for it.
3. Control arm: eks.create_cluster(name=<n1>, roleArn=<cluster role>, resourcesVpcConfig={subnetIds: [<2 subnets>]}, accessConfig={authenticationMode: "API"}, computeConfig={enabled: True, nodePools: ["general-purpose"], nodeRoleArn: <live node role>}, kubernetesNetworkConfig={elasticLoadBalancing: {enabled: True}}, storageConfig={blockStorage: {enabled: True}}, bootstrapSelfManagedAddons=False). Expect 200 with cluster.status "CREATING" and computeConfig.nodeRoleArn echoed.
4. Negative arm: the same request with name=<n2> and nodeRoleArn=<the deleted role's ARN>. Expect 400 InvalidParameterException "Provided NodeRole does not exist".
5. eks.describe_cluster(name=<n2>) -> expect 404 ResourceNotFoundException "No cluster found for name: <n2>.".
6. eks.delete_cluster(name=<n1>) and poll describe_cluster until it answers ResourceNotFoundException.
Against the emulator the client never gets past steps 3-4 inside its session and is killed at its budget with nothing graded.
Replay: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.
