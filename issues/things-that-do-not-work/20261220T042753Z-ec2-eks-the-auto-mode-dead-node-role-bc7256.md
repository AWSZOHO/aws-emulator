Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 97dbb9bd680219eadd80c588fe257142a9942a98

# ec2__eks: the Auto Mode dead-node-role refusal scenario reaches no verdict — the check is killed at its 60 s budget while the control CreateCluster is still being retried on InvalidParameterException

> _Note: this issue was identified against the code base at commit `97dbb9bd680219eadd80c588fe257142a9942a98`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: an Auto Mode CreateCluster whose IAM roles were just created is never accepted, so the dead-node-role refusal it guards is never reached.
Failing check: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected, listed under '### ec2__eks' and marked neither 'ALREADY FILED' nor 'OWNED by' in the suite report.
AWS:      recorded behavior only (the EKS model declares CreateCluster's errors but not this wording). A CreateCluster carrying computeConfig {enabled:true, nodePools:['general-purpose'], nodeRoleArn:<a live role trusting ec2.amazonaws.com with AmazonEKSWorkerNodePolicy>}, roleArn=<a live role trusting eks.amazonaws.com with AmazonEKSClusterPolicy>, resourcesVpcConfig.subnetIds = two subnets in two zones, accessConfig.authenticationMode='API', kubernetesNetworkConfig.elasticLoadBalancing.enabled=true, storageConfig.blockStorage.enabled=true and bootstrapSelfManagedAddons=false is ACCEPTED and answers cluster.status 'CREATING' with computeConfig.nodeRoleArn echoed as the ARN passed in. The identical request naming a nodeRoleArn IAM no longer holds is refused HTTP 400 InvalidParameterException with the message "Provided NodeRole does not exist" — entirely fixed text, no request values — and DescribeCluster for that name then answers ResourceNotFoundException "No cluster found for name: <name>.", where <name> is the refused cluster name from the request and the rest is fixed text.
Emulator: neither assertion is graded. The replayed check is killed when its process outlives the 60 s budget — "Error: the check timed out: its process outlived its 60s budget and was killed". The only unbounded work in the check is the positive control, which retries CreateCluster up to 8 times sleeping up to 20 s between attempts and ONLY on InvalidParameterException. Hypothesis: the emulator keeps answering InvalidParameterException for the valid Auto Mode create — most plausibly its cluster/node-role check does not see the IAM roles created moments earlier — so the retry ladder consumes the whole budget and the refusal case is never issued.
Why:      a client cannot create an Auto Mode cluster at all against this emulator, and the whole negative contract — distinguishing 'the node role does not exist' from an accepted create, and the follow-up ResourceNotFoundException read-back proving the refused create left no cluster — can never be exercised. A client that polls a create it believes is in flight burns its session with no verdict.
Fix:      the eks CreateCluster handler and its roleArn/computeConfig.nodeRoleArn validation (and whatever makes a just-created IAM role invisible to it); no response is produced to grade, so the fix must first make the control create answer status 'CREATING' with the node role echoed, then make the dead-role request answer InvalidParameterException with AWS's sentence and leave no cluster behind. Open issue 20261219T224535Z-ec2-eks-the-auto-mode-dead-node-role.md already describes this same cause and lists this check in its Issue-Trace-Ids, but the suite report does not mark the check OWNED (that issue carries no replay key for it), so it is re-filed here rather than dropped; closing that issue closes this one. Open issue 20261219T061229Z-ec2-eks-an-auto-mode-createcluster-scenario-never.md reports the same symptom class for a different Auto Mode scenario and does not carry this check's replay key either.
Traces:   ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

## Evidence
Suite simparity-behavioral-aws-v1: 2235/3271 passed (68.3%); service ec2__eks 8/22 with 14 failures, of which this is the only one marked neither 'ALREADY FILED' nor 'OWNED by'.

[mismatch] ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
  Error: the check timed out: its process outlived its 60s budget and was killed
  Expected (from the recording): control CreateCluster -> cluster.status 'CREATING' with computeConfig.nodeRoleArn == the live node role ARN; then CreateCluster with the deleted node role -> ('InvalidParameterException', 'Provided NodeRole does not exist'); then DescribeCluster(<refused name>) -> ResourceNotFoundException 'No cluster found for name: <refused name>.'
  Actual (emulator): nothing graded at all — no response was reached.
  The check's only budget-consuming loop is: for attempt in range(8): try: eks.create_cluster(**request) except ClientError as exc: if exc code != 'InvalidParameterException' or attempt == 7: raise; time.sleep(min(2**attempt, 20)) — i.e. the control create was still being answered InvalidParameterException when the budget ran out (1+2+4+8+16+20+20 s of sleeps alone exceeds the 60 s process budget).

## Steps to Reproduce
1. Build and boot the emulator from this checkout, then replay the behavioral suite; ec2__eks.auto-mode-node-role-that-does-not-exist-rejected is killed at its 60 s budget.
2. By hand: create an IAM role trusting eks.amazonaws.com with AmazonEKSClusterPolicy attached, and a role trusting ec2.amazonaws.com with AmazonEKSWorkerNodePolicy attached. Immediately call EKS CreateCluster with name=<unique>, roleArn=<cluster role>, resourcesVpcConfig.subnetIds=[two subnets in two different zones], accessConfig.authenticationMode='API', computeConfig={enabled:true, nodePools:['general-purpose'], nodeRoleArn:<node role>}, kubernetesNetworkConfig.elasticLoadBalancing.enabled=true, storageConfig.blockStorage.enabled=true, bootstrapSelfManagedAddons=false.
3. AWS accepts it and answers cluster.status 'CREATING' with computeConfig.nodeRoleArn echoed. Observe the emulator's answer: per the replay it is not accepted (the check keeps retrying on InvalidParameterException until it is killed). Record the exact code and message it returns.
4. Create a third node role, delete it, confirm iam.get_role answers NoSuchEntity, then repeat the same CreateCluster naming that deleted role: expect HTTP 400 InvalidParameterException "Provided NodeRole does not exist".
5. Then call DescribeCluster on the refused cluster name: expect ResourceNotFoundException "No cluster found for name: <name>."
6. Re-replay ec2__eks.auto-mode-node-role-that-does-not-exist-rejected to confirm the fix.
