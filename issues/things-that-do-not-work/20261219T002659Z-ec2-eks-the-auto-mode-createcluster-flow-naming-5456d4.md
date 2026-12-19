Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 13c6b13b154b7bb758a8888d1c844db07719aa0a

# ec2__eks: the Auto Mode CreateCluster flow naming a nonexistent node role reaches no verdict — the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `13c6b13b154b7bb758a8888d1c844db07719aa0a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
One cause.

Cause 1 of 1: neither arm of the Auto Mode node-role flow answers inside the check's session. Failing check id: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

AWS: Smithy (eks CreateCluster): input name/roleArn/resourcesVpcConfig required, plus computeConfig (ComputeConfigRequest, carrying nodeRoleArn), accessConfig, kubernetesNetworkConfig, storageConfig, bootstrapSelfManagedAddons, tags; output cluster (Cluster); modelled errors include InvalidParameterException (client, HTTP 400). An Auto Mode CreateCluster whose computeConfig.nodeRoleArn names a role IAM does not hold is refused with InvalidParameterException and the message "Provided NodeRole does not exist" (the whole sentence is fixed text — it names no id), and leaves no cluster: DescribeCluster(name) then answers ResourceNotFoundException with "No cluster found for name: <name>." (fixed text "No cluster found for name: " and a trailing ".", with the requested name from the request). The same request naming a live node role is accepted: the returned cluster reports status 'CREATING' and computeConfig.nodeRoleArn echoing the requested role ARN.

Emulator: the check reaches no assertion. The replay reports only "the check timed out: its process outlived its 60s budget and was killed" — neither the control create's status/nodeRoleArn, nor the refusal's (code, message), nor the DescribeCluster not-found sentence was captured.

Why: a client cannot learn that its node role is gone — it gets no InvalidParameterException and no accepted cluster either, so an Auto Mode bring-up neither succeeds nor fails and nothing downstream (node pools, Auto Mode compute) can be driven.

Hypothesis: the control CreateCluster with live roles is answered with InvalidParameterException, so the check's bounded retry of that refusal (8 attempts with exponential backoff, ~71 s in total) consumes the whole 60 s budget before the negative arm is ever sent; alternatively the create/describe calls do not answer promptly.

Fix: the eks CreateCluster handler and its computeConfig/nodeRoleArn validation (resolving the node role against IAM and refusing only a role that does not exist, with InvalidParameterException "Provided NodeRole does not exist"), plus the created cluster's state so a valid Auto Mode create answers status CREATING and a refused one leaves DescribeCluster answering ResourceNotFoundException "No cluster found for name: <name>.".

Related open issues (similar, but none carries this check's replay key, so none covers it): 20261218T200704Z-ec2-eks-an-auto-mode-createcluster-naming-a-fe8a90.md, 20261218T185735Z-ec2-eks-eks-auto-mode-createcluster-naming-a.md, 20261217T141759Z-ec2-eks-the-eks-cluster-activation-prefix-consumes.md.

Traces: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
Expected: CreateCluster(name, roleArn=<cluster role>, resourcesVpcConfig={subnetIds:[2 subnets]}, accessConfig={authenticationMode:API}, computeConfig={enabled:true, nodePools:[general-purpose], nodeRoleArn:<live role>}, kubernetesNetworkConfig={elasticLoadBalancing:{enabled:true}}, storageConfig={blockStorage:{enabled:true}}, bootstrapSelfManagedAddons=false) answers cluster.status 'CREATING' with computeConfig.nodeRoleArn echoed; the same request with a deleted node role answers HTTP 400 InvalidParameterException "Provided NodeRole does not exist"; DescribeCluster(that name) then answers ResourceNotFoundException "No cluster found for name: <name>.".
Actual: no response was captured — the suite reports '[mismatch] ec2__eks.auto-mode-node-role-that-does-not-exist-rejected / Error: the check timed out: its process outlived its 60s budget and was killed'.

## Steps to Reproduce
1. iam:CreateRole + AttachRolePolicy for a cluster role (AmazonEKSClusterPolicy) and two node roles (AmazonEKSWorkerNodePolicy); delete one node role and confirm GetRole answers NoSuchEntity.
2. eks:CreateCluster with the live node role in computeConfig (Auto Mode request above) — expect cluster.status 'CREATING' and computeConfig.nodeRoleArn echoed.
3. eks:CreateCluster with the identical request but the deleted node role — expect InvalidParameterException "Provided NodeRole does not exist".
4. eks:DescribeCluster(name of the refused create) — expect ResourceNotFoundException "No cluster found for name: <name>.".
Replay: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.
