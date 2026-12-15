Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__docdb__dynamodb__ecs__elbv2__firehose__lambda__rds.cdk-nine-stack-estate-delivery-stream-echoes-buffering-hints
Issue-Key: cloudformation__docdb__dynamodb__ecs__elbv2__firehose__lambda__rds.cdk-nine-stack-estate-delivery-stream-echoes-buffering-hints|_run_cli#14|AssertionError|assert result.returncode == 0, (
Issue-Finder-Service: com.amazonaws.docdb#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.docdb#AmazonRDSv19 com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.firehose#Firehose_20150804 com.amazonaws.lambda#AWSGirApiService com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 26fd861b1dee283b2ea257bd1bd4c1b10781e598

# cloudformation__docdb__dynamodb__ecs__elbv2__firehose__lambda__rds: the nine-stack CDK estate cannot deploy — the Custom::S3AutoDeleteObjects provider's response never reaches CloudFormation, so the S3Storage stack fails with "CloudFormation did not receive a response from your Custom Resource"

> _Note: this issue was identified against the code base at commit `26fd861b1dee283b2ea257bd1bd4c1b10781e598`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause for this service heading.

Cause 1 of 1: a Lambda-backed CloudFormation custom resource (CDK's auto-delete-objects provider, type Custom::S3AutoDeleteObjects) never reaches a terminal state, because the provider's response document never reaches the stack engine. `cdk deploy --all` of the nine-stack estate therefore exits 1 and the S3Storage stack never becomes CREATE_COMPLETE, so none of the estate's later assertions (including the delivery stream's buffering hints, which is what this check grades) are ever reached.

