Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: ce106bb55456b0c72a5a64790e412387dd156bf3

# ec2__eks: the Auto Mode CreateCluster flow naming a nonexistent node role reaches no verdict — the create-and-wait prefix consumes the whole client session and the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `ce106bb55456b0c72a5a64790e412387dd156bf3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: an Auto Mode CreateCluster pair (a positive control with a live node role, then the identical request naming a node role IAM no longer holds) never produces either answer — the check's process is killed at its 60 s budget before the refusal arm is ever reached.

AWS: Smithy (service-com-amazonaws-eks-awswesleyfrontend) models CreateCluster as POST /clusters, 200, with `computeConfig` (ComputeConfigRequest, carrying `nodeRoleArn`) and InvalidParameterException (400) among its errors. On AWS the two arms answer promptly and synchronously: the create whose computeConfig.nodeRoleArn names a role that exists is accepted, returns cluster.status `CREATING` and echoes computeConfig.nodeRoleArn exactly as sent; the identical create whose nodeRoleArn names a role IAM does not hold is refused at request time with HTTP 400, error code `InvalidParameterException` and the message `Provided NodeRole does not exist` (that sentence is entirely fixed text — it interpolates nothing from the request), and leaves no cluster, so a following DescribeCluster answers `ResourceNotFoundException` with the message `No cluster found for name: <name>.` (fixed text `No cluster found for name: ` plus the requested cluster name from the request and the trailing period).
Emulator: neither arm is observed. The replay reports `the check timed out: its process outlived its 60s budget and was killed`. The control CreateCluster/describe prefix does not settle inside a client session (the check retries the control create on InvalidParameterException with exponential backoff and polls DescribeCluster), so the emulator never gets as far as being asked the dead-node-role request, and the InvalidParameterException/`Provided NodeRole does not exist` refusal and the no-cluster-left read are never exercised.
Why: a client doing Auto Mode capacity provisioning cannot complete a create-then-verify cycle at all: an accepted create never becomes observable within a session, and a request naming a deleted node role is never refused, so a caller cannot distinguish a typo'd/garbage-collected node role from a slow provision, and may conclude a cluster was created with a role that does not exist.
Fix: the EKS CreateCluster handler's Auto Mode path — its validation of computeConfig.nodeRoleArn against IAM (which must refuse synchronously with InvalidParameterException / `Provided NodeRole does not exist` and persist nothing) and the cluster-activation state machine behind DescribeCluster whose latency consumes the caller's whole session.
Traces: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

Note on existing issues: several open issues describe a similar auto-mode timeout (most recently 20261222T002908Z-ec2-eks-the-auto-mode-createcluster-negative-positive.md, 20261221T090158Z-ec2-eks-the-auto-mode-createcluster-refusal-for.md, 20261220T144821Z-ec2-eks-the-auto-mode-createcluster-prefix-never.md). The replay report does not mark this check ALREADY FILED or OWNED by any of them, so it is filed here and those issues are named for the fixer's benefit.

## Evidence
Expected (AWS): (1) CreateCluster with computeConfig {enabled:true, nodePools:["general-purpose"], nodeRoleArn:<live role>} returns 200 with cluster.status == "CREATING" and cluster.computeConfig.nodeRoleArn == the role sent; (2) the identical request with nodeRoleArn naming a deleted role returns HTTP 400, Error.Code "InvalidParameterException", Error.Message "Provided NodeRole does not exist"; (3) DescribeCluster(name=<refused name>) then returns ResourceNotFoundException with Message "No cluster found for name: <name>.".

Actual (emulator): no response is ever compared — the replay reports for ec2__eks.auto-mode-node-role-that-does-not-exist-rejected:
  `Error: the check timed out: its process outlived its 60s budget and was killed`
The control create/describe prefix never settles, so the dead-node-role refusal arm is never issued and none of the three expectations above is observed.

## Steps to Reproduce
1. Build and boot the emulator and replay the behavioral suite.
2. Replay ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.
3. By hand: create an eks.amazonaws.com cluster role and two ec2.amazonaws.com node roles (AmazonEKSWorkerNodePolicy); delete one node role and confirm IAM GetRole answers NoSuchEntity.
4. Call CreateCluster with accessConfig.authenticationMode=API, two subnets in distinct zones, and computeConfig {enabled:true, nodePools:["general-purpose"], nodeRoleArn:<live role>}; observe how long it takes to return CREATING and for DescribeCluster to settle.
5. Call the identical CreateCluster naming the deleted node role; expect HTTP 400 InvalidParameterException "Provided NodeRole does not exist" and then DescribeCluster answering "No cluster found for name: <name>.".
