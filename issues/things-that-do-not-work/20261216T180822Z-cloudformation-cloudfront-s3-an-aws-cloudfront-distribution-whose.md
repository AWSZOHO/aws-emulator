Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudfront__s3.deploy-distribution-origin-from-a-bucket-attribute-the-bucket-does-not-declare-rejected
Issue-Key: cloudformation__cloudfront__s3.deploy-distribution-origin-from-a-bucket-attribute-the-bucket-does-not-declare-rejected|run#21|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.s3#AmazonS3
Issue-Commit: 9b96871596662865eaed576e10decae326292b35

# cloudformation__cloudfront__s3: an AWS::CloudFront::Distribution whose origin DomainName is Fn::GetAtt Bucket.RegionalDomainName fails to create, rolling the whole stack back

> _Note: this issue was identified against the code base at commit `9b96871596662865eaed576e10decae326292b35`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a stack holding an AWS::S3::Bucket and an AWS::CloudFront::Distribution whose single origin's DomainName is {"Fn::GetAtt": ["Bucket", "RegionalDomainName"]} ends ROLLBACK_COMPLETE with the Distribution CREATE_FAILED, where AWS reaches CREATE_COMPLETE. Failing check: cloudformation__cloudfront__s3.deploy-distribution-origin-from-a-bucket-attribute-the-bucket-does-not-declare-rejected.

