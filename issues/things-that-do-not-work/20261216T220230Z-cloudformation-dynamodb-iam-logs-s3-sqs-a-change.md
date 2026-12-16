Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__dynamodb__iam__logs__s3__sqs.change-set-name-conflicts-flag-four-types-not-the-queue-rejected
Issue-Key: cloudformation__dynamodb__iam__logs__s3__sqs.change-set-name-conflicts-flag-four-types-not-the-queue-rejected|run#25|AssertionError|assert m and (m["count"], m["names"]) == want_reason, (
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# cloudformation__dynamodb__iam__logs__s3__sqs: a change set failed by early validation reports one generic hook/validation name instead of the per-type validation failures

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet / DescribeChangeSet

## Description
Cause 1 of 1: the StatusReason of a change set that early validation failed does not name the failed validations the way AWS does.

AWS: recorded behaviour only (DescribeChangeSet.StatusReason is free text, so the recording is the specification). When a change set names resources whose physical names already exist, CloudFormation's early validation fails the change set and the StatusReason enumerates the failed validation entries — one per conflicting resource type, with the count of failures matching the number of types flagged (here four types, not the queue).

Emulator: the StatusReason is the single generic sentence `The following hook(s)/validation failed: [AWS::EarlyValidation::ResourceExistenceCheck]. To troubleshoot Early Validation errors, use the DescribeEvents API for detailed failure information.` — one entry, naming an internal validation identifier rather than the per-type validations, so the (count, names) pair the client reads does not match the resources that actually conflict.

Why: a client reading StatusReason to learn which resources conflict (the normal CI/CD diagnosis path) learns only that 'a validation failed' and cannot tell which of its four conflicting types is at fault, nor that the queue is specifically not at fault.

Fix: the CreateChangeSet early-validation path's StatusReason composition in CloudFormation — list one failed-validation entry per conflicting resource type, with the names taken from the template's resources.

Traces: cloudformation__dynamodb__iam__logs__s3__sqs.change-set-name-conflicts-flag-four-types-not-the-queue-rejected.

## Evidence
Expected: StatusReason whose parsed (count, names) names the four conflicting resource types and not the queue.
Actual: AssertionError: StatusReason names the failed validations: 'The following hook(s)/validation failed: [AWS::EarlyValidation::ResourceExistenceCheck]. To troubleshoot Early Validation errors, use the DescribeEvents API for detailed failure information.'

## Steps to Reproduce
1. Create resources of four types (DynamoDB table, IAM role, log group, S3 bucket) plus an SQS queue out of band.
2. CreateChangeSet for a stack whose template declares the same physical names for the four types but a fresh name for the queue.
3. DescribeChangeSet and read StatusReason: it carries one generic AWS::EarlyValidation::ResourceExistenceCheck entry rather than one entry per conflicting type.
