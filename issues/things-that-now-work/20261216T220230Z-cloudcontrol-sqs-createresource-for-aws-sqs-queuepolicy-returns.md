Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol__sqs.cloudcontrol-inline-queue-policy-deny-rejects-sends-until-deleted
Issue-Key: cloudcontrol__sqs.cloudcontrol-inline-queue-policy-deny-rejects-sends-until-deleted|run#16|AssertionError|assert created["Identifier"] == queue_url, (
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# cloudcontrol__sqs: CreateResource for AWS::SQS::QueuePolicy returns a random UUID as Identifier instead of the queue URL

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResource

## Description
Cause 1 of 1: Cloud Control identifies a created AWS::SQS::QueuePolicy by a freshly minted UUID rather than by the resource's primary identifier.

AWS: recorded behaviour only (Cloud Control's ProgressEvent.Identifier is the resource type's primary identifier). The primary identifier of AWS::SQS::QueuePolicy is the queue URL it is attached to, so the ProgressEvent of a successful CreateResource carries Identifier equal to that queue URL, and the same value is what GetResource/DeleteResource must be given afterwards.

Emulator: the ProgressEvent's Identifier is a UUID unrelated to the request (`350bbf81-63cd-4e94-a76e-46a881ec1b28`) instead of the queue URL that the request's DesiredState names.

Why: a client cannot address the policy it just created — GetResource/UpdateResource/DeleteResource keyed by the queue URL (the identifier AWS documents and every template and CLI example uses) will not find it, so the deny-then-delete lifecycle in the trace cannot be driven at all.

Fix: the Cloud Control CreateResource handler's identifier derivation for AWS::SQS::QueuePolicy — return the resource's primary identifier (the queue URL) in ProgressEvent.Identifier instead of a generated UUID.

Traces: cloudcontrol__sqs.cloudcontrol-inline-queue-policy-deny-rejects-sends-until-deleted.

## Evidence
Expected: created['Identifier'] == the queue URL named by the DesiredState.
Actual: AssertionError: the policy is identified as '350bbf81-63cd-4e94-a76e-46a881ec1b28', not by its queue URL.

## Steps to Reproduce
1. CreateQueue and note its QueueUrl.
2. cloudcontrol:CreateResource(TypeName='AWS::SQS::QueuePolicy', DesiredState={'Queues': [<queue url>], 'PolicyDocument': <deny-all document>}).
3. Read the resulting ProgressEvent: Identifier is a UUID, not the queue URL.