AWS: RegionalDomainName is a declared attribute of AWS::S3::Bucket (unlike RegionalDomain, which is not — the negative arm of this same check correctly rolls that one back), and CloudFront accepts the host it resolves to as an S3 origin DomainName. Smithy (com.amazonaws.cloudfront#Cloudfront2020_05_31) binds CreateDistribution as POST /2020-05-31/distribution with the DistributionConfig as the required httpPayload, answering HTTP 201; it models InvalidOrigin (400), InvalidArgument (400), InvalidOriginAccessIdentity (400) and InvalidHeadersForS3Origin (400) among its refusals, so a valid S3 regional domain with S3OriginConfig.OriginAccessIdentity "" is not a refusable configuration. AWS therefore provisions the distribution: the stack reaches CREATE_COMPLETE, Ref on the distribution yields its Id, ListDistributions lists exactly that one distribution for the stack's Comment, and GetDistributionConfig reports Origins.Items[0].DomainName equal to the bucket's RegionalDomainName; deleting the stack then makes GetDistribution answer NoSuchDistribution with "The specified distribution does not exist."

Emulator: the control stack ends ROLLBACK_COMPLETE. The replay records the decisive event rows [('Bucket', 'CREATE_COMPLETE'), ('Distribution', 'CREATE_FAILED'), ('Distribution', 'DELETE_COMPLETE'), ('Bucket', 'DELETE_COMPLETE'), ('<stack>', 'ROLLBACK_COMPLETE')] — the bucket provisions, then the distribution fails, so the stack rolls back and the distribution, its Id output, the listing and the origin read-back are never produced. The emulator cannot tell an attribute AWS::S3::Bucket really declares from one it does not: it fails the resource in both arms. (The failing event's ResourceStatusReason is not in the graded output, so the exact code the handler reports is not recorded here.)

Why: pointing a CloudFront origin at a bucket with Fn::GetAtt RegionalDomainName is the canonical S3-origin template; every CDK/SAM/console-generated static-site stack writes it. A client deploying it gets a rolled-back stack with no distribution instead of a working one, and worse, the emulator's verdict is identical for the genuinely invalid attribute name, so a template author cannot tell a real typo from a false rejection.

Fix: the cloudformation crate's AWS::S3::Bucket attribute resolution for Fn::GetAtt RegionalDomainName (it must resolve, not fail) together with the AWS::CloudFront::Distribution provisioning path, which must accept an S3 origin whose DomainName is that regional host with an empty S3OriginConfig.OriginAccessIdentity and reach CREATE_COMPLETE.

Relation to open issues: 20261216T112404Z-cloudformation-s3-cloudformation-aws-s3-bucket-host-name-attributes-resolve.md describes AWS::S3::Bucket host-name attribute resolution and 20261209T095855Z-cloudformation-cloudfront-s3-2-net-new-causes-a.md owns the sibling disabled-distribution check; neither carries this check's replay key (the report marks it neither ALREADY FILED nor OWNED), so it is filed here.

Traces: cloudformation__cloudfront__s3.deploy-distribution-origin-from-a-bucket-attribute-the-bucket-does-not-declare-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 3088/3434 passed (89.9%); 290 mismatched, 56 errored. The check appears under the report's `### cloudformation__cloudfront__s3` heading with no ALREADY FILED and no OWNED by marker.

[mismatch] cloudformation__cloudfront__s3.deploy-distribution-origin-from-a-bucket-attribute-the-bucket-does-not-declare-rejected
  AssertionError: control stack ended 'ROLLBACK_COMPLETE': [('Bucket', 'CREATE_COMPLETE'), ('Distribution', 'CREATE_FAILED'), ('Distribution', 'DELETE_COMPLETE'), ('Bucket', 'DELETE_COMPLETE'), ('sim2real-cfnbatt-good-<suffix>', 'ROLLBACK_COMPLETE')]

Expected: the control stack — identical to the rolled-back arm except that the origin's DomainName reads {"Fn::GetAtt": ["Bucket", "RegionalDomainName"]} instead of the undeclared "RegionalDomain" — reaches CREATE_COMPLETE; its Outputs carry Id (Ref on the Distribution) and OriginDomain (the bucket's RegionalDomainName); ListDistributions lists exactly [Id] for the stack's Comment; GetDistributionConfig reports Origins.Items[0].DomainName == OriginDomain; after DeleteStack, GetDistribution answers NoSuchDistribution 'The specified distribution does not exist.'

Actual: the Distribution resource goes CREATE_FAILED and the stack rolls back to ROLLBACK_COMPLETE, so no distribution exists, no Id output is produced and none of the subsequent reads happen. The stack name suffix shown above is a per-run value; the requirement is the CREATE_COMPLETE terminal status and the created distribution whose origin equals the bucket's RegionalDomainName. Note that the emulator rolls back BOTH arms of the check identically, so the undeclared-attribute rejection it gets right is indistinguishable from this false rejection.

## Steps to Reproduce
1. CreateStack with a template containing: an AWS::S3::Bucket (explicit BucketName, PublicAccessBlockConfiguration all true) and an AWS::CloudFront::Distribution whose DistributionConfig has Enabled=false, PriceClass=PriceClass_100, a Comment, one Origin {Id: "bucket-origin", DomainName: {"Fn::GetAtt": ["Bucket", "RegionalDomainName"]}, S3OriginConfig: {OriginAccessIdentity: ""}} and a DefaultCacheBehavior targeting that origin with ViewerProtocolPolicy "https-only"; Outputs Id = {"Ref": "Distribution"} and OriginDomain = {"Fn::GetAtt": ["Bucket", "RegionalDomainName"]}.
2. Poll DescribeStacks for a terminal status. Expect CREATE_COMPLETE; the emulator answers ROLLBACK_COMPLETE with the Distribution CREATE_FAILED.
3. Read the Outputs and call ListDistributions, expecting exactly the one distribution carrying the stack's Comment, then GetDistributionConfig and compare Origins.Items[0].DomainName to the OriginDomain output.
4. DeleteStack and expect GetDistribution on the id to answer NoSuchDistribution 'The specified distribution does not exist.'
5. For contrast, deploy the same template with the attribute spelled "RegionalDomain" (which AWS::S3::Bucket does not declare) and expect ROLLBACK_COMPLETE — the emulator answers ROLLBACK_COMPLETE for both.
6. Re-replay: cloudformation__cloudfront__s3.deploy-distribution-origin-from-a-bucket-attribute-the-bucket-does-not-declare-rejected.
