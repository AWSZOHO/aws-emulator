Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudfront__s3.deploy-distribution-oac-s3-origin-also-naming-an-origin-access-identity-rejected cloudformation__cloudfront__s3.deploy-distribution-oac-s3-origin-with-empty-s3originconfig-stores-empty-origin-access-identity
Issue-Key: cloudformation__cloudfront__s3.deploy-distribution-oac-s3-origin-also-naming-an-origin-access-identity-rejected|run#12|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__cloudfront__s3.deploy-distribution-oac-s3-origin-with-empty-s3originconfig-stores-empty-origin-access-identity|run#11|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.s3#AmazonS3
Issue-Commit: 52bd24759de4ffb5143a7c74fcd8724d6d6a62e2

# cloudformation: an AWS::CloudFront::Distribution with an OAC-bound S3 origin always CREATE_FAILEDs and rolls the stack back

> _Note: this issue was identified against the code base at commit `52bd24759de4ffb5143a7c74fcd8724d6d6a62e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CloudFormation stack whose AWS::CloudFront::Distribution declares an S3 origin bound to an Origin Access Control cannot be created at all.
AWS: recorded behavior only — an AWS::CloudFront::Distribution whose origin carries `OriginAccessControlId` (with an empty `S3OriginConfig`, with an explicit empty `OriginAccessIdentity`, or with none of the two) reaches CREATE_COMPLETE; the distribution then reads back with the OAC bound and with `S3OriginConfig.OriginAccessIdentity` stored as the empty string. Only the combination of an OAC *and* a non-empty origin-access-identity on the same origin is refused, and that refusal is a resource-level CREATE_FAILED on the Distribution alone.
Emulator: every Distribution in these stacks ends CREATE_FAILED and the whole stack ends ROLLBACK_COMPLETE, including the control stacks that declare only the valid OAC origin. The sibling resources (Bucket, Oac, Oai) all reach CREATE_COMPLETE, so the failure is confined to the Distribution resource's create.
Why: no CDK/CloudFormation estate that fronts a private S3 bucket with an OAC — the current AWS-recommended pattern — can be deployed, and the two refusal boundaries this pair of checks probes (OAC+OAI together rejected; OAC with empty S3OriginConfig accepted and stored with an empty OriginAccessIdentity) are unobservable because even the accepted shape fails.
Fix: the AWS::CloudFront::Distribution resource handler's create path (its mapping of `Origins[].OriginAccessControlId` / `S3OriginConfig` onto CreateDistribution), and the validation that distinguishes the OAC+OAI conflict from the accepted OAC-only shape.
Traces: the two checks below; both report the Distribution as the only CREATE_FAILED resource.

## Evidence
cloudformation__cloudfront__s3.deploy-distribution-oac-s3-origin-also-naming-an-origin-access-identity-rejected — `AssertionError: control stack ended 'ROLLBACK_COMPLETE': [('Oai','CREATE_COMPLETE'),('Oac','CREATE_COMPLETE'),('Bucket','CREATE_COMPLETE'),('Distribution','CREATE_FAILED'),('Distribution','DELETE_COMPLETE'),...]` — the CONTROL stack (the one AWS accepts) rolled back.
cloudformation__cloudfront__s3.deploy-distribution-oac-s3-origin-with-empty-s3originconfig-stores-empty-origin-access-identity — `AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Oac','CREATE_COMPLETE'),('Bucket','CREATE_COMPLETE'),('ExplicitDistribution','CREATE_FAILED'),('BareDistribution','CREATE_FAILED'),...]` — both distribution shapes failed.
Expected in both: CREATE_COMPLETE for the stack and for the OAC-only distribution(s).

## Steps to Reproduce
1. CreateStack with an AWS::S3::Bucket, an AWS::CloudFront::OriginAccessControl, and an AWS::CloudFront::Distribution whose single origin names the bucket's regional domain plus `OriginAccessControlId: !GetAtt Oac.Id` and an empty `S3OriginConfig: {}`.
2. Poll DescribeStacks / DescribeStackEvents: the Distribution reports CREATE_FAILED and the stack ends ROLLBACK_COMPLETE.
3. Repeat with `S3OriginConfig: {OriginAccessIdentity: ''}` and with no S3OriginConfig at all — same result.
