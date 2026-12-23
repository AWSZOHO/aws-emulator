Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 36778dbba30cfce6841bbf5af1a07c74c5567ac9

# ec2__eks: the Auto Mode dead-node-role refusal scenario still reaches no verdict — the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `36778dbba30cfce6841bbf5af1a07c74c5567ac9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
One root cause, grounded in one failing behavioural check listed under `### ec2__eks`.

Cause 1 of 1: the EKS Auto Mode CreateCluster flow whose nodeRoleArn names a role that does not exist never settles, so the refusal it is supposed to produce is never observed.

AWS: Smithy (eks) — `CreateCluster` declares `InvalidParameterException`, `ResourceLimitExceededException`, `ResourceInUseException`, `ClientException`, `ServerException`, `ServiceUnavailableException` and `UnsupportedAvailabilityZoneException`. An Auto Mode cluster whose `computeConfig.nodeRoleArn` names a nonexistent IAM role is refused promptly with `InvalidParameterException` (HTTP 400); the control cluster in the same flow, built with a real node role, reaches ACTIVE. Every call in the flow is one AWS answers inside the budget — recorded behavior shows the whole scenario completing.

Emulator: the check reaches no assertion at all — `the check timed out: its process outlived its 60s budget and was killed`. Nothing in the flow produced a refusal, an acceptance or a terminal cluster status, so no status, error code or message can even be quoted: the scenario stalls, most plausibly on a poll for the control cluster's status (Hypothesis: a CreateCluster whose cluster never leaves CREATING, or a VPC/subnet precondition call that never returns).

Why: a client creating an Auto Mode cluster with a bad node role gets neither the `InvalidParameterException` that tells it which role is wrong nor a usable cluster — it blocks. The entire Auto Mode node-role validation contract is unobservable against this emulator, so no client can rely on it.

Fix: whichever handler in the EKS Auto Mode CreateCluster path does not settle — identify it from the hang (the cluster status transition out of CREATING, or the node-role resolution itself) and make it answer or refuse within a bounded time.

Traces: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.

Related open issues that do NOT cover this check (named so a fixer does not close them twice): 20261219T224535Z-ec2-eks-the-auto-mode-dead-node-role.md, 20261220T042753Z-ec2-eks-the-auto-mode-dead-node-role-bc7256.md and 20261219T061229Z-ec2-eks-an-auto-mode-createcluster-scenario-never.md describe the same family of stalls, but the suite does not report this check as owned by any of them, so it is still outstanding.

## Evidence
Check ec2__eks.auto-mode-node-role-that-does-not-exist-rejected:

Expected (real AWS): the Auto Mode CreateCluster whose computeConfig.nodeRoleArn names a nonexistent role is refused with InvalidParameterException (HTTP 400), while the control CreateCluster with a real node role reaches an ACTIVE cluster — both inside the replay budget.

Actual (emulator):
  Error: the check timed out: its process outlived its 60s budget and was killed

No HTTP status, error code or message was produced by the flow: the check never reached an assertion, so the refusal was never graded and the control cluster never settled.

## Steps to Reproduce
1. Create a VPC with the subnets EKS requires (two availability zones) and the cluster/node IAM roles.
2. eks CreateCluster(name=<c1>, roleArn=<cluster role>, resourcesVpcConfig={subnetIds:[...]}, computeConfig={enabled:true, nodeRoleArn:<arn of a role that does not exist>}, kubernetesNetworkConfig/storageConfig as required for Auto Mode) — expect InvalidParameterException (HTTP 400) promptly.
3. eks CreateCluster(name=<c2>, ... computeConfig.nodeRoleArn=<a real node role>) and poll DescribeCluster until status ACTIVE.
4. Observe that the flow never completes: the process is killed at the 60 s budget with no refusal and no terminal cluster status.
