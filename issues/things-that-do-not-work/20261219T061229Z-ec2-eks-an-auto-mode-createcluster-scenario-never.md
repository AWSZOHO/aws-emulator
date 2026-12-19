Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: f7a365e78d5192f8aaaaa0e3f8e7b048c0416c15

# ec2__eks: an Auto Mode CreateCluster scenario never completes — the check is killed at the 60 s budget, with the control create's InvalidParameterException retry loop the only work inside it

> _Note: this issue was identified against the code base at commit `f7a365e78d5192f8aaaaa0e3f8e7b048c0416c15`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: the EKS Auto Mode scenario that grades CreateCluster's refusal of a deleted node role reaches no verdict — the check process outlives the suite's 60 s budget and is killed before either assertion is graded. No open issue carries this check (the suite marked it neither ALREADY FILED nor OWNED); the neighbouring open issue 20261217T004949Z-ec2-eks-createcluster-accepts-five-invalid-vpc-tag.md covers CreateCluster accepting invalid VPC/tag inputs, a different cause, and does not list this check.

AWS: recorded behavior only for the control create's acceptance; the refusal it brackets is EKS's. CreateCluster with accessConfig.authenticationMode=API, computeConfig={enabled:true, nodePools:[general-purpose], nodeRoleArn:<live role>}, kubernetesNetworkConfig.elasticLoadBalancing.enabled=true, storageConfig.blockStorage.enabled=true and two subnets is ACCEPTED and answers cluster.status 'CREATING' with computeConfig.nodeRoleArn echoing the role given; the identical request naming a node role IAM no longer holds is refused with code `InvalidParameterException` and the message "Provided NodeRole does not exist" (fixed text, no variable part), and leaves no cluster — DescribeCluster on that name then answers ResourceNotFoundException "No cluster found for name: <name>." (the name is the request's value).

Emulator: "Error: the check timed out: its process outlived its 60s budget and was killed". Nothing about either create is recorded. Hypothesis: the only unbounded work inside the budget is the control create's acceptance retry — the check calls CreateCluster in a loop of up to 8 attempts, re-trying ONLY on `InvalidParameterException` and sleeping min(2**attempt, 20) s between attempts (1+2+4+8+16+20+20 = 71 s, already past the 60 s budget). A control create that the emulator refuses with InvalidParameterException — the Auto Mode members (computeConfig/nodeRoleArn, kubernetesNetworkConfig.elasticLoadBalancing, storageConfig.blockStorage) or the IAM role just created not resolving — consumes the whole budget in that loop and the check dies before it ever sends the request under test.

Why: a client cannot create an Auto Mode cluster, nor learn that a dangling node role is refused. If the valid request is answered InvalidParameterException, every Auto Mode caller is blocked and sees the refusal AWS reserves for genuinely bad input; because the refusal for a deleted node role is never reached, a client cannot distinguish "node role missing" from "Auto Mode unsupported" either.

Fix: CreateCluster's handler and its validation in the EKS service (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/create_cluster.rs) — the Auto Mode members must be accepted and echoed back on a cluster that starts CREATING, and `InvalidParameterException` with "Provided NodeRole does not exist" must be reserved for a computeConfig.nodeRoleArn that IAM holds no role for, leaving no cluster behind.

Traces: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
ec2__eks.auto-mode-node-role-that-does-not-exist-rejected [mismatch]
Actual: "Error: the check timed out: its process outlived its 60s budget and was killed" — no response recorded for either CreateCluster.
Expected, in order: iam:GetRole on the deleted node role answers NoSuchEntity; CreateCluster with the live node role is accepted and answers cluster.status == 'CREATING' with computeConfig.nodeRoleArn == the live role's ARN; the identical request with the deleted node role answers ("InvalidParameterException", "Provided NodeRole does not exist"); DescribeCluster on the refused name answers ResourceNotFoundException "No cluster found for name: <name>."
The retry loop the budget is spent in: up to 8 CreateCluster attempts, retrying only on InvalidParameterException with sleeps of min(2**attempt, 20) s — 71 s of sleeping before the 8th attempt, against a 60 s budget. (Role names, cluster names and subnet ids are per-run values.)

## Steps to Reproduce
Replay the behavioral suite and re-run ec2__eks.auto-mode-node-role-that-does-not-exist-rejected. Individually:
1. Create an EKS cluster role (trust eks.amazonaws.com, AmazonEKSClusterPolicy) and two node roles (trust ec2.amazonaws.com, AmazonEKSWorkerNodePolicy); delete one node role and confirm iam:GetRole answers NoSuchEntity.
2. Call eks:CreateCluster with roleArn=<cluster role>, resourcesVpcConfig.subnetIds=<two subnets in different zones>, accessConfig.authenticationMode=API, computeConfig={enabled:true, nodePools:["general-purpose"], nodeRoleArn:<live node role>}, kubernetesNetworkConfig.elasticLoadBalancing.enabled=true, storageConfig.blockStorage.enabled=true, bootstrapSelfManagedAddons=false. It must be accepted (status CREATING, nodeRoleArn echoed) — if it answers InvalidParameterException the caller burns its budget retrying, which is what kills this check.
3. Repeat the same call naming the DELETED node role: expect ("InvalidParameterException", "Provided NodeRole does not exist") and no cluster under that name.
