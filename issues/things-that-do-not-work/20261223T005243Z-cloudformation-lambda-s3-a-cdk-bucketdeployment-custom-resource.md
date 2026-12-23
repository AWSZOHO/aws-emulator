Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__lambda__s3.cdk-bucket-deployment-into-a-missing-bucket-fails-and-rolls-back
Issue-Key: cloudformation__lambda__s3.cdk-bucket-deployment-into-a-missing-bucket-fails-and-rolls-back|run#15|AssertionError|assert [s for s, _ in by_type.get(False, [])] == ["CREATE_COMPLETE", "DELETE_COMPLETE"], (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: f837b5fb4f05511f5c5232286eaee7d79e22e997

# cloudformation__lambda__s3: a CDK BucketDeployment custom resource targeting a missing bucket never answers its ResponseURL — the stack fails with 'CloudFormation did not receive a response from your Custom Resource' instead of CREATE_COMPLETE

> _Note: this issue was identified against the code base at commit `f837b5fb4f05511f5c5232286eaee7d79e22e997`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause, grounded in a failing behavioural check that no open issue carries the replay key for.

Cause 1 of 1: a CDK BucketDeployment custom resource whose sibling twin targets a real bucket never completes its CREATE.
AWS: recorded behavior only for the CDK construct itself; the CloudFormation contract it rides on is documented. A custom resource's provider Lambda is invoked with a request carrying a ResponseURL, and it must PUT a response document ({Status: SUCCESS|FAILED, PhysicalResourceId, StackId, RequestId, LogicalResourceId, Data}) to that pre-signed URL. CloudFormation then records the resource's own outcome: a SUCCESS makes the resource CREATE_COMPLETE, a FAILED fails it with the provider's own Reason, and only a provider that answers NOTHING within the timeout produces the service's fallback refusal 'CloudFormation did not receive a response from your Custom Resource. Please check your logs for requestId [<request-id>]. If you are using the Python cfn-response module, you may need to update your Lambda function code so that CloudFormation can attach the updated version.' — fixed text whose only variable part is the request id. In this scenario the stack deploying INTO AN EXISTING bucket must reach CREATE_COMPLETE and then DELETE_COMPLETE when the stack is destroyed, while only the twin aimed at a missing bucket fails.
Emulator: the existing-bucket deployment reaches CREATE_FAILED carrying exactly that no-response fallback reason — got {False: [('CREATE_FAILED', 'CloudFormation did not receive a response from your Custom Resource. Please check your logs for requestId [...]. If you are using the Python cfn-response module, you may need to update your Lambda function code so that CloudFormation can attach the updated version.'), ('DELETE_COMPLETE', None)]} where ['CREATE_COMPLETE', 'DELETE_COMPLETE'] was required. The provider Lambda therefore never delivered a response to its ResponseURL: either it is never invoked, or the pre-signed ResponseURL it is handed is not served, or its PUT is not recorded against the resource.
Why: every CDK construct built on a custom resource (BucketDeployment, AwsCustomResource, the provider framework) fails to deploy, and the failure is indistinguishable from a genuinely broken provider — a client cannot tell a real custom-resource error from the platform never collecting the answer. The negative leg of the scenario (the bucket that really is missing) also loses its meaning, because both legs fail the same way.
Fix: the custom-resource path in the CreateStack/stack-execution handler — invoking the provider with a ResponseURL that the emulator actually serves, and ingesting the PUT response document to settle the resource — plus the S3 pre-signed-URL serving the ResponseURL points at. Related but NOT covering this check: open issue 20261127T225047Z-cloudformation-lambda-s3-3-net-new-causes-cdk.md, which carries the sibling cdk-bucket-deployment-copies-sources-and-removes-them-on-delete key but not this one.
Traces: cloudformation__lambda__s3.cdk-bucket-deployment-into-a-missing-bucket-fails-and-rolls-back.

## Evidence
Expected: the two stacks in the scenario split by target — the deployment into the real bucket completes and then rolls back cleanly, i.e. the status pairs for that twin are ['CREATE_COMPLETE', 'DELETE_COMPLETE'].
Actual (AssertionError at check_cloudformation__lambda__s3_cdk_bucket_deployment_into_a_missing_bucket_fails_and_rolls_back.py line 54): "the deployment into the real bucket must complete and roll back, got {False: [('CREATE_FAILED', 'CloudFormation did not receive a response from your Custom Resource. Please check your logs for requestId [aaf63ff1-0acc-232b-6da5-9c5e0d39e426]. If you are using the Python cfn-response module, you may need to update your Lambda function code so that CloudFormation can attach the updated version.'), ('DELETE_COMPLETE', None)]}". The request id in that message is a per-run value; the fixed text around it is the service's no-response fallback, which is the proof that nothing was ever PUT to the ResponseURL.

## Steps to Reproduce
1. Build the emulator from this checkout and boot it.
2. Synthesize a CDK app with two stacks, each declaring an s3deploy.BucketDeployment: one aimed at a bucket that exists, one aimed at a bucket that does not.
3. cdk deploy both stacks against the emulator's endpoint and poll DescribeStackEvents / DescribeStacks for each stack's resource statuses.
4. Observe that the stack aimed at the EXISTING bucket reaches CREATE_FAILED with the 'CloudFormation did not receive a response from your Custom Resource...' reason rather than CREATE_COMPLETE, then destroy the stacks and observe DELETE_COMPLETE.
