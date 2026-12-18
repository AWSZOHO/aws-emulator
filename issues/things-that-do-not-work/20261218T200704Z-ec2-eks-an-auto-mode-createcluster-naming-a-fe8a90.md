Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 2bb60f2a0fb9d8f785f336dee13333243278d606

# ec2__eks: an Auto Mode CreateCluster naming a node role IAM does not hold never answers — both arms of the auto-mode flow reach no verdict inside a client session

> _Note: this issue was identified against the code base at commit `2bb60f2a0fb9d8f785f336dee13333243278d606`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
ONE net-new root cause in the eks crate (services/service-com-amazonaws-eks-awswesleyfrontend) exercised with ec2/iam. It is the only failing ec2__eks check this run that the report marks neither "ALREADY FILED" nor "OWNED by" — the other 13 ec2__eks failures each name an owning open issue and were skipped.

Cause 1 of 1: the EKS Auto Mode CreateCluster flow answers nothing — neither the accepted control create (live node role) nor the refusal for a computeConfig.nodeRoleArn that IAM no longer holds — and the polling client is killed with nothing graded.
Failing check: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

AWS:      Smithy (com.amazonaws.eks#AWSWesleyFrontend): CreateCluster is POST /clusters -> 200 with `cluster`; input requires name, roleArn and resourcesVpcConfig and carries accessConfig, computeConfig (ComputeConfigRequest with enabled/nodePools/nodeRoleArn), kubernetesNetworkConfig, storageConfig and bootstrapSelfManagedAddons; modelled errors ClientException/InvalidParameterException/ResourceLimitExceededException/UnsupportedAvailabilityZoneException 400, ResourceInUseException 409, ServerException 500, ServiceUnavailableException 503. DescribeCluster is GET /clusters/{name} -> 200 with `cluster`, ResourceNotFoundException 404 when absent. Recorded behavior: an Auto Mode create whose computeConfig.nodeRoleArn names a role IAM no longer holds is refused 400 InvalidParameterException with the message "Provided NodeRole does not exist" (fixed text, no variable part) and leaves NO cluster behind, so DescribeCluster on that name then answers ResourceNotFoundException with the message "No cluster found for name: <name>." — fixed text around the requested cluster name taken from the request. The identical create naming a live node role is accepted and answers status "CREATING" with computeConfig.nodeRoleArn echoing the request.
Emulator: no answer at all. The replay detail is "the check timed out: its process outlived its 60s budget and was killed", so neither arm is ever observed: no accepted CREATING control cluster, no InvalidParameterException for the dead node role, and no not-found read-back for the refused name. The client hangs on the create/poll sequence rather than being answered. (60s is this run's harness budget, a per-run value; the check's own waits are far larger and every poll probes before sleeping, so a cluster that settled would be seen on the first probe.)
Why:      a caller cannot distinguish a validation refusal from an unreachable service. An Auto Mode create with a bad node role must be refused immediately and must not leave a half-created cluster; instead the client gets no status, no error code and no message, so retry/backoff logic never fires and the caller's session is consumed by a single create.
Fix:      the CreateCluster handler and its validation in the eks crate — validate computeConfig.nodeRoleArn against IAM before accepting, answer 400 InvalidParameterException "Provided NodeRole does not exist" and persist nothing on that path — and the cluster-activation state machine behind it, so an accepted Auto Mode create answers CREATING at once and settles without consuming a polling client's whole session.
Relation to what is already filed: 20261218T112734Z-ec2-eks-the-auto-mode-createcluster-flow-naming.md, 20261218T031108Z-ec2-eks-an-auto-mode-createcluster-naming-a-00e3cf.md, 20261218T015133Z-ec2-eks-an-auto-mode-createcluster-naming-a.md and 20261217T212524Z-ec2-eks-eks-auto-mode-cluster-whose-node-role-does.md all mention this scenario, but none carries a replay key that joins this failure (the report marks it neither ALREADY FILED nor OWNED), so it is re-filed here so the cause is not lost. Not a REOPENS: nothing is refused, nothing is answered at all.
Traces:   ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
Suite simparity-behavioral-aws-v1: 363/441 passed (82.3%). Service ec2__eks: 8/22 (36%) with 14 failures, of which this is the only one marked neither "ALREADY FILED" nor "OWNED by".

[mismatch] ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (Smithy + recorded behavior):
  - create_cluster(name=<control>, roleArn=<cluster role>, resourcesVpcConfig={subnetIds: 2 subnets in distinct AZs}, accessConfig={authenticationMode: API}, computeConfig={enabled: true, nodePools: [general-purpose], nodeRoleArn: <live role>}, kubernetesNetworkConfig={elasticLoadBalancing:{enabled:true}}, storageConfig={blockStorage:{enabled:true}}, bootstrapSelfManagedAddons=false) -> HTTP 200, cluster.status == "CREATING", cluster.computeConfig.nodeRoleArn == the requested role.
  - the same request with computeConfig.nodeRoleArn naming a role deleted from IAM -> HTTP 400 InvalidParameterException, Message exactly "Provided NodeRole does not exist".
  - describe_cluster(name=<refused name>) -> HTTP 404 ResourceNotFoundException, Message "No cluster found for name: <name>." where <name> is the refused cluster name from the request.

Actual (emulator):
  No response is graded at all: the client is killed at its 60s budget during the create/poll sequence. No HTTP status, no error code and no message for either arm.

Role names, cluster names and the "60s" budget are per-run values and are not part of the requirement; the fixed text of each message and the status/code pairing are.

## Steps to Reproduce
Boot the emulator from this checkout and point boto3 eks/iam/ec2 clients at it.
1. iam.create_role for an eks.amazonaws.com cluster role (AmazonEKSClusterPolicy) and two ec2.amazonaws.com node roles (AmazonEKSWorkerNodePolicy); delete one node role and confirm iam.get_role answers NoSuchEntity.
2. eks.create_cluster with the Auto Mode request above naming the LIVE node role; expect 200 with status CREATING and computeConfig.nodeRoleArn echoed.
3. Repeat the identical create under a new name naming the DELETED node role; expect 400 InvalidParameterException "Provided NodeRole does not exist".
4. eks.describe_cluster on that refused name; expect 404 ResourceNotFoundException "No cluster found for name: <name>."
Against the emulator the client never gets to step 3 — it is killed at its budget with nothing answered.
Replay: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.
