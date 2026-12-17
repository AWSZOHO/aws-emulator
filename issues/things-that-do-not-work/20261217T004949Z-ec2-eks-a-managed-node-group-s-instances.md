Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.managed-nodegroup-node-is-an-ec2-instance-of-its-auto-scaling-group-in-the-callers-account ec2__eks.managed-nodegroup-without-a-launch-template-runs-on-one-eks-creates-in-ec2 ec2__eks.nodegroup-launch-template-naming-an-instance-profile-rejected ec2__eks.update-nodegroup-version-launch-template-on-group-created-without-one-rejected ec2__eks.update-cluster-config-partial-auto-mode-rejected
Issue-Key: ec2__eks.managed-nodegroup-node-is-an-ec2-instance-of-its-auto-scaling-group-in-the-callers-account|run#31|AssertionError|assert node_tags.get("aws:eks:cluster-name") == cluster, (
Issue-Key: ec2|DescribeLaunchTemplates|InvalidParameterValue
Issue-Key: ec2__eks.nodegroup-launch-template-naming-an-instance-profile-rejected|_refusal#22|AssertionError|raise AssertionError(f"the call was accepted: {result!r}")
Issue-Key: ec2__eks.update-nodegroup-version-launch-template-on-group-created-without-one-rejected|run#28|AssertionError|assert moved.get("launchTemplate", {}).get("version") == "2", (
Issue-Key: ec2__eks.update-cluster-config-partial-auto-mode-rejected|run#29|AssertionError|assert stored == [{"resources": ["secrets"], "provider": {"keyArn": key_arn}}], (
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 689b336570c688e311ede05a6772d3f2d0fe0a33

# ec2__eks: a managed node group's instances miss the aws:eks:cluster-name tag, EC2 rejects the tag-value filter, a launch template naming an IamInstanceProfile is accepted, UpdateNodegroupVersion does not advance the template version, and UpdateClusterConfig drops encryptionConfig.resources (5 causes)

