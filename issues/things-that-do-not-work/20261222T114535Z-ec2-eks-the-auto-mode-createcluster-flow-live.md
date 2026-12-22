Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: f77849ea209804cc5b2a37ef2dfa353a8fa1b725

# ec2__eks: the Auto Mode CreateCluster flow (live node role control arm + nonexistent nodeRoleArn refusal) reaches no verdict — the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `f77849ea209804cc5b2a37ef2dfa353a8fa1b725`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: the EKS Auto Mode CreateCluster flow never reaches any verdict — the check's process outlives its 60 s budget and is killed, so neither the accepted control create nor the nonexistent-nodeRoleArn refusal is ever observed. Failing check: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

AWS: Smithy (services/service-com-amazonaws-eks-awswesleyfrontend/smithy-model/com-amazonaws-eks-awswesleyfrontend.json) models CreateCluster as POST /clusters with required name (ClusterName, @length 1-100, pattern ^[0-9A-Za-z][A-Za-z0-9\-_]*$), roleArn and resourcesVpcConfig, plus the Auto Mode members computeConfig (ComputeConfigRequest{enabled, nodePools, nodeRoleArn}), kubernetesNetworkConfig and storageConfig; its modeled client errors are ClientException (400), InvalidParameterException (400), ResourceInUseException (409), ResourceLimitExceededException (400) and UnsupportedAvailabilityZoneException (400), and DescribeCluster carries ResourceNotFoundException (404). Beyond the shapes this is recorded behavior only: an Auto Mode create whose computeConfig.nodeRoleArn names an IAM role that does not exist is refused synchronously with HTTP 400 InvalidParameterException and the fixed message "Provided NodeRole does not exist" (no variable part), and leaves no cluster behind — a following DescribeCluster on that name answers ResourceNotFoundException whose message is the fixed text "No cluster found for name: " followed by the requested cluster name and a period (the name is the only variable part, taken from the request). The identical create naming a live node role is accepted immediately, returning cluster.status "CREATING" with computeConfig.nodeRoleArn echoed back unchanged.

Emulator: none of that is ever observed. The replay reports only `the check timed out: its process outlived its 60s budget and was killed`. The flow — create the roles, delete one, run the control create (which the check retries up to 8 times with backoff while it answers InvalidParameterException), then issue the dead-node-role create and read back DescribeCluster, then delete the clusters and poll until they are gone — never completes inside one client session: either the control CreateCluster is not accepted and the retry/backoff ladder consumes the session, or the cluster's CREATING→ACTIVE/delete-to-gone transitions never settle in bounded time. No status code, error code or message is ever compared.

Why: a client that provisions an Auto Mode cluster gets neither the synchronous refusal AWS gives for a node role IAM does not hold (so a typo'd or deleted nodeRoleArn is silently accepted as far as the client can tell), nor a cluster that reaches a readable terminal state within a session; a create-then-describe-then-delete script written against AWS hangs instead of finishing, and no refusal path can be exercised at all.

Fix: the EKS CreateCluster handler and its Auto Mode validation — computeConfig.nodeRoleArn must be resolved against IAM state at request time and refused with 400 InvalidParameterException/"Provided NodeRole does not exist" before any cluster record is written — plus the cluster state machine (CREATING→ACTIVE and DELETING→gone) whose activation/teardown latency consumes the caller's whole session.

Note on existing issues: many open issues describe this same flow (for example 20261222T071930Z-ec2-eks-an-eks-auto-mode-createcluster-never.md, 20261222T032137Z-ec2-eks-the-auto-mode-createcluster-flow-naming-ba5df5.md, 20261222T002908Z-ec2-eks-the-auto-mode-createcluster-negative-positive.md and 20261217T141759Z-ec2-eks-the-eks-cluster-activation-prefix-consumes.md), but the replay report marks this check neither ALREADY FILED nor OWNED by any of them, so it is filed here and they are named for the fixer.

Traces: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
Expected (AWS): CreateCluster with computeConfig={enabled:true, nodePools:["general-purpose"], nodeRoleArn:<live role>} is accepted and answers cluster.status == "CREATING" with computeConfig.nodeRoleArn echoed; the identical request naming a role IAM no longer holds is refused with HTTP 400, Error.Code "InvalidParameterException" and Error.Message "Provided NodeRole does not exist"; DescribeCluster on the refused name then answers ResourceNotFoundException with message "No cluster found for name: <name>." (fixed text plus the requested name).

Actual (emulator): no response is ever compared. The replay reports for ec2__eks.auto-mode-node-role-that-does-not-exist-rejected:
  `Error: the check timed out: its process outlived its 60s budget and was killed`
The control create's acceptance, the refusal's code/message and the post-refusal DescribeCluster are all unobserved.

## Steps to Reproduce
1. Build and boot the emulator and replay the behavioral suite.
2. Replay ec2__eks.auto-mode-node-role-that-does-not-exist-rejected — it is killed at the 60 s budget with no verdict.
3. By hand: create an eks.amazonaws.com cluster role and two ec2.amazonaws.com node roles, then delete one node role and confirm IAM GetRole answers NoSuchEntity for it.
4. Call CreateCluster with accessConfig.authenticationMode=API, resourcesVpcConfig.subnetIds in two zones, computeConfig={enabled:true,nodePools:["general-purpose"],nodeRoleArn:<live role>}, kubernetesNetworkConfig.elasticLoadBalancing.enabled=true, storageConfig.blockStorage.enabled=true, bootstrapSelfManagedAddons=false; it must be accepted at once with status CREATING.
5. Repeat the identical call with nodeRoleArn = the deleted role and record the HTTP status, error code and message; then DescribeCluster on that name and record the ResourceNotFoundException message.
6. DeleteCluster both names and poll DescribeCluster until it answers ResourceNotFoundException; the whole sequence must finish inside one client session.
