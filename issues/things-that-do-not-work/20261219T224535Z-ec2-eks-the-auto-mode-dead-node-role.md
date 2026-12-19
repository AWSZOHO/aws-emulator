Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: d1a844f83008eb0e659bedb46db4223a95e0a375

# ec2__eks: the Auto Mode dead-node-role refusal scenario reaches no verdict — the check is killed at its 60 s budget while the control CreateCluster is retried on InvalidParameterException

> _Note: this issue was identified against the code base at commit `d1a844f83008eb0e659bedb46db4223a95e0a375`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: an Auto Mode CreateCluster whose roles were just created in IAM is never accepted, so the dead-node-role refusal it guards is never reached.
AWS: recorded behavior only (the EKS model declares CreateCluster's errors but not this wording). A CreateCluster with computeConfig {enabled:true, nodePools:[general-purpose], nodeRoleArn:<live role>}, kubernetesNetworkConfig.elasticLoadBalancing.enabled=true, storageConfig.blockStorage.enabled=true and two subnets in different zones is accepted and answers cluster.status "CREATING" with computeConfig.nodeRoleArn echoed as the role ARN passed in; the identical request naming a nodeRoleArn IAM no longer holds is refused 400 InvalidParameterException with the message "Provided NodeRole does not exist" (fixed text, no request values), and DescribeCluster for that name then answers ResourceNotFoundException "No cluster found for name: <name>." where <name> is the refused cluster name from the request.
Emulator: neither assertion is graded. The replayed check is killed when its process outlives the 60 s budget ("the check timed out: its process outlived its 60s budget and was killed"). The only unbounded work in the check is the positive control: CreateCluster is retried up to 8 times, sleeping up to 20 s between attempts, and only on InvalidParameterException. Hypothesis: the emulator keeps answering InvalidParameterException for the valid Auto Mode create — most likely its node/cluster role check does not see the roles IAM created moments earlier — so the retry ladder consumes the whole budget and the refusal case is never issued.
Why: a client cannot create an Auto Mode cluster at all on this emulator, and code that distinguishes "node role missing" from an accepted create (the whole negative contract, including the follow-up ResourceNotFoundException read) can never be exercised.
Fix: the eks CreateCluster handler and its role/computeConfig validation (and whatever makes a just-created IAM role invisible to it); no response is produced to grade, so the fix must first make the control create answer CREATING.
Traces: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected. Related open issue 20261219T061229Z-ec2-eks-an-auto-mode-createcluster-scenario-never.md reports the same symptom class for another Auto Mode scenario but does not carry this check's replay key, so this check is not covered by it.

## Evidence
Check ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
  expected (from the recording): control CreateCluster -> cluster.status 'CREATING' with computeConfig.nodeRoleArn == the live node role; then CreateCluster with the deleted node role -> ('InvalidParameterException', 'Provided NodeRole does not exist'); then DescribeCluster(name) -> ResourceNotFoundException 'No cluster found for name: <name>.'
  actual: no response graded at all — "Error: the check timed out: its process outlived its 60s budget and was killed".
  The check's only budget-consuming loop is `for attempt in range(8): try: eks.create_cluster(...) except ClientError: if code != 'InvalidParameterException' or attempt == 7: raise; time.sleep(min(2**attempt, 20))`, i.e. the control create was still being answered InvalidParameterException when the budget ran out.

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite (run_behavioral_suite); the check ec2__eks.auto-mode-node-role-that-does-not-exist-rejected is killed at 60 s.
2. By hand: create an IAM role trusting eks.amazonaws.com with AmazonEKSClusterPolicy and a role trusting ec2.amazonaws.com with AmazonEKSWorkerNodePolicy; immediately call EKS CreateCluster with name=<unique>, roleArn=<cluster role>, resourcesVpcConfig.subnetIds=[two subnets in two zones], accessConfig.authenticationMode=API, computeConfig={enabled:true, nodePools:[general-purpose], nodeRoleArn:<node role>}, kubernetesNetworkConfig.elasticLoadBalancing.enabled=true, storageConfig.blockStorage.enabled=true, bootstrapSelfManagedAddons=false.
3. AWS accepts it (status CREATING). Observe the emulator's answer: the replay shows it is not accepted (the check keeps retrying on InvalidParameterException until it is killed).
4. Then repeat the same request with a nodeRoleArn whose IAM role has been deleted and expect 400 InvalidParameterException "Provided NodeRole does not exist" plus a subsequent ResourceNotFoundException "No cluster found for name: <name>." from DescribeCluster.
