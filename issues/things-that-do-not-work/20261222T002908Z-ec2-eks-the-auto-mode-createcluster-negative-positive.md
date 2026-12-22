Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 7a312b5afb995269d6ffdc14076b60f8394fffbc

# ec2__eks: the Auto Mode CreateCluster negative/positive pair reaches no verdict — the check is killed at its 60 s budget, so the 'Provided NodeRole does not exist' refusal is never produced

> _Note: this issue was identified against the code base at commit `7a312b5afb995269d6ffdc14076b60f8394fffbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
ONE net-new root cause, grounded in a behavioral check the suite report lists under '### ec2__eks' and marks neither ALREADY FILED nor OWNED by any open issue's replay key. Related prior art (named here, not covering this): open issues 20261217T004949Z-ec2-eks-createcluster-accepts-five-invalid-vpc-tag.md and 20261217T004949Z-ec2-eks-a-managed-node-group-s-instances.md own other ec2__eks CreateCluster/node-group failures; neither owns this check's replay key. Not a REOPENS: nothing here is a refusal of an operation a fixed issue claimed to fix — the emulator produces no answer at all.

Cause 1 of 1: an EKS Auto Mode CreateCluster flow (a control create with a live node role, then the same request naming a node role IAM no longer holds) never settles inside a client session, so neither the acceptance nor the refusal is ever observed. Failing check id: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

AWS:      Smithy com.amazonaws.eks#CreateCluster (POST /clusters -> 200 {cluster: Cluster}) takes computeConfig (ComputeConfigRequest: enabled, nodePools, nodeRoleArn), kubernetesNetworkConfig.elasticLoadBalancing, storageConfig.blockStorage and bootstrapSelfManagedAddons, and models ClientException / InvalidParameterException / ResourceLimitExceededException / UnsupportedAvailabilityZoneException (400), ResourceInUseException (409), ServerException (500), ServiceUnavailableException (503). An Auto Mode create whose computeConfig.nodeRoleArn names a role IAM does not hold is refused 400 InvalidParameterException with the message 'Provided NodeRole does not exist' — fixed text, no variable parts (it names no ARN) — and persists nothing, so DescribeCluster on that name then answers 404 ResourceNotFoundException with 'No cluster found for name: <name>.' (fixed text 'No cluster found for name: ' plus the requested name from the request and a trailing period). The identical request with a live node role is accepted, returns status 'CREATING' and reads computeConfig.nodeRoleArn back as the role that was passed. Every one of these answers must arrive inside a client session: an EKS API call is a synchronous control-plane call, not a long poll.
Emulator: nothing gradeable is produced. The replay reports 'Error: the check timed out: its process outlived its 60s budget and was killed'. No HTTP status, no error code and no message is recorded for either the accepted control create or the refused one, and the DescribeCluster absence read is never attempted. Hypothesis (neither the model nor the recording states where it stalls): the positive control's retry loop absorbs the whole session — the check retries CreateCluster up to eight times with escalating sleeps while the emulator keeps answering InvalidParameterException (the code the loop treats as IAM propagation) — or the registered teardown's delete-and-wait never sees the cluster stop describing, so DeleteCluster's effect never lands. Either way the emulator must answer, accept or refuse, within one client session.
Why:      a client driving EKS Auto Mode gets neither a cluster nor an error: the call hangs instead of failing, so client timeout/retry logic never fires and CI pipelines that create an Auto Mode cluster — or that assert a bad nodeRoleArn is rejected before any infrastructure is built — wait forever. A refusal that never arrives is strictly worse than a wrong one: a caller cannot tell a validation failure from an outage.
Fix:      the eks crate's CreateCluster handler and the Auto Mode (computeConfig) validation it runs, plus the cluster-lifecycle state the delete path projects — the Auto Mode create with a live nodeRoleArn must be accepted synchronously with status CREATING and the nodeRoleArn echoed, a computeConfig.nodeRoleArn that IAM does not hold must be refused 400 InvalidParameterException 'Provided NodeRole does not exist' with nothing persisted, DescribeCluster on the refused name must answer 404 'No cluster found for name: <name>.', and DeleteCluster must drive the cluster to a state where DescribeCluster answers ResourceNotFoundException. Nothing on this path may hang.
Traces:   ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
[mismatch] ec2__eks.auto-mode-node-role-that-does-not-exist-rejected:
  Error: the check timed out: its process outlived its 60s budget and was killed

Actual (emulator): no status, no error code, no message — the process is killed with no assertion graded. The check's own asserts that are never reached:
  assert created["status"] == "CREATING"
  assert created["computeConfig"]["nodeRoleArn"] == live_node_role
  assert (code, message) == ("InvalidParameterException", "Provided NodeRole does not exist")
  assert absent == f"No cluster found for name: {refused}."

Expected (AWS): eks.create_cluster(name=<a>, roleArn=<cluster role>, resourcesVpcConfig={'subnetIds': [s1, s2]}, accessConfig={'authenticationMode': 'API'}, computeConfig={'enabled': True, 'nodePools': ['general-purpose'], 'nodeRoleArn': <live role>}, kubernetesNetworkConfig={'elasticLoadBalancing': {'enabled': True}}, storageConfig={'blockStorage': {'enabled': True}}, bootstrapSelfManagedAddons=False) answers 200 with cluster.status 'CREATING' and computeConfig.nodeRoleArn equal to the role passed; the same request with a nodeRoleArn whose IAM role was deleted (iam.get_role answers NoSuchEntity) answers 400 InvalidParameterException 'Provided NodeRole does not exist'; eks.describe_cluster(name=<the refused name>) then answers 404 ResourceNotFoundException 'No cluster found for name: <that name>.'

The failure is the emulator's: the check declares no tool it lacks, performs no name resolution of its own, and the harness reports a killed process rather than a transport error.

## Steps to Reproduce
1. Boot the emulator and point boto3 eks, ec2 and iam clients at it; have two subnets in two EKS-capable AZs.
2. Create a cluster service role (trust eks.amazonaws.com + AmazonEKSClusterPolicy) and two node roles (trust ec2.amazonaws.com + AmazonEKSWorkerNodePolicy); delete one of the node roles and confirm iam.get_role on it answers NoSuchEntity.
3. eks.create_cluster(...) as in Evidence with the LIVE node role — expect a synchronous 200 whose cluster.status is 'CREATING' and whose computeConfig.nodeRoleArn is the role passed, without the call needing retries.
4. eks.create_cluster(...) with the identical body but the DELETED node role — expect 400 InvalidParameterException 'Provided NodeRole does not exist'.
5. eks.describe_cluster(name=<the refused cluster name>) — expect 404 ResourceNotFoundException 'No cluster found for name: <that name>.'
6. eks.delete_cluster(name=<the accepted cluster>) and poll DescribeCluster — expect it to stop describing (ResourceNotFoundException) within a bounded wait.
7. Observe instead that the whole sequence does not complete inside the 60 s process budget: re-replay ec2__eks.auto-mode-node-role-that-does-not-exist-rejected to confirm the fix.
