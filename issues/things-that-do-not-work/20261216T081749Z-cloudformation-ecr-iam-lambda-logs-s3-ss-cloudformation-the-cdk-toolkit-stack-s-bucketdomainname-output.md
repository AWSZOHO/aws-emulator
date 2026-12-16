Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ecr__iam__lambda__logs__s3__ssm.cdk-bootstrap-default-synthesis-without-new-style-flag-deploys-as-exec-role cloudformation__ecr__iam__lambda__logs__s3__ssm.cdk-bootstrap-legacy-upgrade-in-use-retains-old-bucket-redeploys-from-new cloudformation__ecr__iam__lambda__logs__s3__ssm.cdk-bootstrap-new-style-synthesis-deploys-the-asset-lambda-as-the-exec-role cloudformation__ecr__iam__lambda__logs__s3__ssm.cdk-bootstrap-omitted-execution-policies-default-to-admin-for-a-lambda-deploy cloudformation__ecr__iam__lambda__logs__s3__ssm.cdk-bootstrap-unknown-toolkit-stack-name-still-deploys-a-lambda-asset
Issue-Key: cloudformation__ecr__iam__lambda__logs__s3__ssm.cdk-bootstrap-default-synthesis-without-new-style-flag-deploys-as-exec-role|_assert_bucket_domain#25|AssertionError|assert domain.startswith(labels), (
Issue-Key: cloudformation__ecr__iam__lambda__logs__s3__ssm.cdk-bootstrap-legacy-upgrade-in-use-retains-old-bucket-redeploys-from-new|_assert_bucket_domain#39|AssertionError|assert domain.startswith(labels), (
Issue-Key: cloudformation__ecr__iam__lambda__logs__s3__ssm.cdk-bootstrap-new-style-synthesis-deploys-the-asset-lambda-as-the-exec-role|_assert_bucket_domain#25|AssertionError|assert domain.startswith(labels), (
Issue-Key: cloudformation__ecr__iam__lambda__logs__s3__ssm.cdk-bootstrap-omitted-execution-policies-default-to-admin-for-a-lambda-deploy|_assert_bucket_domain#13|AssertionError|assert domain.startswith(labels), (
Issue-Key: cloudformation__ecr__iam__lambda__logs__s3__ssm.cdk-bootstrap-unknown-toolkit-stack-name-still-deploys-a-lambda-asset|_assert_bucket_domain#14|AssertionError|assert domain.startswith(labels), (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 986b7f2d6e7f25f95f946bb08dce5f295d31bd82

# cloudformation: the CDK toolkit stack's BucketDomainName output is a path-style '<ip>:<port>/<bucket>' authority instead of the staging bucket's virtual-hosted DNS host, so all five cdk-bootstrap synthesis checks fail

> _Note: this issue was identified against the code base at commit `986b7f2d6e7f25f95f946bb08dce5f295d31bd82`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
Cause 1 of 1: Fn::GetAtt on AWS::S3::Bucket resolves DomainName / RegionalDomainName to a path-style S3 endpoint (an <ip>:<port> authority followed by a '/<bucket>' path segment) rather than to a virtual-hosted-style DNS host name for the bucket. The CDK bootstrap template (CDKToolkit) publishes that value as its BucketDomainName output, so every cdk-bootstrap check that reads the toolkit outputs fails on the same value.

AWS: recorded behavior only for the wire shape — CloudFormation resource attributes are not in the Smithy model (the lambda/cloudformation Smithy models carry no AWS::S3::Bucket attribute schema), so the requirement comes from the documented resource schema and from the recording. AWS::S3::Bucket returns DomainName as '<bucket>.s3.amazonaws.com' and RegionalDomainName as '<bucket>.s3.<region>.amazonaws.com'. In both forms the value is a bare DNS host name: no scheme, no port, no path segment, and the bucket name appears exactly once, as the leading label. The check asserts only that shape — it accepts any domain suffix, writing the expectation as '<bucket>.s3.<region>.<domain>' — so no recording-specific host, port or account value is part of the requirement.

Emulator: the output is the authority the emulator is reached on plus the bucket as a path segment, e.g. BucketDomainName = '127.0.0.1:34583/cdk-q1bb77049f-assets-000000000000-us-west-2'. The '127.0.0.1', the port and the generated bucket name differ per run and are not the defect; the defect is that the value is a host:port authority with a '/<bucket>' path appended instead of a host name whose first label is the bucket.

