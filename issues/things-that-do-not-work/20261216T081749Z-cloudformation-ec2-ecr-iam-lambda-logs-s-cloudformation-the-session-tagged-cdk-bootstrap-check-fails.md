Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ec2__ecr__iam__lambda__logs__s3__ssm.cdk-bootstrap-session-tags-unlock-lookup-deploy-and-asset-publishing
Issue-Key: cloudformation__ec2__ecr__iam__lambda__logs__s3__ssm.cdk-bootstrap-session-tags-unlock-lookup-deploy-and-asset-publishing|_assert_bucket_domain#26|AssertionError|assert domain.startswith(labels), (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 986b7f2d6e7f25f95f946bb08dce5f295d31bd82

# cloudformation: the session-tagged CDK bootstrap check fails on the same defect — BucketDomainName is published as '<ip>:<port>/<bucket>' instead of the staging bucket's virtual-hosted DNS host

> _Note: this issue was identified against the code base at commit `986b7f2d6e7f25f95f946bb08dce5f295d31bd82`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
Cause 1 of 1: Fn::GetAtt on AWS::S3::Bucket resolves DomainName / RegionalDomainName to a path-style S3 endpoint (an authority plus a '/<bucket>' path segment) instead of a virtual-hosted-style DNS host name, so the CDK toolkit stack's BucketDomainName output is not a host name and the session-tags bootstrap check cannot validate the toolkit.

AWS: recorded behavior only for the wire shape — CloudFormation resource attributes are not carried in the Smithy models in this checkout, so the requirement comes from the documented AWS::S3::Bucket resource schema and the recording. AWS returns DomainName as '<bucket>.s3.amazonaws.com' and RegionalDomainName as '<bucket>.s3.<region>.amazonaws.com': a bare DNS host name with no scheme, no port and no path, whose first label is the bucket name. The check asserts only that shape, writing the domain suffix as a '<domain>' placeholder, so no per-run host or account value is part of the requirement.

Emulator: BucketDomainName is the authority the emulator is reached on with the bucket appended as a path segment, e.g. '127.0.0.1:34583/cdk-q1bb77049f-assets-000000000000-us-west-2'. The address, port and generated bucket name vary per run and are not the defect; the defect is the shape — an authority plus a path, not a host.

Why: any client that addresses the staging bucket through the published domain builds 'https://<BucketDomainName>/<key>', which with a path already embedded repeats the bucket name and does not address the object, and the value cannot be used wherever a DNS name is required (alias targets, origin domains, TLS SNI, virtual-hosted S3 requests). CDK asset publishing against the bootstrapped toolkit therefore cannot work.

Fix: the Fn::GetAtt attribute resolution for AWS::S3::Bucket in CloudFormation's S3 resource provider — emit a virtual-hosted-style DNS host for the bucket, and serve that host from the emulator. This is the same root cause as the issue filed for cloudformation__ecr__iam__lambda__logs__s3__ssm in this same sweep; it is filed separately only because the two checks are reported under different service headings and each heading takes its own gate verdict.

## Evidence
Failing check cloudformation__ec2__ecr__iam__lambda__logs__s3__ssm.cdk-bootstrap-session-tags-unlock-lookup-deploy-and-asset-publishing aborts in _assert_bucket_domain:

Expected: the toolkit output BucketDomainName is the host '<bucket>.s3.<region>.<domain>' — the bucket name as the leading DNS label, no port, no path.
Actual: AssertionError: toolkit output BucketDomainName is '127.0.0.1:34583/cdk-q1bb77049f-assets-000000000000-us-west-2', expected the host cdk-q1bb77049f-assets-000000000000-us-west-2.s3.us-west-2.<domain>

The host, port, account id and generated bucket name are per-run values; the failing invariant is that the attribute is an authority plus a path rather than a DNS host name.

## Steps to Reproduce
1. Run `cdk bootstrap` with session tags (or deploy any stack with an AWS::S3::Bucket and an Output of Fn::GetAtt <bucket>.DomainName / .RegionalDomainName).
2. Call cloudformation DescribeStacks on the toolkit stack and read the BucketDomainName output.
3. Observe a '<host>:<port>/<bucket>' path-style value instead of '<bucket>.s3.<region>.amazonaws.com'.