> _Note: this issue was identified against the code base at commit `689b336570c688e311ede05a6772d3f2d0fe0a33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNodegroup

## Description
FIVE net-new root causes on the EKS<->EC2 managed-node-group seam and on UpdateClusterConfig. They are the remaining ec2__eks failures the suite report marks neither "ALREADY FILED" nor "OWNED by", apart from the CreateCluster-validation set filed separately for this service.

Cause 1 of 5: an instance launched for a managed node group carries no aws:eks:cluster-name tag.
AWS:      recorded behavior only (the tag is applied by EKS, not modelled in its Smithy API). Every EC2 instance EKS launches for a managed node group is tagged, in addition to the launch-template/Auto Scaling tags, with the AWS-reserved tag aws:eks:cluster-name whose value is the cluster's name. (The non-reserved eks:cluster-name / eks:nodegroup-name tags are also present and already match.)
Emulator: DescribeInstances on the node reports tag keys ['aws:autoscaling:groupName', 'aws:ec2launchtemplate:id', 'aws:ec2launchtemplate:version', 'eks:cluster-name', 'eks:nodegroup-name', 'kubernetes.io/cluster/<cluster>'] — aws:eks:cluster-name is absent (read as None).
Why:      aws:eks:cluster-name is the AWS-owned tag that cost allocation, IAM tag conditions, Resource Groups and instance-level attribution key on to map an instance back to its cluster; its absence breaks every consumer that uses the reserved tag rather than the user-settable one.
Failing check: ec2__eks.managed-nodegroup-node-is-an-ec2-instance-of-its-auto-scaling-group-in-the-callers-account.

Cause 2 of 5: EC2 DescribeLaunchTemplates rejects the 'tag-value' filter.
AWS:      recorded behavior only (the filter set is documented on the EC2 API reference, not in the Smithy shape). DescribeLaunchTemplates accepts the generic resource filters 'tag:<key>', 'tag-key' AND 'tag-value'; an unsupported filter name is what yields InvalidParameterValue "The filter '<name>' is invalid" — fixed text "The filter '" ... "' is invalid" with the filter name echoed from the request.
Emulator: botocore ClientError (InvalidParameterValue) on DescribeLaunchTemplates: "The filter 'tag-value' is invalid" — a filter AWS supports is reported as unknown, so the caller cannot find the launch template EKS minted for a node group created WITHOUT one.
Why:      discovering the EKS-managed launch template by its tag value is the only way a client can inspect the template EKS created on its behalf; the whole flow ("a node group created without a launch template still runs on one that EKS creates in EC2") is unreachable.
Failing check: ec2__eks.managed-nodegroup-without-a-launch-template-runs-on-one-eks-creates-in-ec2.

Cause 3 of 5: CreateNodegroup accepts a launch template that specifies an IamInstanceProfile.
AWS:      Smithy com.amazonaws.eks: CreateNodegroup -> InvalidParameterException (httpError 400); nodeRole is the only way a managed node group's instance identity is set. A launch template whose LaunchTemplateData contains IamInstanceProfile is refused with InvalidParameterException stating that the launch template must not specify an instance profile (the node group's nodeRole supplies it).
Emulator: HTTP 200 with a nodegroup in status CREATING, nodeRole set and the launch template {'version': '1', 'id': 'lt-...'} attached.
Why:      the two identities conflict; AWS refuses the request rather than silently picking one. A client against the emulator ships a node group whose nodes may assume the wrong role, and the launch-template constraint EKS documents is not enforced anywhere.
Failing check: ec2__eks.nodegroup-launch-template-naming-an-instance-profile-rejected.

Cause 4 of 5: UpdateNodegroupVersion does not move the node group onto the launch-template version it is given.
AWS:      Smithy: UpdateNodegroupVersion takes launchTemplate (LaunchTemplateSpecification {name|id, version}) and returns an Update; once that Update settles, DescribeNodegroup's launchTemplate reports the requested version. (The same check's negative half — UpdateNodegroupVersion naming a launchTemplate for a node group created WITHOUT one must be refused with InvalidParameterException — is not reached.)
Emulator: after an accepted UpdateNodegroupVersion to version 2, DescribeNodegroup still reports {'version': '1', 'id': 'lt-...'}: the twin node group never runs template version 2.
Why:      launch-template version rollout is how AMIs, user data and instance configuration are rolled to a managed node group. Against the emulator the update is accepted, reports success, and changes nothing — the worst possible outcome for a client that then believes its nodes were rolled.
Failing check: ec2__eks.update-nodegroup-version-launch-template-on-group-created-without-one-rejected.

Cause 5 of 5: UpdateClusterConfig records an encryptionConfig entry with no resources instead of defaulting it to ['secrets'].
AWS:      Smithy com.amazonaws.eks EncryptionConfig: members resources (StringList) and provider (Provider); the resources doc says "Specifies the resources to be encrypted. The only supported value is secrets" (the member is marked deprecated since 2025-03-05 because EKS now encrypts all Kubernetes API data by default). An encryption configuration submitted with only a provider is stored and DESCRIBED with resources ['secrets'] — the single supported value is filled in, so DescribeCluster reports [{'resources': ['secrets'], 'provider': {'keyArn': '<kms key arn>'}}].
Emulator: DescribeCluster reports [{'provider': {'keyArn': 'arn:aws:kms:...:key/...'}}] — the resources member is simply missing from the stored/served entry.
Why:      clients, CloudFormation drift detection and Terraform all compare the described encryptionConfig to what they submitted or to the documented canonical form; an entry with no resources does not round-trip, reads as drift, and makes it impossible to tell an encryption config apart from one that never set resources.
Fix:      the EKS crate's node-group handlers and its EC2 projection — tag the launched instances with the reserved aws:eks:cluster-name (cause 1), refuse a launch template carrying IamInstanceProfile in CreateNodegroup's validation (cause 3), and apply the requested launchTemplate version to node-group state when the UpdateNodegroupVersion update settles (cause 4); the EC2 crate's DescribeLaunchTemplates filter table must accept 'tag-value' (cause 2); and the UpdateClusterConfig / encryption-config state path must normalise an entry with no resources to ['secrets'] (cause 5).
Traces:   the five failing checks listed in trace_ids.

## Evidence
Suite simparity-behavioral-aws-v1: 365/441 passed; ec2__eks 8/22 (36%) with 14 failures. This is the second of two bundles for this service.

Cause 1 — [mismatch] managed-nodegroup-node-is-an-ec2-instance-of-its-auto-scaling-group-in-the-callers-account:
  AssertionError: the node's aws:eks:cluster-name tag is None, expected 'sim2real-eksng-...'; tag keys ['aws:autoscaling:groupName', 'aws:ec2launchtemplate:id', 'aws:ec2launchtemplate:version', 'eks:cluster-name', 'eks:nodegroup-name', 'kubernetes.io/cluster/sim2real-eksng-...']

Cause 2 — [error] managed-nodegroup-without-a-launch-template-runs-on-one-eks-creates-in-ec2:
  botocore.exceptions.ClientError: An error occurred (InvalidParameterValue) when calling the DescribeLaunchTemplates operation: The filter 'tag-value' is invalid
  Expected (AWS): DescribeLaunchTemplates supports Filters [{'Name': 'tag-value', 'Values': [...]}]; InvalidParameterValue "The filter '<name>' is invalid" is reserved for filter names EC2 does not support.

Cause 3 — [mismatch] nodegroup-launch-template-naming-an-instance-profile-rejected, line 74:
  AssertionError: the call was accepted: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'nodegroup': {'nodegroupName': 'sim2real-ltprof-ng-...', 'status': 'CREATING', 'nodeRole': 'arn:aws:iam::...:role/sim2real-ltprof-r-...', 'launchTemplate': {'version': '1', 'id': 'lt-...'}, ...}}
  Expected (AWS): 400 InvalidParameterException — a managed node group's launch template must not set IamInstanceProfile.

Cause 4 — [mismatch] update-nodegroup-version-launch-template-on-group-created-without-one-rejected:
  AssertionError: the twin now runs template version 2; got {'version': '1', 'id': 'lt-...'}

Cause 5 — [mismatch] update-cluster-config-partial-auto-mode-rejected, line 229:
  assert stored == [{"resources": ["secrets"], "provider": {"keyArn": key_arn}}]
  AssertionError: encryption config sent without resources was described as [{'provider': {'keyArn': 'arn:aws:kms:us-west-2:...:key/...'}}]
  Expected (AWS): the described entry carries resources ['secrets'] (the only supported value) even when the request omitted it.

## Steps to Reproduce
Boot the emulator and point boto3 eks, ec2, iam, autoscaling and kms clients at it. Fixture for each: a VPC with two subnets in two AZs, an EKS cluster role, a node role (AmazonEKSWorkerNodePolicy/AmazonEKS_CNI_Policy/AmazonEC2ContainerRegistryReadOnly), and an ACTIVE cluster.
1. Cause 1: eks.create_nodegroup(...) and wait for a node; resolve the node's instance id via the node group's Auto Scaling group and call ec2.describe_instances on it.
   Expect a tag aws:eks:cluster-name = <cluster name>. Observed: only eks:cluster-name / eks:nodegroup-name / kubernetes.io/cluster/<name> plus the autoscaling and launch-template tags.
2. Cause 2: ec2.describe_launch_templates(Filters=[{'Name': 'tag-value', 'Values': ['<cluster name>']}]).
   Expect 200 with the EKS-managed launch template. Observed: InvalidParameterValue "The filter 'tag-value' is invalid".
3. Cause 3: ec2.create_launch_template with LaunchTemplateData containing IamInstanceProfile={'Arn': <an instance profile arn>}, then eks.create_nodegroup(..., launchTemplate={'id': <that lt>, 'version': '1'}, nodeRole=<node role>).
   Expect 400 InvalidParameterException. Observed: 200, nodegroup CREATING.
4. Cause 4: create a node group WITH a launch template, ec2.create_launch_template_version to make version 2, then eks.update_nodegroup_version(clusterName=..., nodegroupName=..., launchTemplate={'id': <lt>, 'version': '2'}); poll the Update to a terminal status and read eks.describe_nodegroup.
   Expect launchTemplate.version == '2'. Observed: still '1'. Also confirm UpdateNodegroupVersion naming a launchTemplate for a node group created WITHOUT one is refused with InvalidParameterException.
5. Cause 5: kms.create_key, then eks.update_cluster_config / the encryption-config association for the cluster with encryptionConfig=[{'provider': {'keyArn': <key arn>}}] (no 'resources'); after the update settles read eks.describe_cluster.
   Expect encryptionConfig == [{'resources': ['secrets'], 'provider': {'keyArn': <key arn>}}]. Observed: the resources member is absent.
Replay the five checks in trace_ids to confirm.
