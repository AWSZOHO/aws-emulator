Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3__s3tables.deploy-bucket-v1-metadata-table-configuration-refused-and-rolled-back
Issue-Key: cloudformation__s3__s3tables.deploy-bucket-v1-metadata-table-configuration-refused-and-rolled-back|run#23|AssertionError|assert status == "ROLLBACK_COMPLETE", (
Issue-Finder-Service: com.amazonaws.s3tables#S3TableBuckets
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3 com.amazonaws.s3tables#S3TableBuckets
Issue-Commit: 13c2401b214af345850673f5aff6c95fe05295cb

# cloudformation__s3__s3tables: an AWS::S3::Bucket whose MetadataTableConfiguration names a customer-managed table bucket is created instead of failing in its handler and rolling back

> _Note: this issue was identified against the code base at commit `13c2401b214af345850673f5aff6c95fe05295cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One root cause, grounded in the single failing cloudformation__s3__s3tables check.

Cause 1 of 1: the V1 metadata-table configuration (AWS::S3::Bucket Properties.MetadataTableConfiguration.S3TablesDestination) is accepted for a customer-managed S3 Tables table bucket, so the stack reaches CREATE_COMPLETE where AWS fails the resource and rolls the stack back. Failing check id: cloudformation__s3__s3tables.deploy-bucket-v1-metadata-table-configuration-refused-and-rolled-back.
AWS: recorded behavior only for the refusal itself (the CloudFormation Smithy model carries no per-resource property rules; the restriction is documented at https://docs.aws.amazon.com/AmazonS3/latest/userguide/metadata-tables-restrictions.html — an S3 metadata table lives only in the AWS managed table bucket, never in a table bucket the customer created). AWS does NOT reject this template in early validation: DescribeEvents reports no VALIDATION_ERROR OperationEvent for it. The S3 bucket resource handler fails at create time, so DescribeStackEvents carries a CREATE_FAILED event for the bucket's logical id whose ResourceStatusReason has the resource-handler form — fixed text 'Resource handler returned message: "<message>" (RequestToken: <uuid>, HandlerErrorCode: <code>)', where the inner message, the request token and the handler error code are the per-run/variable parts — and the stack ends in ROLLBACK_COMPLETE. Rollback leaves nothing behind: ListBuckets does not list the refused bucket name, HeadBucket on it answers 404 "Not Found", and the destination table bucket gains no namespace and no table.
Emulator: the same template deploys clean. The check's positive control (the destination table bucket plus a twin AWS::S3::Bucket WITHOUT the property) reaches CREATE_COMPLETE as it should, and then the V1-metadata stack also reaches CREATE_COMPLETE with decisive events [('Source','CREATE_COMPLETE'), ('<stack name>','CREATE_COMPLETE')] — no CREATE_FAILED for the bucket, no resource-handler reason, no rollback. The bucket is created and the restricted MetadataTableConfiguration is silently ignored or accepted.
Why: a template that AWS refuses deploys here, so the divergence only shows up in the real account — the opposite of what an emulator is for. A client gets a bucket it believes has a metadata table in its own table bucket (and may then look for the GetAtt MetadataTableConfiguration.S3TablesDestination.TableArn output), while in AWS the deploy fails and the stack rolls back; any pipeline that tests its templates against the emulator passes and then breaks at deploy time.
Fix: the CloudFormation resource handler for AWS::S3::Bucket (its property validation for MetadataTableConfiguration.S3TablesDestination) — a destination TableBucketArn naming a customer-created table bucket must fail the resource at create time with a resource-handler failure reason, which the stack engine then turns into CREATE_FAILED for that logical id followed by rollback to ROLLBACK_COMPLETE, with no bucket left under the refused name; it must NOT be refused by early validation (no VALIDATION_ERROR OperationEvent).
Traces: cloudformation__s3__s3tables.deploy-bucket-v1-metadata-table-configuration-refused-and-rolled-back (the second CreateStack, whose template is the twin bucket plus MetadataTableConfiguration.S3TablesDestination{TableBucketArn=<the control stack's table bucket Ref>, TableName="object_journal"}). Related but distinct open issues on the same resource family: 20261115T014715Z-cloudformation-s3tables-an-aws-s3tables-table-in-a.md and 20261130T220915Z-cloudformation-s3tables-2-net-new-causes-describeevents-emits.md; neither covers the V1 metadata-table configuration refusal and neither lists this check.

## Evidence
Expected (AWS): CreateStack with a single AWS::S3::Bucket whose Properties.MetadataTableConfiguration.S3TablesDestination names a customer-created table bucket ends with StackStatus ROLLBACK_COMPLETE; DescribeEvents has no VALIDATION_ERROR OperationEvent; DescribeStackEvents has a CREATE_FAILED event for logical id "Source" whose ResourceStatusReason matches 'Resource handler returned message: "<message>" (RequestToken: <uuid>, HandlerErrorCode: <code>)'; afterwards ListBuckets does not list the bucket, HeadBucket answers 404 "Not Found", and ListNamespaces/ListTables on the destination table bucket are both empty.

Actual (emulator): the stack ends CREATE_COMPLETE —
  AssertionError: V1 metadata stack ended 'CREATE_COMPLETE': [('Source', 'CREATE_COMPLETE'), ('sim2real-v1meta-src-<id>', 'CREATE_COMPLETE')]
No CREATE_FAILED event, no resource-handler reason and no rollback; the bucket is created with the restricted metadata-table configuration accepted.

## Steps to Reproduce
1. CreateStack with a template holding Destination: AWS::S3Tables::TableBucket {TableBucketName: <tb-name>} and Source: AWS::S3::Bucket {BucketName: <ok-name>, Tags:[{Key: metadata-source, Value: <ok-name>}]}, with Outputs Ref Destination and Ref Source. Wait for CREATE_COMPLETE and take the table bucket ARN from the Destination output (positive control; this already passes).
2. CreateStack a second stack whose template holds only Source: AWS::S3::Bucket {BucketName: <no-name>, Tags:[{Key: metadata-source, Value: <no-name>}], MetadataTableConfiguration: {S3TablesDestination: {TableBucketArn: <the ARN from step 1>, TableName: "object_journal"}}} with Output Fn::GetAtt [Source, "MetadataTableConfiguration.S3TablesDestination.TableArn"].
3. Poll DescribeStacks by StackId until a terminal status. The emulator reports CREATE_COMPLETE; AWS reports ROLLBACK_COMPLETE after a CREATE_FAILED resource-handler failure on "Source".
4. Call DescribeStackEvents for that stack and look for a CREATE_FAILED event on logical id "Source" with a 'Resource handler returned message: "..." (RequestToken: ..., HandlerErrorCode: ...)' reason — the emulator has none — and DescribeEvents for VALIDATION_ERROR OperationEvents, of which there must be none.
5. Confirm ListBuckets/HeadBucket show no bucket under <no-name> and that the destination table bucket holds no namespace and no table.
