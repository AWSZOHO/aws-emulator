Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 4c8bd76a8aae71cb9993e997b70c7f7eb3b90815

# ec2__eks: an EKS Auto Mode CreateCluster never settles — the control create with a live node role is not accepted and the dead-node-role refusal InvalidParameterException "Provided NodeRole does not exist" is never answered

> _Note: this issue was identified against the code base at commit `4c8bd76a8aae71cb9993e997b70c7f7eb3b90815`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: an Auto Mode EKS CreateCluster never completes, so neither the accepted control create nor the documented refusal for a node role IAM no longer holds can be observed.

AWS: Smithy (com.amazonaws.eks) CreateCluster POST /clusters takes computeConfig (ComputeConfigRequest, carrying enabled/nodePools/nodeRoleArn), kubernetesNetworkConfig, storageConfig and accessConfig, and models InvalidParameterException (client, HTTP 400) among its errors. An Auto Mode create whose computeConfig.nodeRoleArn names a live IAM role is accepted and returns a cluster with status `CREATING` and computeConfig.nodeRoleArn echoing the requested role ARN. The identical create whose computeConfig.nodeRoleArn names a role that IAM no longer holds is refused with HTTP 400 InvalidParameterException and the message `Provided NodeRole does not exist` (fixed text, no variable part), and leaves no cluster: DescribeCluster for that name answers `No cluster found for name: <name>.` (fixed text with the requested cluster name substituted).
Emulator: the check's process outlived its 60 s budget and was killed before reaching any assertion — "Error: the check timed out: its process outlived its 60s budget and was killed". The check's control create is wrapped in a bounded retry that re-issues CreateCluster only on InvalidParameterException, sleeping 1, 2, 4, 8, 16, 20, 20 s between attempts. Hypothesis: the emulator refuses the Auto Mode control create with InvalidParameterException even though its node role exists, so the retry ladder alone consumes more than the 60 s budget and the refusal assertion is never reached.
Why: a client cannot create an Auto Mode cluster at all — a valid request is refused (or never answers) — and a client that keys on the documented "Provided NodeRole does not exist" refusal to tell a missing node role apart from any other bad parameter gets no answer to key on.
Fix: the CreateCluster handler's computeConfig/Auto Mode validation and its state — a computeConfig.nodeRoleArn that IAM holds must be accepted (status CREATING, nodeRoleArn echoed) and only an absent node role may raise InvalidParameterException with that exact message, with DescribeCluster then answering "No cluster found for name: <name>.".
Traces: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected

## Evidence
ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
  expected (control create, live node role): 200 with cluster.status == "CREATING" and cluster.computeConfig.nodeRoleArn == the requested role ARN
  expected (dead node role): HTTP 400 InvalidParameterException, message "Provided NodeRole does not exist", and DescribeCluster for the refused name answering "No cluster found for name: <name>."
  actual: Error: the check timed out: its process outlived its 60s budget and was killed — no assertion reached. The only call that can consume the budget is the control CreateCluster, which the check retries 8 times (sleeping 1,2,4,8,16,20,20 s) and only on InvalidParameterException.

## Steps to Reproduce
1. Create an IAM role trusted by eks.amazonaws.com with AmazonEKSClusterPolicy and two roles trusted by ec2.amazonaws.com with AmazonEKSWorkerNodePolicy; delete one of the latter so IAM GetRole answers NoSuchEntity for it.
2. Call eks CreateCluster with resourcesVpcConfig.subnetIds in two zones, accessConfig.authenticationMode=API, computeConfig={enabled:true, nodePools:["general-purpose"], nodeRoleArn:<live node role>}, kubernetesNetworkConfig.elasticLoadBalancing.enabled=true, storageConfig.blockStorage.enabled=true, bootstrapSelfManagedAddons=false. Expect 200 with status CREATING and nodeRoleArn echoed.
3. Repeat the identical call with computeConfig.nodeRoleArn = the deleted role's ARN. Expect HTTP 400 InvalidParameterException "Provided NodeRole does not exist".
4. DescribeCluster for the refused name. Expect "No cluster found for name: <name>."
Replay check: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
