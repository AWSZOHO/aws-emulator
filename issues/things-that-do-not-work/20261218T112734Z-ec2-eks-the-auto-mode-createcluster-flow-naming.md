Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 25208730feb4a9edc212952d5e0098fe67f1a24d

# ec2__eks: the Auto Mode CreateCluster flow naming a node role IAM does not hold never answers — both arms reach no verdict inside a client session

> _Note: this issue was identified against the code base at commit `25208730feb4a9edc212952d5e0098fe67f1a24d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: an EKS Auto Mode CreateCluster flow produces no observable answer at all — neither the positive control nor the refusal arm reaches a verdict, and the check is killed at its process budget.
AWS: CreateCluster with computeConfig {enabled: true, nodePools: ['general-purpose'], nodeRoleArn: <role>}, kubernetesNetworkConfig.elasticLoadBalancing.enabled true and storageConfig.blockStorage.enabled true answers synchronously: the control create (live node role) returns cluster.status 'CREATING' and echoes computeConfig.nodeRoleArn as submitted, while the identical create naming a node role IAM no longer holds is refused with Error.Code 'InvalidParameterException' and the fixed message 'Provided NodeRole does not exist' (no variable part), leaving no cluster — DescribeCluster on that name then answers ResourceNotFoundException with 'No cluster found for name: ' + '<name>' + '.' (fixed text around the requested name). DeleteCluster subsequently makes DescribeCluster answer ResourceNotFoundException. Recorded behavior only for the latencies; the recording completes both arms in one session.
Emulator: the check is killed before either arm is asserted — the replay reports 'the check timed out: its process outlived its 60s budget and was killed'. No status, error code or message is produced for the Auto Mode create, so the refusal of a withdrawn nodeRoleArn and the absence-of-cluster effect are both unobservable. Hypothesis: the flow sits in one of its bounded retry/poll ladders — either the positive-control create keeps answering InvalidParameterException through its eight-attempt backoff (over 60s of sleeps), or the created cluster never leaves CREATING / never disappears after DeleteCluster, so the describe loop runs to its 1200s deadline.
Why: a client provisioning an Auto Mode cluster gets no answer it can act on: it cannot learn that its node role is gone (it should be told 'Provided NodeRole does not exist' immediately), and it cannot observe its cluster activating or being deleted, so provisioning tooling hangs instead of failing fast.
Fix: the EKS CreateCluster handler's Auto Mode validation (resolving computeConfig.nodeRoleArn against IAM and refusing InvalidParameterException when the role is absent) and the cluster state machine's activation/deletion settlement, so DescribeCluster converges within a client session. Related open issues report the same symptom and do NOT carry this check's replay key: 20261218T031108Z-ec2-eks-an-auto-mode-createcluster-naming-a-00e3cf.md, 20261218T015133Z-ec2-eks-an-auto-mode-createcluster-naming-a.md, 20261217T212524Z-ec2-eks-eks-auto-mode-cluster-whose-node-role-does.md, 20261217T141759Z-ec2-eks-the-eks-cluster-activation-prefix-consumes.md.
Traces: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
Check ec2__eks.auto-mode-node-role-that-does-not-exist-rejected:
  Error: the check timed out: its process outlived its 60s budget and was killed
Expected (from the check body): control create -> cluster.status == 'CREATING' and computeConfig.nodeRoleArn echoed; dead-node-role create -> ('InvalidParameterException', 'Provided NodeRole does not exist'); DescribeCluster on the refused name -> 'No cluster found for name: <name>.'
Actual: no response was recorded for any of these — the process was killed at its budget, so the emulator's status/code/message for the Auto Mode create are unknown and the whole auto-mode arm reaches no verdict.

## Steps to Reproduce
1. Create an EKS cluster role (trusts eks.amazonaws.com, AmazonEKSClusterPolicy) and two node roles (trust ec2.amazonaws.com, AmazonEKSWorkerNodePolicy); delete one node role and confirm IAM GetRole answers NoSuchEntity for it.
2. Call eks:CreateCluster with accessConfig.authenticationMode 'API', two AZ-distinct subnets, computeConfig {enabled: true, nodePools: ['general-purpose'], nodeRoleArn: <live node role>}, kubernetesNetworkConfig.elasticLoadBalancing.enabled true, storageConfig.blockStorage.enabled true, bootstrapSelfManagedAddons false. Expect a prompt 'CREATING' response.
3. Repeat the identical call with nodeRoleArn = the deleted role's ARN. Expect InvalidParameterException 'Provided NodeRole does not exist', and DescribeCluster on that name to answer 'No cluster found for name: <name>.'
4. Observe neither call completes within a client session: the flow outlives a 60s budget with no answer.
