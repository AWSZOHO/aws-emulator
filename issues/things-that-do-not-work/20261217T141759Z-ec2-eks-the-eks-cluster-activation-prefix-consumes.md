Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected ec2__eks.create-cluster-security-group-outside-subnet-vpc-rejected ec2__eks.nodegroup-launch-template-user-data-carries-eks-node-labels
Issue-Key: ec2__eks.create-cluster-security-group-outside-subnet-vpc-rejected|_poll#36|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s")
Issue-Key: ec2__eks.nodegroup-launch-template-user-data-carries-eks-node-labels|_wait_cluster#16|AssertionError|assert time.monotonic() < deadline, f"cluster still {status!r} at its deadline"
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 416aeee9c2d579319757d5262cc5b931365ecf91

# ec2__eks: the EKS cluster-activation prefix consumes a polling client's whole session, so three EC2+EKS flows reach no verdict (auto-mode node role, cross-VPC security group twin, launch-template node labels)

> _Note: this issue was identified against the code base at commit `416aeee9c2d579319757d5262cc5b931365ecf91`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
ONE net-new root cause in the eks emulator (crate services/service-com-amazonaws-eks-awswesleyfrontend), reached through three EC2+EKS flows. None of the three failing checks is marked "ALREADY FILED" or "OWNED by" in the suite report.

Cause 1 of 1: the CreateCluster-to-ACTIVE prefix consumes the whole wall clock a client has, so every assertion that lives AFTER a cluster becomes ACTIVE is never reached.
Failing checks: ec2__eks.auto-mode-node-role-that-does-not-exist-rejected, ec2__eks.create-cluster-security-group-outside-subnet-vpc-rejected, ec2__eks.nodegroup-launch-template-user-data-carries-eks-node-labels.

