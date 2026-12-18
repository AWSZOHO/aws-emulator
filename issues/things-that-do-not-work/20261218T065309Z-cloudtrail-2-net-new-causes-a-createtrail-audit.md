Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail.lookup-events-leaves-resource-type-null-for-an-add-tags-record-but-types-create-trail cloudtrail.lookup-events-next-token-with-other-lookup-attribute-rejected
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail.lookup-events-leaves-resource-type-null-for-an-add-tags-record-but-types-create-trail|run#22|AssertionError|assert _resources(create_event) == want_create, (
Issue-Key: cloudtrail.lookup-events-next-token-with-other-lookup-attribute-rejected|run#15|AssertionError|assert got == ("InvalidNextTokenException", _MISMATCH), (
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: c27e1fbf71f3bbb06e6b6460eeaf625bf5d2d6a6

# cloudtrail: 2 net-new causes — a CreateTrail audit record names only the trail's bare name (no ARN, no destination bucket), and a NextToken replayed with other LookupAttributes is refused with emulator-authored wording

> _Note: this issue was identified against the code base at commit `c27e1fbf71f3bbb06e6b6460eeaf625bf5d2d6a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
LookupEvents

## Description
Two independent root causes in the CloudTrail service, both reached through LookupEvents. Both must be closed before this issue is submitted.

Cause 1 of 2 — a CreateTrail audit record lists one resource instead of three.
AWS: Smithy: LookupEvents -> Event$Resources (ResourceList of Resource{ResourceType, ResourceName}); Resource$ResourceType is documented as "The type of a resource referenced by the event returned. When the resource type cannot be determined, null is returned" and Resource$ResourceName as "The name of the resource referenced by the event". Beyond the model this is recorded behavior only: event history for a CreateTrail call lists the TRAIL twice — once under its bare trail name and once under its trail ARN, both typed AWS::CloudTrail::Trail — plus the log destination bucket named by S3BucketName and typed AWS::S3::Bucket. That is, every resource the created trail references is listed, and the identifier is NOT folded to a single bare-name form.
Emulator: the CreateTrail record lists exactly one resource, {ResourceType: 'AWS::CloudTrail::Trail', ResourceName: '<trail name>'}. The ARN entry and the AWS::S3::Bucket entry are both absent. This follows from the audit leg deriving a record's resources only from the identifier members of the request (the 'Name' member for CreateTrail) and folding every identifier to the resource's bare name, so one request identifier can only ever yield one resource and no referenced resource of another service is ever recorded.
Why: a client that locates a trail's creation through a ResourceName lookup of the trail ARN, or that discovers which bucket a trail was pointed at from event history (a common audit/compliance read), gets no match or an incomplete resource list, and tooling that renders an event's referenced resources shows the trail alone.
Fix: the CloudTrail management-event audit leg that builds a record's resource list — services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/service/management_events.rs (addressed_resources / addressed_identifiers / named_resource, with the folding rule in crate::state::folded_resource_name). CreateTrail must contribute the trail under both its name and its ARN and the S3 destination bucket typed AWS::S3::Bucket.
Traces: cloudtrail.lookup-events-leaves-resource-type-null-for-an-add-tags-record-but-types-create-trail — assertion "CreateTrail listed resources [('AWS::CloudTrail::Trail', 'sim2real-ct-restype-<suffix>')], expected the trail by name and ARN and the bucket, all typed". (The AddTags half of the same check — an untyped resource and no 'resources' array on the record — already behaves.)

Cause 2 of 2 — the InvalidNextTokenException message for a token sent with different lookup parameters is emulator-authored.
AWS: Smithy: LookupEvents errors include InvalidNextTokenException (HTTP 400, awsQueryError code InvalidNextToken), documented as "A token that is not valid, or a token that was previously used in a request with different parameters"; LookupEventsRequest$NextToken is documented as "This token must be passed in with the same parameters that were specified in the original call". Recorded behavior: replaying a NextToken issued for one EventName lookup against another EventName is refused 400 InvalidNextTokenException with the message 'Your pagination token does not match your request' — fixed text in full, carrying no part of the request (no token, no member and no attribute value).
Emulator: the same request is refused with code InvalidNextTokenException but the message 'The pagination token included in this request is invalid. This can occur if you are reusing a pagination token (also known as a NextToken) from a different request. Try running the request again to get a new pagination token.' — a paraphrase the handler defines itself (MISMATCHED_NEXT_TOKEN_MESSAGE in the lookup_events op).
Why: the status and code are right, so paging still fails safely, but a client or test that matches AWS's refusal text to tell a token/parameter mismatch apart from an unreadable marker (the emulator's other message, 'Can't decrypt marker') sees wording AWS never emits and cannot classify the refusal by message.
Fix: the LookupEvents handler's refusal wording — services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/lookup_events.rs, the MISMATCHED_NEXT_TOKEN_MESSAGE constant and the NextTokenRejection arm that selects it.
Traces: cloudtrail.lookup-events-next-token-with-other-lookup-attribute-rejected — assertion "a token sent with another EventName was refused as ('InvalidNextTokenException', 'The pagination token included in this request is invalid. ...')", expected ('InvalidNextTokenException', 'Your pagination token does not match your request').

## Evidence
Cause 1: expected Resources set {('AWS::CloudTrail::Trail', <trail name>), ('AWS::CloudTrail::Trail', <trail ARN>), ('AWS::S3::Bucket', <log bucket>)}; emulator returned {('AWS::CloudTrail::Trail', <trail name>)} only.
Cause 2: expected (code, message) == ('InvalidNextTokenException', 'Your pagination token does not match your request'); emulator returned ('InvalidNextTokenException', 'The pagination token included in this request is invalid. This can occur if you are reusing a pagination token (also known as a NextToken) from a different request. Try running the request again to get a new pagination token.'). Status/code are correct in both emulator responses; only the resource list (cause 1) and the message text (cause 2) diverge.

## Steps to Reproduce
Cause 1: create an S3 bucket with a CloudTrail write policy, CreateTrail(Name=<trail>, S3BucketName=<bucket>), then LookupEvents(LookupAttributes=[{AttributeKey:'ResourceName', AttributeValue:<trail ARN>}]) and inspect the CreateTrail event's Resources — AWS lists the trail by name and by ARN (both AWS::CloudTrail::Trail) and the bucket (AWS::S3::Bucket).
Cause 2: LookupEvents(LookupAttributes=[{EventName:'DescribeTrails'}], MaxResults=1) to obtain a NextToken, then replay that token with LookupAttributes=[{EventName:'GetTrailStatus'}] — AWS refuses 400 InvalidNextTokenException 'Your pagination token does not match your request'.
