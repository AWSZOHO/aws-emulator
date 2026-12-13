Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys
Issue-Key: athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys|_run_cli#13|AssertionError|assert result.returncode == 0, (
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.rds#AmazonRDSv19 com.amazonaws.route53#AWSDnsV20130401 com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS com.amazonaws.ssm#AmazonSSM
Issue-Commit: fb9ada0e8c1e47c1cf8b000d5fa503a0a516d228

# athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm: the two-region CDK storage estate still cannot deploy — a Custom::CDKBucketDeployment custom resource never sends its response, so CloudFormation fails the stack with "did not receive a response from your Custom Resource"

> _Note: this issue was identified against the code base at commit `fb9ada0e8c1e47c1cf8b000d5fa503a0a516d228`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
THIS BUNDLE CONTAINS 1 CAUSE.

Cause 1 of 1: a CloudFormation custom resource backed by a Lambda function (the CDK `BucketDeployment` construct's Custom::CDKBucketDeployment) never delivers a response to its pre-signed CloudFormation callback, so the resource stalls and the stack fails. `cdk deploy --all` exits 1 and the whole storage estate (and its serve/destroy phases) is unreachable.
Failing check ids: athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm.cdk-storage-estate-two-regions-serves-and-destroys.
AWS: recorded behavior only (the custom-resource protocol is not in a Smithy model): CloudFormation invokes the custom resource's service token (a Lambda function) asynchronously with the Create/Update/Delete event, including ResponseURL, and the resource provider is expected to PUT a SUCCESS/FAILED response document to that URL; CloudFormation then settles the resource. For a CDK app whose stacks include an `s3deploy.BucketDeployment`, `cdk deploy --all` provisions every stack and exits 0, the Custom::CDKBucketDeployment resource reaching CREATE_COMPLETE once its provider function has responded.
Emulator: the deploy reaches the DevBucket stack and fails it. CloudFormation reports, for the resource `sim2real-ds-<id>-DevBucket/S3DeployFile/CustomResource/Default (Custom::CDKBucketDeployment S3DeployFileCustomResource332DDD49)`: `CloudFormation did not receive a response from your Custom Resource. Please check your logs for requestId [<request id>]. If you are using the Python cfn-response module, you may need to update your Lambda function code so that CloudFormation can attach the updated version.` The stack is then rolled back and `cdk deploy --all` exits 1 (`DeploymentError: Resource updates failed`). The stack/resource ids and the request id in the output are per-run generated values; the requirement is that a custom resource whose provider function is invoked settles on the provider's response.
Why: every CloudFormation/CDK app that uses a custom resource — BucketDeployment, AwsCustomResource, custom_resources.Provider, cfn-response handlers — fails to deploy; nothing behind the deploy (the estate serving traffic, and the destroy phase) can be exercised, so a user of the emulator cannot deploy ordinary CDK applications.
Fix: the CloudFormation custom-resource provider path — the asynchronous invoke of the service-token Lambda, the ResponseURL endpoint that must accept the provider's PUT, and the resource's completion from that response (plus the Lambda runtime the bundled CDK provider handler runs on). Hypothesis: the provider function is invoked but faults before responding, or the pre-signed ResponseURL it is handed is not served, so no response is ever recorded; the emulator's own logs for that requestId would distinguish the two. Related: the FIXED issue 20261211T223358Z-athena-codebuild-dynamodb-ec2-ecs-kinesi-the-cdk-storage-estate-cannot-deploy-ssm-serves.md removed the earlier blocker for this same check (no AWS-owned /aws/service/* SSM parameter); the deploy now proceeds further and fails on this different cause, which no open issue carries. The open issue 20261115T010844Z-cloudformation-dynamodb-lambda-a-custom-resources-provider-whose.md is about a custom_resources.Provider whose isComplete handler never reports done and does not carry this check id.

Traces: the failing check id above, as the example.

## Evidence
Behavioral suite replay: athena__codebuild__dynamodb__ec2__ecs__kinesis__rds__route53__s3__sqs__ssm 0/1 (0%).

Expected: `cdk deploy --all` of the two-region storage app exits 0 and every stack reaches CREATE_COMPLETE, after which the check serves and destroys the estate.
Actual: AssertionError "`cdk deploy --all` exited 1, expected 0". Output tail: `❌  sim2real-ds-<id>-DevBucket failed to deploy` / `‣ DeploymentError: Resource updates failed:` / `sim2real-ds-<id>-DevBucket/S3DeployFile/CustomResource/Default  (Custom::CDKBucketDeployment S3DeployFileCustomResource332DDD49)` / `CloudFormation did not receive a response from your Custom Resource. Please check your logs for requestId [<request id>]. If you are using the Python cfn-response module, you may need to update your Lambda function code so that CloudFormation can attach the updated version.` (stack-name suffix and request id are per-run values). The remaining output is CDK construct annotations (ECS circuit-breaker / minHealthyPercent warnings), not failures.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Synthesize and deploy a CDK app containing an s3deploy.BucketDeployment (the suite's two-region storage estate): `cdk deploy --all`.
3. Observe the DevBucket stack fail on the Custom::CDKBucketDeployment resource with "CloudFormation did not receive a response from your Custom Resource", and `cdk deploy --all` exiting 1.
4. Expected: the custom resource's provider Lambda is invoked, PUTs its SUCCESS document to the ResponseURL CloudFormation handed it, the resource reaches CREATE_COMPLETE and the deploy exits 0.
5. Or replay the check id in trace_ids.
