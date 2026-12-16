Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ecr__iam__s3__ssm.cdk-bootstrap-custom-permissions-boundary-bounds-only-the-exec-role cloudformation__ecr__iam__s3__ssm.cdk-bootstrap-custom-permissions-boundary-with-a-path-bounds-the-exec-role cloudformation__ecr__iam__s3__ssm.cdk-bootstrap-example-permissions-boundary-bounds-the-exec-role-and-denies-its-removal cloudformation__ecr__iam__s3__ssm.cdk-bootstrap-image-asset-already-in-ecr-is-not-rebuilt-or-pushed-again cloudformation__ecr__iam__s3__ssm.cdk-bootstrap-removing-custom-permissions-boundary-clears-it-from-the-exec-role-in-place cloudformation__ecr__iam__s3__ssm.cdk-bootstrap-termination-protection-survives-a-forced-re-bootstrap-and-refuses-delete cloudformation__ecr__iam__s3__ssm.cdk-bootstrap-untrust-removes-the-account-from-every-role-trust-in-place
Issue-Key: cloudformation__ecr__iam__s3__ssm.cdk-bootstrap-custom-permissions-boundary-bounds-only-the-exec-role|_assert_bucket_domain#24|AssertionError|assert domain.startswith(labels), (
Issue-Key: cloudformation__ecr__iam__s3__ssm.cdk-bootstrap-custom-permissions-boundary-with-a-path-bounds-the-exec-role|_assert_bucket_domain#26|AssertionError|assert domain.startswith(labels), (
Issue-Key: cloudformation__ecr__iam__s3__ssm.cdk-bootstrap-example-permissions-boundary-bounds-the-exec-role-and-denies-its-removal|_assert_bucket_domain#33|AssertionError|assert domain.startswith(labels), (
Issue-Key: cloudformation__ecr__iam__s3__ssm.cdk-bootstrap-image-asset-already-in-ecr-is-not-rebuilt-or-pushed-again|_assert_bucket_domain#36|AssertionError|assert domain.startswith(labels), (
Issue-Key: cloudformation__ecr__iam__s3__ssm.cdk-bootstrap-removing-custom-permissions-boundary-clears-it-from-the-exec-role-in-place|_assert_bucket_domain#26|AssertionError|assert domain.startswith(labels), (
Issue-Key: cloudformation__ecr__iam__s3__ssm.cdk-bootstrap-termination-protection-survives-a-forced-re-bootstrap-and-refuses-delete|_assert_bucket_domain#18|AssertionError|assert domain.startswith(labels), (
Issue-Key: cloudformation__ecr__iam__s3__ssm.cdk-bootstrap-untrust-removes-the-account-from-every-role-trust-in-place|_assert_bucket_domain#18|AssertionError|assert domain.startswith(labels), (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.s3#AmazonS3 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 1f5ab4e59a8989d7dbac808e1536533b7e40f3d3

# cloudformation__ecr__iam__s3__ssm: Fn::GetAtt <AWS::S3::Bucket>.RegionalDomainName/DomainName resolves to an '<endpoint-host>:<port>/<bucket>' URL base instead of a DNS host whose leading label is the bucket

> _Note: this issue was identified against the code base at commit `1f5ab4e59a8989d7dbac808e1536533b7e40f3d3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
Cause 1 of 1: the CloudFormation AWS::S3::Bucket resource provider resolves the bucket's domain-name attributes to the emulator's S3 endpoint authority plus a path segment, so the value is not a hostname at all.

AWS: Fn::GetAtt on an AWS::S3::Bucket returns DNS hostnames for the bucket — DomainName is '<bucket-name>.s3.<dns-suffix>' and RegionalDomainName is '<bucket-name>.s3.<region>.<dns-suffix>'. The bucket name is the LEADING DNS label, the region is a label of its own, and the value carries no scheme, no port and no path component. The CDK bootstrap (toolkit) template publishes this verbatim as the stack output BucketDomainName (Value: Fn::GetAtt StagingBucket.RegionalDomainName), which is how these checks read it. Recorded behavior only for the concrete suffix: the checks require only that the value begin with '<bucket>.s3.<region>.', leaving the domain suffix free.

Emulator: the same output comes back as '127.0.0.1:<port>/cdk-q<qualifier>-assets-<account>-<region>' — the configured S3 endpoint authority (host:port) followed by '/' and the bucket name, i.e. the path-style request URL base rather than a virtual-hosted DNS name. The bucket name is not the leading label, a port is present, and a '/' separator appears where DNS labels are expected. The authority value itself is environment-specific and is not the requirement; the SHAPE is — the attribute must be a dotted DNS host whose first label is the bucket name, with the region as its own label.

Why: every consumer of this attribute treats it as a DNS name — Route 53 alias/CNAME targets, CloudFront/ELB origin DomainName, S3 website endpoints, and any client that builds a URL as 'https://' + DomainName. Given 'host:port/bucket' those consumers either reject the value or build a URL with a duplicated authority, so a template that merely reads Bucket.RegionalDomainName (as every CDK bootstrap does) cannot be consumed, and `cdk bootstrap`-based estates fail at the first verification of the toolkit stack outputs.

Fix: the attribute resolution of the AWS::S3::Bucket resource provider in the CloudFormation service — DomainName / RegionalDomainName (and the related WebsiteURL / DualStackDomainName) must be composed from the bucket name plus the stack's region and the emulator's DNS suffix, not by echoing the S3 endpoint authority and path-style prefix. Keeping path-style addressing on the wire is fine; the attribute's form is what diverges.

Traces: the seven cdk-bootstrap checks of this service, each failing in _assert_bucket_domain on `assert domain.startswith(labels)` with 'toolkit output BucketDomainName is ...'.

## Evidence
Expected: BucketDomainName output of the CDK toolkit stack is the host 'cdk-q0f7a43567-assets-000000000000-us-west-2.s3.us-west-2.<domain>' — the bucket name as the leading DNS label, then 's3', then the region, then the domain suffix.
Actual: '127.0.0.1:34631/cdk-q0f7a43567-assets-000000000000-us-west-2' (AssertionError: "toolkit output BucketDomainName is '127.0.0.1:34631/cdk-q0f7a43567-assets-000000000000-us-west-2', expected the host cdk-q0f7a43567-assets-000000000000-us-west-2.s3.us-west-2.<domain>").
The same divergence is reported for every bucket in this service's checks, including a user-named bucket ('127.0.0.1:<port>/sim2real-cdkmodern-<id>'), so it is not specific to CDK-generated bucket names.

## Steps to Reproduce
1. Deploy a stack containing an AWS::S3::Bucket with an output Value: !GetAtt TheBucket.RegionalDomainName (for example run `cdk bootstrap`, whose toolkit template publishes BucketDomainName that way).
2. Call DescribeStacks on the stack and read the BucketDomainName output.
3. Observe the value is '<emulator-host>:<port>/<bucket-name>' rather than a dotted DNS host beginning with the bucket name followed by the 's3' and region labels.
