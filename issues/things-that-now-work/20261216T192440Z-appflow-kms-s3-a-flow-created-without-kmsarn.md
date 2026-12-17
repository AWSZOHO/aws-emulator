Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appflow__kms__s3.flow-destination-objects-encrypted-under-flow-key
Issue-Key: appflow__kms__s3.flow-destination-objects-encrypted-under-flow-key|run#18|AssertionError|assert managed_arn == aws_key["Arn"], (
Issue-Finder-Service: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Trace-Services: com.amazonaws.appflow#SandstoneConfigurationServiceLambda com.amazonaws.kms#TrentService com.amazonaws.s3#AmazonS3
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# appflow__kms__s3: a flow created without kmsArn reports a minted key ARN that alias/aws/appflow does not resolve to

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeFlow

## Description
AWS: 'This is required if you do not want to use the Amazon AppFlow-managed KMS key. If you don't provide anything here, Amazon AppFlow uses the Amazon AppFlow-managed KMS key' (Smithy: CreateFlowRequest.kmsArn, KMSArn len 20..2048 pattern ^arn:aws:kms:.*:[0-9]+:). So a flow created with no kmsArn reports, on DescribeFlow, the ARN of the account's AWS-managed AppFlow key — the very key kms:DescribeKey(KeyId='alias/aws/appflow') resolves to, whose KeyMetadata.KeyManager is 'AWS'. The two reads must name the same key ARN; the ARN's own key id is per-account and is not part of the requirement.
Emulator: DescribeFlow reports a kmsArn the KMS emulator does not resolve alias/aws/appflow to. src/state.rs kms_key_arn() mints one key id ONCE per account for the managed key and reports arn:aws:kms:<region>:<account>:key/<minted id>, but no AWS-managed key under the alias alias/aws/appflow exists in the KMS store for it, so the flow's reported key and the alias name different keys (or the alias names none).
Why: a client that resolves alias/aws/appflow to find which key protects its unencrypted-by-choice flows — to read the key policy, check KeyManager, or verify that destination objects are encrypted under that key — gets a key ARN that does not match the one the flow reports, and the two views of 'the AppFlow-managed key' cannot be joined.
Fix: the managed-key seam in src/state.rs (kms_key_arn / managed_kms_key_arn) should resolve the account's AWS-managed AppFlow key through the KMS emulator's alias alias/aws/appflow — creating it as an AWS-managed key (KeyManager 'AWS') under that alias — rather than minting an ARN AppFlow alone knows.
Traces: appflow__kms__s3.flow-destination-objects-encrypted-under-flow-key.

## Evidence
Check appflow__kms__s3.flow-destination-objects-encrypted-under-flow-key: 'AssertionError: a flow created without kmsArn does not report the key alias/aws/appflow resolves to' — the check compares DescribeFlow(flowName=<flow created with no kmsArn>).kmsArn with kms.describe_key(KeyId='alias/aws/appflow')['KeyMetadata']['Arn'] and expects them equal, and KeyManager == 'AWS'.

## Steps to Reproduce
1. CreateFlow an on-demand S3-to-S3 flow WITHOUT kmsArn.
2. DescribeFlow that flow and note kmsArn.
3. kms:DescribeKey with KeyId='alias/aws/appflow' and compare KeyMetadata.Arn with step 2's kmsArn (and check KeyManager == 'AWS') — they differ.
