Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ecr__iam__s3__ssm__sts.cdk-bootstrap-add-tags-propagate-to-toolkit-resources-and-survive-a-tagless-re-bootstrap cloudformation__ecr__iam__s3__ssm__sts.cdk-bootstrap-customized-vendor-template-does-not-overwrite-the-default-toolkit cloudformation__ecr__iam__s3__ssm__sts.cdk-bootstrap-deploy-role-refuses-an-external-id-unless-the-protection-is-off cloudformation__ecr__iam__s3__ssm__sts.cdk-bootstrap-dumped-template-with-an-added-output-deploys-as-the-toolkit cloudformation__ecr__iam__s3__ssm__sts.cdk-bootstrap-re-bootstrap-after-stack-deletion-imports-the-retained-staging-bucket cloudformation__ecr__iam__s3__ssm__sts.cdk-bootstrap-re-bootstrap-with-a-new-tag-value-updates-every-toolkit-resource-in-place
Issue-Key: cloudformation__ecr__iam__s3__ssm__sts.cdk-bootstrap-add-tags-propagate-to-toolkit-resources-and-survive-a-tagless-re-bootstrap|_assert_bucket_domain#10|AssertionError|assert domain.startswith(labels), (
Issue-Key: cloudformation__ecr__iam__s3__ssm__sts.cdk-bootstrap-customized-vendor-template-does-not-overwrite-the-default-toolkit|_assert_bucket_domain#28|AssertionError|assert domain.startswith(labels), (
Issue-Key: cloudformation__ecr__iam__s3__ssm__sts.cdk-bootstrap-deploy-role-refuses-an-external-id-unless-the-protection-is-off|_assert_bucket_domain#19|AssertionError|assert domain.startswith(labels), (
Issue-Key: cloudformation__ecr__iam__s3__ssm__sts.cdk-bootstrap-dumped-template-with-an-added-output-deploys-as-the-toolkit|_assert_bucket_domain#19|AssertionError|assert domain.startswith(labels), (
Issue-Key: cloudformation__ecr__iam__s3__ssm__sts.cdk-bootstrap-re-bootstrap-after-stack-deletion-imports-the-retained-staging-bucket|_assert_bucket_domain#15|AssertionError|assert domain.startswith(labels), (
Issue-Key: cloudformation__ecr__iam__s3__ssm__sts.cdk-bootstrap-re-bootstrap-with-a-new-tag-value-updates-every-toolkit-resource-in-place|_assert_bucket_domain#12|AssertionError|assert domain.startswith(labels), (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.s3#AmazonS3 com.amazonaws.ssm#AmazonSSM com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 1f5ab4e59a8989d7dbac808e1536533b7e40f3d3

# cloudformation__ecr__iam__s3__ssm__sts: the toolkit stack's BucketDomainName output is an '<endpoint-host>:<port>/<bucket>' URL base, not the bucket's DNS host

> _Note: this issue was identified against the code base at commit `1f5ab4e59a8989d7dbac808e1536533b7e40f3d3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
Cause 1 of 1: Fn::GetAtt on an AWS::S3::Bucket resolves the bucket's domain-name attributes to the emulator's S3 endpoint authority plus a path segment instead of a DNS hostname.

AWS: an AWS::S3::Bucket's DomainName attribute is '<bucket-name>.s3.<dns-suffix>' and its RegionalDomainName is '<bucket-name>.s3.<region>.<dns-suffix>'. The bucket name is the LEADING DNS label, the region is its own label, and the value has no scheme, no port and no path. The CDK bootstrap template publishes RegionalDomainName verbatim as the toolkit stack output BucketDomainName, which is what these checks read. Recorded behavior only for the suffix: the checks require only the prefix '<bucket>.s3.<region>.' and leave the domain suffix free.

Emulator: DescribeStacks returns BucketDomainName as '127.0.0.1:<port>/cdk-q<qualifier>-assets-<account>-<region>' — the path-style S3 request URL base (authority with port, '/', bucket name). The host and port themselves are environment-specific and are not the requirement; the required form is a dotted DNS host whose first label is the bucket name, followed by 's3' and the region.

Why: consumers treat this attribute as a DNS name (Route 53 alias/CNAME targets, CloudFront/ELB origin domains, website endpoints, 'https://' + DomainName URL construction). A value containing a port and a '/' is not a host, so those consumers either reject it or build a doubled authority. Any template reading Bucket.RegionalDomainName — which every CDK bootstrap does — cannot be consumed, and all CDK-based estate checks fail as soon as they verify the toolkit outputs.

Fix: the attribute resolution of the AWS::S3::Bucket resource provider in the CloudFormation service must compose DomainName/RegionalDomainName (and WebsiteURL/DualStackDomainName) from the bucket name, the stack's region and the emulator's DNS suffix, instead of echoing the S3 endpoint authority and path-style prefix. Serving path-style on the wire is unaffected.

Traces: the six cdk-bootstrap checks of this service, each failing in _assert_bucket_domain on `assert domain.startswith(labels)`.

## Evidence
Expected: 'cdk-q8895b6adc-assets-000000000000-us-west-2.s3.us-west-2.<domain>'.
Actual: '127.0.0.1:38913/cdk-q8895b6adc-assets-000000000000-us-west-2' (AssertionError: "toolkit output BucketDomainName is '127.0.0.1:38913/cdk-q8895b6adc-assets-000000000000-us-west-2', expected the host cdk-q8895b6adc-assets-000000000000-us-west-2.s3.us-west-2.<domain>").
All six checks of this service report the identical form, differing only in bucket name and port.

## Steps to Reproduce
1. Run `cdk bootstrap` (or deploy any stack with an AWS::S3::Bucket and an output Value: !GetAtt TheBucket.RegionalDomainName).
2. DescribeStacks the toolkit stack and read the BucketDomainName output.
3. Observe '<emulator-host>:<port>/<bucket-name>' instead of a DNS host whose leading label is the bucket name.