AWS:      Smithy (com.amazonaws.eks#AWSWesleyFrontend): CreateCluster (POST /clusters, 200) answers with a Cluster in status CREATING, and the control plane walks to ACTIVE on its own, observable through DescribeCluster (GET /clusters/{name}, 200) with no further prompting. CreateCluster refuses a roleArn it cannot assume, or a node role that does not exist, with InvalidParameterException (httpError 400) — but it STOPS refusing once the role exists, so a client that retries only that code converges rather than sleeping out its session. Amazon EKS clusters are slow in absolute terms, which is why a client polls, but each stage settles and the activation stage does not eat the budget reserved for the rest of the flow: a client can create a cluster, read back its resourcesVpcConfig, create a managed node group over a launch template and delete the cluster inside one session.
Emulator: all three checks die inside that prefix, with no part of their actual subject graded.
  - ec2__eks.create-cluster-security-group-outside-subnet-vpc-rejected got PAST its subject assertion — the emulator correctly refuses a CreateCluster whose securityGroupIds sit in a different VPC from the subnets with InvalidParameterException, and the refused create leaves no readable cluster — and then died waiting for the same-VPC twin it had created earlier: 'AssertionError: the same-VPC twin leaving CREATING did not happen within -440s'. A NEGATIVE budget is arithmetic proof the session was already over: the check computes that wait as min(1200.0, ctx.time_left() - 500.0), so -440 s means roughly 60 s of client time remained when the twin's wait began.
  - ec2__eks.nodegroup-launch-template-user-data-carries-eks-node-labels died at 'AssertionError: cluster still \'CREATING\' at its deadline' in its _wait_cluster helper, before any node-group or user-data assertion ran.
  - ec2__eks.auto-mode-node-role-that-does-not-exist-rejected was killed outright: 'the check timed out: its process outlived its 60s budget and was killed', so the Auto Mode refusal it grades was never observed.
  Hypothesis (the replay reports the exhausted budget, not which call held it): the emulator keeps answering CreateCluster with InvalidParameterException for tens of seconds after the cluster/node role already exists, so these checks' retry loops sleep out the session; the crate's own CLUSTER_ACTIVATION_DELAY (services/service-com-amazonaws-eks-awswesleyfrontend/src/state.rs) is 500 ms, so the CREATING -> ACTIVE move itself is prompt and is not the holder.
Why:      this prefix gates every EC2+EKS flow, so a client that creates a cluster and then does anything with it — read back which security group and VPC the control plane actually landed in, attach a managed node group whose launch-template user data must carry the --node-labels bootstrap arguments, or exercise Auto Mode's node-role validation — never reaches the second half of its own work. Three modelled consequences stay entirely unverified against the emulator: that an ACTIVE cluster reports back exactly the securityGroupIds it was created with and the subnets' vpcId; that a managed node group over a launch template renders EKS node labels into the instances' user data; and that an Auto Mode cluster refuses a nodeRoleArn naming a role that does not exist.
Fix:      the eks crate's cluster-creation path — CreateCluster must stop answering InvalidParameterException once the role it names exists, so the activation prefix is terminal on a prompt poll instead of consuming a client's whole session. The cross-VPC security-group refusal in the same flow is already correct and must not be changed.
Related open issues of the same family (none carries these checks' replay keys): 20261214T192412Z-eks-the-certificate-authority-lifecycle-after-the-in--r2.md, 20261217T004949Z-ec2-eks-a-managed-node-group-s-instances.md and 20261217T004949Z-ec2-eks-createcluster-accepts-five-invalid-vpc-tag.md.
Traces:   ec2__eks.auto-mode-node-role-that-does-not-exist-rejected, ec2__eks.create-cluster-security-group-outside-subnet-vpc-rejected, ec2__eks.nodegroup-launch-template-user-data-carries-eks-node-labels.

## Evidence
Suite simparity-behavioral-aws-v1: 362/441 passed (82.1%); service ec2__eks 8/22 with 14 failures, of which these three are the only ones the report marks neither "ALREADY FILED" nor "OWNED by".

[mismatch] ec2__eks.create-cluster-security-group-outside-subnet-vpc-rejected
  File "check_ec2__eks_create_cluster_security_group_outside_subnet_vpc_rejected.py", line 211, in run
    _poll(lambda: _cluster_status(eks, twin) != "CREATING", "the same-VPC twin leaving CREATING", ...)
  File "...", line 51, in _poll
    raise AssertionError(f"{what} did not happen within {budget_s:.0f}s")
  AssertionError: the same-VPC twin leaving CREATING did not happen within -440s
  The poll's budget is min(1200.0, _left(ctx, 1500.0) - 500.0); -440 s is only reachable when ~60 s of the client's session remained. The assertion the check EXISTS for (line 211 is after it) had already passed: CreateCluster with a security group from another VPC was refused with InvalidParameterException and the sentence 'Security group(s) [<groupId>] are not (in/associated to) the same VPC as the subnets. Please specify a security group that is associated with the VPC: <vpcId>' — in that sentence everything outside the bracketed group id and the trailing vpcId is fixed text, and those two are values from the request and the run's network; the refused create also left no readable cluster. So this is purely the activation prefix, not the refusal.

[mismatch] ec2__eks.nodegroup-launch-template-user-data-carries-eks-node-labels
  File "check_ec2__eks_nodegroup_launch_template_user_data_carries_eks_node_labels.py", line 251, in run
    _wait_cluster(ctx, eks, cluster)
  File "...", line 116, in _wait_cluster
    assert time.monotonic() < deadline, f"cluster still {status!r} at its deadline"
  AssertionError: cluster still 'CREATING' at its deadline

[mismatch] ec2__eks.auto-mode-node-role-that-does-not-exist-rejected
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): in each flow the created cluster reaches ACTIVE promptly enough that the client still has session left, and the flow continues — DescribeCluster reports the created securityGroupIds and the subnets' vpcId; CreateNodegroup over a launch template renders the EKS --node-labels bootstrap arguments into the instances' user data; CreateCluster with an Auto Mode nodeRoleArn naming a non-existent role is refused with InvalidParameterException.
Actual (emulator): none of those three facts is ever reached; all three checks die in the create-and-wait prefix.
Code grounding: services/service-com-amazonaws-eks-awswesleyfrontend/src/state.rs defines CLUSTER_ACTIVATION_DELAY = 500 ms and services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/describe_cluster.rs materialises the owed CREATING -> ACTIVE move on read, so the ACTIVE transition itself is prompt; the budget is consumed before the first poll.

## Steps to Reproduce
Boot the emulator from this checkout and point boto3 ec2/eks/iam clients at it.
1. ec2.create_vpc + two ec2.create_subnet in two availability zones; ec2.create_security_group in that VPC and a second one in another VPC.
2. iam.create_role with an eks.amazonaws.com trust policy and attach AmazonEKSClusterPolicy.
3. IMMEDIATELY eks.create_cluster(name=<twin>, roleArn=<that role>, resourcesVpcConfig={'subnetIds': [the two subnets], 'securityGroupIds': [the same-VPC group]}) retrying ONLY InvalidParameterException. Time how long CreateCluster keeps answering InvalidParameterException for a role that already exists, and how much wall clock elapses before DescribeCluster first reports ACTIVE.
4. eks.create_cluster with securityGroupIds=[the OTHER VPC's group] -> already correct: InvalidParameterException 'Security group(s) [<groupId>] are not (in/associated to) the same VPC as the subnets. Please specify a security group that is associated with the VPC: <vpcId>', and DescribeCluster for that name answers ResourceNotFoundException 'No cluster found for name: <name>.'
5. Poll eks.describe_cluster(name=<twin>) for ACTIVE and read back resourcesVpcConfig.securityGroupIds/vpcId — against the emulator the client's session is gone before this point.
6. Same prefix, then eks.create_nodegroup over an ec2 launch template and base64-decode the instances' user data to find the EKS --node-labels bootstrap arguments.
7. Same prefix, then eks.create_cluster with Auto Mode compute config naming a nodeRoleArn for a role that does not exist -> expect InvalidParameterException.
Replay ec2__eks.create-cluster-security-group-outside-subnet-vpc-rejected, ec2__eks.nodegroup-launch-template-user-data-carries-eks-node-labels and ec2__eks.auto-mode-node-role-that-does-not-exist-rejected.
