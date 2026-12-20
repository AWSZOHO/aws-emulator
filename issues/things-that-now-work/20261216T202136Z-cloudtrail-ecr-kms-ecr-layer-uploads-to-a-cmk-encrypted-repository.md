Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__ecr__kms.layer-upload-data-key-is-generated-under-its-own-repository-key-only
Issue-Key: cloudtrail__ecr__kms.layer-upload-data-key-is-generated-under-its-own-repository-key-only|run#16|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.kms#TrentService
Issue-Commit: db62a63a29ba7078a650bae01b9dc7103edd4af0

# ECR layer uploads to a CMK-encrypted repository generate no auditable GenerateDataKey calls

> _Note: this issue was identified against the code base at commit `db62a63a29ba7078a650bae01b9dc7103edd4af0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GenerateDataKey

## Description
Cause 1 of 1: pushing layers into a repository encrypted with a customer CMK produces no KMS GenerateDataKey record in CloudTrail, so the per-repository key scoping cannot be observed.

AWS: an ECR repository configured with KMS encryption requests a data key from its own CMK for each distinct object pushed, with an encryption context naming the repository (aws:ecr:arn = <repository ARN>); those GenerateDataKey calls are recorded in CloudTrail under eventSource kms.amazonaws.com, one key's records naming only its own repository's objects. Recorded behavior only.

Emulator: after 30s CloudTrail holds GenerateDataKey records for 0 distinct objects per repository (expected 2 for the first repository and 1 for the second), and the per-key record lists are empty for both key ARNs.

Why: a client cannot prove that each repository's layers are wrapped under that repository's key and no other — the audit evidence that key scoping is enforced does not exist.

Fix: the ECR layer-upload path's KMS data-key request (with the aws:ecr:arn encryption context) and the CloudTrail recording of those KMS calls.

Traces: cloudtrail__ecr__kms.layer-upload-data-key-is-generated-under-its-own-repository-key-only.

## Evidence
Expected: GenerateDataKey records for 2 distinct objects under the first repository's key and 1 under the second's.
Actual: "after 30 s CloudTrail holds GenerateDataKey records for {'<repo a>': 0, '<repo b>': 0} distinct objects per repository, expected 2 and 1; records per key ... {'arn:aws:kms:...:key/2d204788-...': [], 'arn:aws:kms:...:key/47ff3055-...': []}".

## Steps to Reproduce
1. Create two CMKs and two ECR repositories, each with encryptionConfiguration KMS using its own key.
2. Push two distinct layers to the first repository and one to the second.
3. Poll cloudtrail for GenerateDataKey records under each key and group by the aws:ecr:arn encryption context.
