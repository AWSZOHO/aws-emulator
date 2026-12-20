Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 8839986f7cc654e8c1af6907ebaaad6ef757bb9b

# ec2__eks: the Auto Mode nodeRoleArn refusal is never reached — the create-and-wait prefix consumes the whole session and the check is killed at 60 s

> _Note: this issue was identified against the code base at commit `8839986f7cc654e8c1af6907ebaaad6ef757bb9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
ONE net-new root cause reached through one EC2+EKS flow. The failing check is marked neither "ALREADY FILED" nor "OWNED by" in the suite report, so no open issue carries its replay key.

Cause 1 of 1: the CreateCluster-to-readable prefix consumes a polling client's whole session, so the Auto Mode node-role validation that follows it is never exercised.
Failing check: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

AWS:      Smithy (com.amazonaws.eks#AWSWesleyFrontend): CreateCluster answers 200 with a Cluster in status CREATING and declares InvalidParameterException (httpError 400) among its client errors. An Auto Mode create (computeConfig enabled with a nodeRoleArn, kubernetesNetworkConfig elasticLoadBalancing enabled, storageConfig blockStorage enabled) whose nodeRoleArn names a role IAM does not hold is refused with error code InvalidParameterException and the message "Provided NodeRole does not exist" — fixed text, no request values in it — and creates nothing: DescribeCluster for that name then answers "No cluster found for name: <name>.", where only <name> comes from the request. The identical request naming a live node role is accepted, starts in status CREATING and reads computeConfig.nodeRoleArn back as the role it was given. CreateCluster STOPS answering InvalidParameterException once the roles it names exist, so a client that retries only that code converges instead of sleeping out its session.
Emulator: the check is killed outright — "Error: the check timed out: its process outlived its 60s budget and was killed" — so neither the control create nor the Auto Mode refusal is graded. The replay does not name which call held the budget.
Why:      Auto Mode's node-role validation is the guard that stops a cluster being created around a role that cannot be assumed. Against the emulator a client never learns whether the refusal exists: it cannot distinguish "the node role is missing" from "the create is merely slow", and a client that retries InvalidParameterException while IAM propagates can burn its entire session in the prefix.
Fix:      the eks crate's cluster-creation path (services/service-com-amazonaws-eks-awswesleyfrontend) — CreateCluster must settle promptly once the roles it names exist, so the create-and-wait prefix is terminal on a prompt poll, and must refuse an Auto Mode nodeRoleArn naming a non-existent role with InvalidParameterException "Provided NodeRole does not exist" while leaving no cluster readable.
Related open issue: 20261217T141759Z-ec2-eks-the-eks-cluster-activation-prefix-consumes.md lists this check among its Issue-Trace-Ids and describes the same activation-prefix cause, but carries replay keys only for its two sibling checks — the kill leaves this one with no key, which is why the report did not mark it OWNED. Treat this as the same root cause: fixing that issue should close this one, and this entry exists so the Auto Mode check is re-replayed when it is.
Traces:   ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
Suite simparity-behavioral-aws-v1: 2234/3271 passed (68.3%); service ec2__eks 8/22 with 14 failures, of which this is the only one the report marks neither "ALREADY FILED" nor "OWNED by".

[mismatch] ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
  Error: the check timed out: its process outlived its 60s budget and was killed

What the check would have graded, in order:
  1. iam.get_role for the deleted node role answers NoSuchEntity (precondition).
  2. Control: eks.create_cluster with the Auto Mode request and a LIVE node role (retrying only InvalidParameterException for IAM propagation) -> cluster status 'CREATING' and computeConfig.nodeRoleArn equal to that role.
  3. The break: the identical request naming the DELETED node role -> (code, message) == ('InvalidParameterException', 'Provided NodeRole does not exist').
  4. eks.describe_cluster for the refused name -> "No cluster found for name: <name>."

Expected (AWS): steps 2-4 all reached inside one session.
Actual (emulator): the process is killed at its 60 s budget before any of them is observed.

## Steps to Reproduce
Boot the emulator from this checkout and point boto3 ec2/eks/iam clients at it.
1. Create two subnets in two availability zones.
2. iam.create_role with an eks.amazonaws.com trust policy + AmazonEKSClusterPolicy (cluster role); iam.create_role twice with an ec2.amazonaws.com trust policy + AmazonEKSWorkerNodePolicy (one live node role, one that is then deleted). Confirm iam.get_role for the deleted one answers NoSuchEntity.
3. eks.create_cluster(name=<a>, roleArn=<cluster role>, resourcesVpcConfig={'subnetIds': <the two subnets>}, computeConfig={'enabled': True, 'nodeRoleArn': <live node role>, ...}, kubernetesNetworkConfig={'elasticLoadBalancing': {'enabled': True}}, storageConfig={'blockStorage': {'enabled': True}}, bootstrapSelfManagedAddons=False), retrying ONLY InvalidParameterException. Time how long it keeps answering InvalidParameterException after the roles already exist, and confirm the accepted cluster starts 'CREATING' with computeConfig.nodeRoleArn echoed back.
4. eks.create_cluster with the same body but nodeRoleArn=<the deleted node role> -> expect InvalidParameterException 'Provided NodeRole does not exist'.
5. eks.describe_cluster(name=<that name>) -> expect ResourceNotFoundException 'No cluster found for name: <name>.'
Against the emulator the client's session ends inside step 3.
Replay ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.