Why: a client that resolves the asset bucket through this attribute builds 'https://<BucketDomainName>/<key>'. With a path segment already in the value that becomes 'https://<host>:<port>/<bucket>/<bucket>/<key>' — the bucket doubled — and with a port embedded the value is not usable anywhere a DNS name is required (a Route 53 alias target, a CloudFront origin domain, a TLS SNI name, or an S3 virtual-hosted request). CDK asset publishing and every downstream consumer of the toolkit output therefore cannot address the staging bucket. This is the same family as the already-open host:port-authority issues filed for other services (e.g. 20261214T185508Z-acm-apigateway-apigatewayv2-iam-lambda-r-...-a-regional-4d4091.md and 20261213T235154Z-cloudfront-3-net-new-causes-distribution-domainname-is.md), but none of those names AWS::S3::Bucket, so it is not covered by them.

Fix: the Fn::GetAtt attribute resolution for AWS::S3::Bucket in CloudFormation's S3 resource provider must emit a virtual-hosted-style DNS host for the bucket (bucket as the leading label, region in the host for RegionalDomainName, no port, no path), and the emulator must serve requests addressed to that host.

## Evidence
All five failing checks abort in the same helper, _assert_bucket_domain, with the same assertion:

Expected: BucketDomainName is the host '<bucket>.s3.<region>.<domain>' (value starts with the bucket name as its first DNS label).
Actual (one per check, verbatim from the replay):
- cdk-bootstrap-default-synthesis-without-new-style-flag-deploys-as-exec-role: AssertionError: toolkit output BucketDomainName is '127.0.0.1:41571/cdk-qa998670ea-assets-000000000000-us-west-2', expected the host cdk-qa998670ea-assets-000000000000-us-west-2.s3.us-west-2.<domain>
- cdk-bootstrap-legacy-upgrade-in-use-retains-old-bucket-redeploys-from-new: AssertionError: toolkit output BucketDomainName is '127.0.0.1:37639/sim2real-cdkmodern-445321610d23', expected the host sim2real-cdkmodern-445321610d23.s3.us-west-2.<domain>
- cdk-bootstrap-new-style-synthesis-deploys-the-asset-lambda-as-the-exec-role: AssertionError: toolkit output BucketDomainName is '127.0.0.1:36119/cdk-qbf92dd2b5-assets-000000000000-us-west-2', expected the host cdk-qbf92dd2b5-assets-000000000000-us-west-2.s3.us-west-2.<domain>
- cdk-bootstrap-omitted-execution-policies-default-to-admin-for-a-lambda-deploy: AssertionError: toolkit output BucketDomainName is '127.0.0.1:33889/cdk-qc25674d06-assets-000000000000-us-west-2', expected the host cdk-qc25674d06-assets-000000000000-us-west-2.s3.us-west-2.<domain>
- cdk-bootstrap-unknown-toolkit-stack-name-still-deploys-a-lambda-asset: AssertionError: toolkit output BucketDomainName is '127.0.0.1:44911/cdk-q9586cb244-assets-000000000000-us-west-2', expected the host cdk-q9586cb244-assets-000000000000-us-west-2.s3.us-west-2.<domain>

The hosts, ports, account id and generated bucket names above are per-run values; the invariant that fails in all five is 'the attribute is an authority plus a path, not a DNS host whose first label is the bucket'.

## Steps to Reproduce
1. Deploy a CloudFormation stack (or run `cdk bootstrap`, which deploys the CDKToolkit stack) containing an AWS::S3::Bucket and an Output whose value is Fn::GetAtt on that bucket's DomainName or RegionalDomainName — the CDK bootstrap template publishes this as the BucketDomainName output.
2. Call cloudformation DescribeStacks on the toolkit stack and read the BucketDomainName output.
3. Observe the value is '<host>:<port>/<bucket>' (a path-style endpoint) rather than '<bucket>.s3.<region>.amazonaws.com'.
4. Try to GET an asset with 'https://<BucketDomainName>/<key>' — the bucket name appears twice in the resulting path and the request does not address the object.
