Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-list-conflicting-aliases-max-items-bound
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-list-conflicting-aliases-max-items-bound cloudfront-connection-function-kvs-arn-length-bound cloudfront-get-public-key-wrong-resource-type-id-rejected cloudfront-lambda-association-event-type-enum
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|ListConflictingAliases|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudfront|ListConflictingAliases|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|CreateConnectionFunction|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|GetPublicKey|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|CreateDistributionWithTags|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: f505a4f5087a7113b3837e23ea265afd6823d384

# CloudFront argument refusals answer the wrong error Code and non-AWS messages

> _Note: this issue was identified against the code base at commit `f505a4f5087a7113b3837e23ea265afd6823d384`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListConflictingAliases

## Description
Four CloudFront refusals return the right HTTP status but not AWS's error Code and/or message. The status, the Code and the message text are all requirements; only the request-id in the envelope is a per-run value.

Cause 1 of 4: ListConflictingAliases rejects an out-of-range MaxItems with Code MalformedXML and a Smithy-style constraint message instead of InvalidArgument with AWS's fixed text.
AWS: Smithy ListConflictingAliases (GET /2020-05-31/conflicting-alias) models InvalidArgument (httpError 400) and bounds MaxItems with @range max 100. The recording is 400 with Error.Code 'InvalidArgument', Type 'Sender' and the fixed message 'MaxItems must be a non-zero positive integer.' (no variable parts).
Emulator: 400 with Error.Code 'MalformedXML' and message "1 validation error detected: Value '101' at 'maxItems' failed to satisfy constraint: Member must have value less than or equal to 100".
Why: MalformedXML is not in the operation's modeled error set, so an SDK cannot map it to a modeled exception and retry/except logic keyed on InvalidArgument never fires; the message also leaks a validation dialect CloudFront does not use for this parameter.
Fix: the ListConflictingAliases input validation in the cloudfront service crate must raise InvalidArgument with that fixed message for a MaxItems outside 1..100.
Traces: cloudfront-list-conflicting-aliases-max-items-bound#task#2.

Cause 2 of 4: CreateConnectionFunction's rejection of a KeyValueStoreAssociation ARN that fails the ARN form check reports a nonexistent-store message instead of AWS's invalid-parameter message.
AWS: CreateConnectionFunction models InvalidArgument (400). The recording for an ARN that violates the ARN form is 400 InvalidArgument with message 'Invalid parameter received. KeyValueStoreAssociationArn' — fixed text 'Invalid parameter received. ' followed by the offending input member's name.
Emulator: 400 with message 'An argument is invalid: the key value store <arn> does not exist' — it echoes the submitted ARN and asserts a lookup result, i.e. it treats a malformed ARN as a missing store.
Why: a client distinguishing 'this ARN is malformed' from 'this store does not exist' (the first is unfixable by creating the store) is told the wrong thing, and any assertion on the message's fixed text fails.
Fix: the CreateConnectionFunction request validation must check the KeyValueStoreAssociation ARN's form before resolving it, and emit the member-name message for a form failure.
Traces: cloudfront-connection-function-kvs-arn-length-bound#task#5.

Cause 3 of 4: GetPublicKey with an id of the wrong resource-type form answers the does-not-exist message instead of 'Id format is invalid'.
AWS: Smithy GetPublicKey (GET /2020-05-31/public-key/{Id}) models NoSuchPublicKey (404). For an Id whose format is not a CloudFront public-key id the recording is 404 with the fixed message 'Id format is invalid' (no variable parts).
Emulator: 404 with 'The specified CloudFront public key does not exist.' — the message for a well-formed but unknown id.
Why: a client cannot tell a malformed identifier from an absent resource, so retry-with-a-different-id logic and negative tests on the message both diverge.
Fix: the GetPublicKey handler must validate the Id's format before the state lookup and return the format message.
Traces: cloudfront-get-public-key-wrong-resource-type-id-rejected#task#3.

Cause 4 of 4: the Lambda@Edge EventType enum-validation message lists the allowed values in the wrong order.
AWS: CreateDistributionWithTags rejects an invalid LambdaFunctionAssociation EventType with 400 and the message "1 validation error detected: Value '<value>' at '<member path>' failed to satisfy constraint: Member must satisfy enum value set: [origin-response, origin-request, viewer-request, viewer-response]" — fixed text plus the submitted value and member path from the request; the bracketed value set is fixed AWS wording, recorded in that order.
Emulator: identical except the set is rendered '[viewer-request, viewer-response, origin-request, origin-response]' (the model's declaration order).
Why: any client or test asserting on CloudFront's validation message text does not match; the message is a requirement, and its fixed part includes the ordering of the enum value set.
Fix: the enum-validation message formatter used by the distribution-config validator must emit the value set in AWS's recorded order.
Traces: cloudfront-lambda-association-event-type-enum#task#1 (and #task#2 in the same cluster).

## Evidence
Cluster service=cloudfront|ListConflictingAliases|status=400->400: "$.ErrorResponse.Error.Code: value_mismatch (expected 'InvalidArgument', got 'MalformedXML')" / "$.ErrorResponse.Error.Message: value_mismatch (expected 'MaxItems must be a non-zero positive integer.', got \"1 validation error detected: Value '101' at 'maxItems' failed to satisfy constraint: Member must have value less than or equal to 100\")". Cluster service=cloudfront|CreateConnectionFunction|status=400->400: "expected 'Invalid parameter received. KeyValueStoreAssociationArn', got 'An argument is invalid: the key value store arn:aws-abcd:cloudfront::000000000000:key-value-store/0f0e0d0c-0b0a-4909-8807-060504030201 does not exist'". Cluster service=cloudfront|GetPublicKey|status=404->404: "expected 'Id format is invalid', got 'The specified CloudFront public key does not exist.'". Cluster service=cloudfront|CreateDistributionWithTags|status=400->400 (2 steps): enum value set expected '[origin-response, origin-request, viewer-request, viewer-response]', got '[viewer-request, viewer-response, origin-request, origin-response]'.

## Steps to Reproduce
1. Replay cloudfront-list-conflicting-aliases-max-items-bound#task#2: GET /2020-05-31/conflicting-alias?...&MaxItems=101 — expect 400 InvalidArgument 'MaxItems must be a non-zero positive integer.', observe 400 MalformedXML with a constraint message. 2. Replay cloudfront-connection-function-kvs-arn-length-bound#task#5: POST /2020-05-31/connection-function with a malformed KeyValueStoreAssociation ARN — expect 'Invalid parameter received. KeyValueStoreAssociationArn'. 3. Replay cloudfront-get-public-key-wrong-resource-type-id-rejected#task#3: GET /2020-05-31/public-key/<id of another resource type> — expect 404 'Id format is invalid'. 4. Replay cloudfront-lambda-association-event-type-enum#task#1: CreateDistributionWithTags with eventType 'origin_request' — expect the enum value set printed as [origin-response, origin-request, viewer-request, viewer-response].
