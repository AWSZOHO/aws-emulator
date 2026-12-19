Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 7c08729e3dca9dde43489c6d64b6509d8ab77f7e

# ec2__eks: the Auto Mode CreateCluster flow naming a node role IAM no longer holds reaches no verdict — the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `7c08729e3dca9dde43489c6d64b6509d8ab77f7e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: the EKS Auto Mode scenario that grades CreateCluster's acceptance of a well-formed Auto Mode request and its refusal of a request naming a deleted node role never produces a graded response at all — the check process outlives the suite's 60 s budget and is killed before either arm is evaluated. The suite report lists this check under '### ec2__eks' and marks it neither ALREADY FILED nor OWNED, so no open issue's replay key carries it.

Relation to what is already filed: a run of still-open issues describes this same scenario (for example 20261217T212524Z-ec2-eks-eks-auto-mode-cluster-whose-node-role-does.md, 20261218T112734Z-ec2-eks-the-auto-mode-createcluster-flow-naming.md, 20261219T002659Z-ec2-eks-the-auto-mode-createcluster-flow-naming-5456d4.md and 20261219T061229Z-ec2-eks-an-auto-mode-createcluster-scenario-never.md), and 20261217T141759Z-ec2-eks-the-eks-cluster-activation-prefix-consumes.md names the cluster-activation prefix as the cost. None of them carries this replay's key — a timeout produces none — so the report does not mark the check owned and it is filed here rather than left unrun; a fixer should close it together with those. The neighbouring open issue 20261217T004949Z-ec2-eks-createcluster-accepts-five-invalid-vpc-tag.md is a different cause (CreateCluster accepting invalid VPC/tag inputs). This is not a REOPENS: the emulator refuses nothing here that a fixed issue claimed to fix — it simply never gets the flow finished inside a client session.

AWS: Smithy (services/service-com-amazonaws-eks-awswesleyfrontend/smithy-model) models CreateCluster POST /clusters with required name/roleArn/resourcesVpcConfig plus the Auto Mode members computeConfig (ComputeConfigRequest), kubernetesNetworkConfig (KubernetesNetworkConfigRequest), storageConfig (StorageConfigRequest) and accessConfig (CreateAccessConfigRequest); its modeled client errors include InvalidParameterException (HTTP 400). On AWS, CreateCluster with accessConfig.authenticationMode=API, computeConfig={enabled:true, nodePools:["general-purpose"], nodeRoleArn:<a role IAM holds>}, kubernetesNetworkConfig.elasticLoadBalancing.enabled=true, storageConfig.blockStorage.enabled=true and two subnets in distinct zones is ACCEPTED promptly and answers cluster.status 'CREATING' with computeConfig.nodeRoleArn echoing the ARN given. The identical request whose computeConfig.nodeRoleArn names a role IAM no longer holds is refused 400 InvalidParameterException with the message "Provided NodeRole does not exist" — that whole sentence is fixed text with no variable part — and leaves no cluster, so DescribeCluster on that name then answers ResourceNotFoundException "No cluster found for name: <name>." where <name> is the request's cluster name (the role names, cluster names and subnet ids in any one run are per-run values, not part of the requirement).

Emulator: no response for either create is recorded. The replay verdict is 'Error: the check timed out: its process outlived its 60s budget and was killed'. Neither the acceptance nor the refusal is graded. Hypothesis (neither the model nor the recording states where the time goes): the only unbounded work inside the budget is the control create's acceptance retry — the flow calls CreateCluster up to 8 times, retrying ONLY on InvalidParameterException and sleeping min(2**attempt, 20) s between attempts (1+2+4+8+16+20+20 = 71 s, already past 60 s), so a control create the emulator refuses with InvalidParameterException, or an Auto Mode create whose acceptance is gated behind a long cluster-activation prefix, consumes the whole session before the request under test is ever sent.

Why: a client cannot create an EKS Auto Mode cluster against the emulator, and cannot learn that a dangling computeConfig.nodeRoleArn is refused. Because the call neither answers nor fails, the client's own retry and timeout logic never fires; nothing distinguishes 'the node role is missing' from 'Auto Mode is unsupported', and any provisioning pipeline that waits on the create hangs until its own budget ends.

Fix: CreateCluster's handler and its validation in the EKS service — the Auto Mode members (computeConfig with nodeRoleArn/nodePools, kubernetesNetworkConfig.elasticLoadBalancing, storageConfig.blockStorage) must be accepted and echoed back on a cluster that starts CREATING without a multi-minute prefix before the call answers, and InvalidParameterException "Provided NodeRole does not exist" must be raised for a computeConfig.nodeRoleArn IAM holds no role for, leaving no cluster behind.

Traces: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
[mismatch] ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Actual (emulator): 'Error: the check timed out: its process outlived its 60s budget and was killed' — no status code, no error code and no message is produced for either CreateCluster, because the flow is cut off inside its retry/poll rather than answering.
Expected (AWS), in order: iam:GetRole on the deleted node role answers NoSuchEntity; CreateCluster with the live node role is accepted and answers cluster.status == 'CREATING' with computeConfig.nodeRoleArn == the ARN supplied; the identical request naming the deleted node role answers HTTP 400 InvalidParameterException with Message exactly "Provided NodeRole does not exist" (all fixed text); DescribeCluster on the refused cluster name answers ResourceNotFoundException "No cluster found for name: <name>." where <name> is the request's cluster name.
The budget arithmetic the flow dies in: up to 8 CreateCluster attempts, retried only on InvalidParameterException with sleeps of min(2**attempt, 20) s — 71 s of sleeping alone against a 60 s budget.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite; observe ec2__eks.auto-mode-node-role-that-does-not-exist-rejected is killed at its 60 s budget with no assertion graded.
2. By hand: create an EKS cluster role (trusts eks.amazonaws.com, AmazonEKSClusterPolicy) and two node roles (trust ec2.amazonaws.com, AmazonEKSWorkerNodePolicy); delete one node role and confirm iam:GetRole answers NoSuchEntity for it.
3. Call eks:CreateCluster with roleArn=<cluster role>, resourcesVpcConfig.subnetIds=<two subnets in distinct AZs>, accessConfig.authenticationMode=API, computeConfig={enabled:true, nodePools:["general-purpose"], nodeRoleArn:<live node role>}, kubernetesNetworkConfig.elasticLoadBalancing.enabled=true, storageConfig.blockStorage.enabled=true, bootstrapSelfManagedAddons=false. Time the call: it must be accepted promptly with status CREATING and the node role echoed back.
4. Repeat the identical call naming the DELETED node role and observe the response: expect HTTP 400 InvalidParameterException "Provided NodeRole does not exist".
5. DescribeCluster on the refused name and expect ResourceNotFoundException "No cluster found for name: <name>."
6. Re-replay ec2__eks.auto-mode-node-role-that-does-not-exist-rejected to confirm the fix.
