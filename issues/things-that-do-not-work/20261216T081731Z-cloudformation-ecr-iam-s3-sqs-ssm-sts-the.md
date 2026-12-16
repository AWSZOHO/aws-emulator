Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ecr__iam__s3__sqs__ssm__sts.cdk-bootstrap-deploy-without-execution-role-runs-as-the-session-tagged-deploy-role
Issue-Key: cloudformation__ecr__iam__s3__sqs__ssm__sts.cdk-bootstrap-deploy-without-execution-role-runs-as-the-session-tagged-deploy-role|_assert_bucket_domain#20|AssertionError|assert domain.startswith(labels), (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS com.amazonaws.ssm#AmazonSSM com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 1f5ab4e59a8989d7dbac808e1536533b7e40f3d3

# cloudformation__ecr__iam__s3__sqs__ssm__sts: the toolkit stack's BucketDomainName output is an endpoint authority plus bucket path, not the bucket's DNS host

> _Note: this issue was identified against the code base at commit `1f5ab4e59a8989d7dbac808e1536533b7e40f3d3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
Cause 1 of 1: Fn::GetAtt on an AWS::S3::Bucket resolves the bucket's domain-name attributes to the emulator's S3 endpoint authority plus a path segment instead of a DNS hostname.

AWS: an AWS::S3::Bucket's DomainName is '<bucket-name>.s3.<dns-suffix>' and its RegionalDomainName is '<bucket-name>.s3.<region>.<dns-suffix>' — the bucket name is the leading DNS label, the region is its own label, and no scheme, port or path appears. The CDK bootstrap template publishes RegionalDomainName as the toolkit output BucketDomainName, which this check reads. Recorded behavior only for the suffix: only the '<bucket>.s3.<region>.' prefix is required.

Emulator: BucketDomainName is '127.0.0.1:<port>/cdk-q<qualifier>-assets-<account>-<region>' — the path-style S3 request URL base, with the bucket name after a '/' rather than as the first label. Host and port are environment-specific and are not the requirement; the dotted DNS form is.

Why: every consumer of this attribute treats it as a DNS name (Route 53 alias/CNAME targets, CloudFront/ELB origin domains, website endpoints, 'https://' + DomainName). Given 'host:port/bucket' it rejects the value or builds a doubled authority, so templates reading Bucket.RegionalDomainName — all CDK bootstraps among them — cannot be consumed.

Fix: the AWS::S3::Bucket resource provider's attribute resolution in the CloudFormation service must compose DomainName/RegionalDomainName from the bucket name, the stack's region and the emulator's DNS suffix instead of echoing the S3 endpoint authority and path prefix.

Traces: cdk-bootstrap-deploy-without-execution-role-runs-as-the-session-tagged-deploy-role, failing in _assert_bucket_domain on `assert domain.startswith(labels)`.

## Evidence
Expected: 'cdk-qa45e4e876-assets-000000000000-us-west-2.s3.us-west-2.<domain>'.
Actual: '127.0.0.1:43765/cdk-qa45e4e876-assets-000000000000-us-west-2' (AssertionError: "toolkit output BucketDomainName is '127.0.0.1:43765/cdk-qa45e4e876-assets-000000000000-us-west-2', expected the host cdk-qa45e4e876-assets-000000000000-us-west-2.s3.us-west-2.<domain>").

## Steps to Reproduce
1. Run `cdk bootstrap` against the emulator, then deploy without an execution role.
2. DescribeStacks on the toolkit stack and read BucketDomainName.
3. Observe '<emulator-host>:<port>/<bucket-name>' instead of the bucket's DNS host.
