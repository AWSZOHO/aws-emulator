Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__dynamodb__ecr__iam__s3__ssm.cdk-bootstrap-provisions-toolkit-and-serves-default-synth-deploy
Issue-Key: cloudformation__dynamodb__ecr__iam__s3__ssm.cdk-bootstrap-provisions-toolkit-and-serves-default-synth-deploy|run#28|AssertionError|assert domain.startswith(f"{staging_bucket}."), (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.s3#AmazonS3 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 1f5ab4e59a8989d7dbac808e1536533b7e40f3d3

# cloudformation__dynamodb__ecr__iam__s3__ssm: the toolkit stack's BucketDomainName does not name the staging bucket — AWS::S3::Bucket DomainName is an endpoint authority plus path

> _Note: this issue was identified against the code base at commit `1f5ab4e59a8989d7dbac808e1536533b7e40f3d3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
Cause 1 of 1: Fn::GetAtt on an AWS::S3::Bucket resolves the bucket's domain-name attributes to the emulator's S3 endpoint authority plus a path segment instead of a DNS hostname whose leading label is the bucket.

AWS: an AWS::S3::Bucket's DomainName attribute is '<bucket-name>.s3.<dns-suffix>' and its RegionalDomainName is '<bucket-name>.s3.<region>.<dns-suffix>' — the bucket name is the first DNS label, the region is its own label, and there is no scheme, port or path. The CDK bootstrap template publishes RegionalDomainName as the toolkit stack output BucketDomainName, which this check reads and requires to start with the staging bucket's name. Recorded behavior only for the suffix.

Emulator: the output is '127.0.0.1:<port>/cdk-q<qualifier>-assets-<account>-<region>' — the path-style S3 request URL base, so the staging bucket name appears after a '/' instead of as the leading label. The host and port are environment-specific and are not the requirement; the required form is the dotted DNS host.

Why: anything that consumes this attribute as a DNS name (Route 53 alias/CNAME target, CloudFront/ELB origin domain, website endpoint, 'https://' + DomainName) gets a value that is not a host. A template whose only use of the bucket is Fn::GetAtt DomainName cannot be consumed, and the CDK toolkit stack cannot be validated at all.

Fix: the AWS::S3::Bucket resource provider's attribute resolution in the CloudFormation service must build DomainName/RegionalDomainName from the bucket name, the stack's region and the emulator's DNS suffix, not from the S3 endpoint authority and path-style prefix.

Traces: cdk-bootstrap-provisions-toolkit-and-serves-default-synth-deploy, failing on `assert domain.startswith(f"{staging_bucket}.")`.

## Evidence
Expected: BucketDomainName starts with '<staging-bucket>.' — here 'cdk-q4ef5155c7-assets-000000000000-us-west-2.'
Actual: '127.0.0.1:40913/cdk-q4ef5155c7-assets-000000000000-us-west-2' (AssertionError: "toolkit BucketDomainName '127.0.0.1:40913/cdk-q4ef5155c7-assets-000000000000-us-west-2' does not name the staging bucket 'cdk-q4ef5155c7-assets-000000000000-us-west-2'").

## Steps to Reproduce
1. Run `cdk bootstrap` against the emulator.
2. DescribeStacks on the toolkit stack (CDKToolkit) and read the BucketDomainName output.
3. Observe the value begins with the emulator host:port and carries the bucket name as a path segment.