AWS: recorded behavior only — the CloudFormation Smithy model describes none of the custom-resource response protocol (CreateStack's input/output and its four modeled errors, AlreadyExistsException / InsufficientCapabilitiesException / LimitExceededException / TokenAlreadyExistsException, say nothing about resource providers). The recorded behavior is: CloudFormation invokes the provider Lambda named by the custom resource's ServiceToken with the custom-resource request (RequestType Create/Update/Delete, ResponseURL, StackId, RequestId, LogicalResourceId), the provider signals completion by PUTting a SUCCESS or FAILED response document to that pre-signed ResponseURL, and CloudFormation consumes it to drive the resource to CREATE_COMPLETE / CREATE_FAILED (and the matching UPDATE_*/DELETE_* states). On real AWS every stack in this estate reaches CREATE_COMPLETE and `cdk deploy --all --require-approval never` exits 0. The sentence CloudFormation emits as the resource's ResourceStatusReason when no response arrives within the timeout is fixed text apart from one variable part, the request id: `CloudFormation did not receive a response from your Custom Resource. Please check your logs for requestId [<requestId>]. If you are using the Python cfn-response module, you may need to update your Lambda function code so that CloudFormation can attach the updated version.` — and on AWS it is not emitted for this estate at all, because the provider does respond.

Emulator: no response is ever collected. The S3Storage stack's resource `orders-archive-bucket/AutoDeleteObjectsCustomResource/Default (Custom::S3AutoDeleteObjects ...)` hangs and then fails with exactly that no-response reason, the stack ends `failed to deploy`, and the CDK CLI raises DeploymentError and exits 1 instead of 0. Either the provider function is never invoked with the custom-resource request, or the ResponseURL handed to it is not accepted / not read back by the stack engine. The generated bucket, stack, function and request-id names in the recorded output are per-run values and are not part of the requirement; the requirement is that the resource reaches a terminal status from the provider's response and the deploy exits 0.

Why: every CDK construct built on a custom resource is unusable against this emulator, and here that blocks a whole nine-stack estate from provisioning — a client gets neither a successful stack nor a clean failure, just a timeout-then-nonzero-exit, and `s3.Bucket(autoDeleteObjects: true)`, which CDK emits for any bucket with RemovalPolicy.DESTROY, is enough to break a deploy. Downstream, nothing in the estate (Firehose buffering hints, the ALB service, the Athena workgroup) can be exercised at all.

Fix: CloudFormation's custom-resource provider dispatch and response-collection path — the invocation of the provider Lambda named by ServiceToken with the Create/Update/Delete request, the pre-signed ResponseURL endpoint that accepts the provider's SUCCESS/FAILED document, and the stack engine's consumption of it to transition the resource and the stack (including on the Delete request, so `cdk destroy --all` can also terminate).

Related open issues report custom-resource breakage under OTHER service headings and for other provider types (20261117T115047Z-cloudformation-ecr-iam-logs-s3-ssm-sts-2.md for Custom::CloudWatchLogsResourcePolicy / Custom::CDKBucketDeployment, 20261108T043811Z-cloudformation-s3-a-lambda-backed-cloudformation-custom-resource-never-completes.md for Custom::CDKBucketDeployment, 20261213T055745Z-athena-codebuild-dynamodb-ec2-ecs-kinesi-...-r4.md, 20261127T221043Z-cloudformation-lambda-stepfunctions-2-causes-the-cdk-provider.md). None of them covers this service heading, this check, or the Custom::S3AutoDeleteObjects provider.

Traces: cloudformation__docdb__dynamodb__ecs__elbv2__firehose__lambda__rds.cdk-nine-stack-estate-delivery-stream-echoes-buffering-hints.

## Evidence
Cause 1 — check cloudformation__docdb__dynamodb__ecs__elbv2__firehose__lambda__rds.cdk-nine-stack-estate-delivery-stream-echoes-buffering-hints [mismatch]:

  AssertionError: `cdk deploy --all` exited 1, expected 0; output tail:
    "\u274c  <prefix>-S3Storage failed to deploy
     DeploymentError: Resource updates failed:
     <prefix>-S3Storage/orders-archive-bucket/AutoDeleteObjectsCustomResource/Default  (Custom::S3AutoDeleteObjects ordersarchivebucketAutoDeleteObjectsCustomResource<suffix>)
       CloudFormation did not receive a response from your Custom Resource. Please check your logs for requestId
       [<requestId>]. If you are using the Python cfn-response module, you may need to update your
       Lambda function code so that CloudFormation can attach the updated version."

Expected (AWS): `cdk deploy --all --require-approval never --concurrency 5` exits 0; DescribeStacks reports StackStatus CREATE_COMPLETE for all nine stacks, including <prefix>-S3Storage, because the Custom::S3AutoDeleteObjects provider PUTs a SUCCESS document to its ResponseURL and the resource becomes CREATE_COMPLETE.

Actual (emulator): the Custom::S3AutoDeleteObjects resource never leaves CREATE_IN_PROGRESS until the no-response timeout, the stack fails, and the CLI exits 1. The check never reaches its graded assertion (_assert_delivery_stream_buffers_into_bucket: DescribeDeliveryStream must echo IntervalInSeconds 60 / SizeInMBs 1 and CompressionFormat GZIP).

Fixed text vs variable parts of the diverging reason: the fixed text is "CloudFormation did not receive a response from your Custom Resource. Please check your logs for requestId [" ... "]. If you are using the Python cfn-response module, you may need to update your Lambda function code so that CloudFormation can attach the updated version."; the only variable part is the request id, taken from the custom-resource request. The stack prefix, bucket/function names, logical-id suffix and request id in the output above are per-run values, not requirements — on AWS this reason is not emitted for this estate at all.

## Steps to Reproduce
1. Point the CDK CLI at the emulator (us-east-1) and bootstrap with a custom qualifier.
2. Synth the nine-stack estate app (AccessRoles, Networking, S3Storage, Monitoring, Database, LambdaMisc, ECS, ComputeEC2, DocDBAthenaNLB). The S3Storage stack declares an s3.Bucket ("orders-archive-bucket") with RemovalPolicy.DESTROY and autoDeleteObjects: true, which CDK emits as a Custom::S3AutoDeleteObjects custom resource backed by a CustomS3AutoDeleteObjects Lambda provider.
3. Run `cdk deploy --all --require-approval never --concurrency 5 --ci --no-version-reporting --no-notices`.
4. Expected: exit 0, and cloudformation.describe_stacks(StackName='<prefix>-S3Storage')['Stacks'][0]['StackStatus'] == 'CREATE_COMPLETE'.
   Actual: exit 1 with DeploymentError "Resource updates failed: ... (Custom::S3AutoDeleteObjects ...) CloudFormation did not receive a response from your Custom Resource. Please check your logs for requestId [...]", and the stack never reaches CREATE_COMPLETE.
5. Minimal repro: any single-stack app containing one `new s3.Bucket(this, 'b', { removalPolicy: RemovalPolicy.DESTROY, autoDeleteObjects: true })` reproduces it.
