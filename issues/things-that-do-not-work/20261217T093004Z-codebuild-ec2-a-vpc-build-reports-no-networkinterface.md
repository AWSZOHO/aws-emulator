Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__ec2.vpc-build-reads-its-s3-source-and-writes-its-artifact-through-a-gateway-endpoint
Issue-Key: codebuild__ec2.vpc-build-reads-its-s3-source-and-writes-its-artifact-through-a-gateway-endpoint|run#53|AssertionError|assert eni.get("subnetId") == subnet_id, (
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.ec2#AmazonEC2
Issue-Commit: 481a4c9ad415d6b1c1f14c1c0414a6c33870beb7

# codebuild__ec2: a VPC build reports no networkInterface — BatchGetBuilds omits Build.networkInterface.subnetId/networkInterfaceId for a project with vpcConfig

> _Note: this issue was identified against the code base at commit `481a4c9ad415d6b1c1f14c1c0414a6c33870beb7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetBuilds

## Description
1 cause.

Cause 1 of 1: a build of a project with a vpcConfig completes without ever projecting the network interface it ran on.
AWS: Smithy: codebuild#Build.networkInterface -> NetworkInterface, a structure with `subnetId` and `networkInterfaceId`, both NonEmptyString (@length min 1), documented as "Describes a network interface." / "The ID of the subnet." / "The ID of the network interface.". Recorded behavior: when a project names a vpcConfig, CodeBuild creates an elastic network interface in one of the project's subnets with the project's security groups and BatchGetBuilds reports Build.networkInterface with `subnetId` equal to that subnet (one of vpcConfig.subnets) and a `networkInterfaceId` naming the ENI, which EC2 DescribeNetworkInterfaces resolves in that subnet until the build finishes and the ENI is released (the ids are per-run values; the requirement is that both members are present and that subnetId is one of the project's subnets).
Emulator: the build runs and ends SUCCEEDED with the correct vpcConfig.subnets, but BatchGetBuilds returns the build with no `networkInterface` member at all (the check reads subnetId as None), so nothing ties the build to a subnet or to an EC2 ENI.
Why: a client that audits where a build actually ran, correlates a build with the ENI/IP its traffic came from, or waits for the ENI to be released before deleting the subnet or security group (the documented teardown order) has no id to work with and cannot tell a VPC build from a non-VPC one on the read path.
Fix: the build runtime for VPC-configured projects plus the Build projection in BatchGetBuilds — allocate an ENI in the selected subnet (visible to EC2 DescribeNetworkInterfaces) when the build is provisioned, record its id and subnet on the build, serialize them as Build.networkInterface, and release the ENI when the build completes.
Note: the open issue 20261217T015810Z-codebuild-ec2-createproject-accepts-a-vpcconfig-whose-subnets.md describes an earlier state of this same check (its Cause 2: the build ended FAILED at DOWNLOAD_SOURCE); the build now reaches SUCCEEDED with DOWNLOAD_SOURCE and UPLOAD_ARTIFACTS SUCCEEDED, so that issue's replay key no longer matches and the replay report does not mark this check as owned. The networkInterface projection reported here is net-new and is not described by that issue.
Traces: codebuild__ec2.vpc-build-reads-its-s3-source-and-writes-its-artifact-through-a-gateway-endpoint.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), service codebuild__ec2, check vpc-build-reads-its-s3-source-and-writes-its-artifact-through-a-gateway-endpoint [mismatch]:
  AssertionError: the build's network interface sits in subnet None, not the project's subnet
(check_codebuild__ec2_vpc_build_reads_its_s3_source_and_writes_its_artifact_through_a_gateway_endpoint.py line 255: `eni = build.get("networkInterface", {}); assert eni.get("subnetId") == subnet_id`.)
Everything before it matched: the build ended SUCCEEDED with DOWNLOAD_SOURCE and UPLOAD_ARTIFACTS SUCCEEDED and build.vpcConfig.subnets equal to the project's single subnet — only networkInterface is absent.
Model evidence: smithy_query shape Build — member `networkInterface` -> NetworkInterface; shape NetworkInterface — members `subnetId` and `networkInterfaceId`, both NonEmptyString length min 1.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create a VPC, a subnet, a security group and a route table associated with the subnet; create an S3 gateway VPC endpoint on that route table; put a zipped source (buildspec.yml + payload) in an S3 bucket.
3. CreateProject with source {type: S3, location: <bucket>/<key>}, artifacts {type: S3}, and vpcConfig {vpcId, subnets: [<subnet>], securityGroupIds: [<sg>]}.
4. StartBuild and poll BatchGetBuilds until buildComplete: the returned build has no `networkInterface` member (expected subnetId = the project's subnet and a networkInterfaceId resolvable via EC2 DescribeNetworkInterfaces in that subnet, released after the build).
5. Re-replay the check id in trace_ids.
