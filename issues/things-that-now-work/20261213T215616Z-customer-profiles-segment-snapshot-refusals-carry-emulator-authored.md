Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-create-segment-snapshot-validation
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-create-segment-snapshot-validation customer-profiles-segment-definition-list-membership-and-delete
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|CreateSegmentSnapshot|4xx->4xx|$.Message
Issue-Key: customer-profiles|GetSegmentSnapshot|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: 628f580af112176c746d560fd54656a0f591a123

# customer-profiles segment-snapshot refusals carry emulator-authored messages instead of AWS wording (3 causes)

> _Note: this issue was identified against the code base at commit `628f580af112176c746d560fd54656a0f591a123`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSegmentSnapshot

## Description
Three net-new causes share one root fault: the segment-snapshot code paths (CreateSegmentSnapshot, GetSegmentSnapshot) compose their own refusal prose rather than emitting the message AWS words for that error class. The HTTP status and error code are right in all three; only the message text diverges, and in Cause 1 the emulator additionally validates the WRONG member first. An error message is a requirement, so a client that surfaces, logs or matches on it gets emulator-specific text. NOTE: the open issue 20261213T183721Z-customer-profiles-getsegmentsnapshot-echoes-destinationuri-verbatim-instead-of.md touches GetSegmentSnapshot but covers DestinationUri normalization on the 200 path only; it does not cover the 404 message in Cause 3, and the replay reports no owner for any of these three.

Cause 1 of 3 — CreateSegmentSnapshot validates DestinationUri before the missing RoleArn (fixture customer-profiles-create-segment-snapshot-validation, step task#3).
AWS: Smithy (services/service-com-amazonaws-customerprofiles-customerprofiles-20200815) CreateSegmentSnapshot input members RoleArn (@length 0-512, @pattern ^arn:aws:iam:.*:[0-9]+:) and DestinationUri (@length 1-255) are both OPTIONAL in the model; the required-together rule is enforced at runtime and is recorded behavior only. The recording shows AWS answering HTTP 400 BadRequestException with the message 'RoleArn is required parameter' — fixed text naming the member that is absent; the member name is the only variable part, and nothing in the message is drawn from the request's values or from state.
Emulator: answers HTTP 400 with 'Must specify DestinationUri. Domain: <DomainName>, SegmentDefinitionName: <SegmentDefinitionName>' — a different member name, different fixed text, and it appends the request's DomainName and SegmentDefinitionName, which AWS's message for this class does not carry at all.
Why: a client that omits RoleArn is told the wrong field is at fault, so it supplies a destination it already sent and retries forever; any handler keyed on the 'RoleArn is required parameter' text never fires.
Fix: the CreateSegmentSnapshot handler's input validation — check the RoleArn requirement before the DestinationUri one and emit BadRequestException with AWS's fixed text naming the absent member, without appending request identifiers.
Traces: customer-profiles-create-segment-snapshot-validation#task#3.

Cause 2 of 3 — CreateSegmentSnapshot's not-found message for an absent segment definition is reworded (fixture customer-profiles-create-segment-snapshot-validation, step task#4).
AWS: Smithy CreateSegmentSnapshot declares ResourceNotFoundException with httpError 404; SegmentDefinitionName is an @required httpLabel (@length 1-64, @pattern ^[a-zA-Z0-9_-]+$). The recorded 404 message is 'Segment definition with name <SegmentDefinitionName> not found' — the fixed text is 'Segment definition with name ' ... ' not found', and the only variable part is the SegmentDefinitionName taken from the request URI path.
Emulator: returns 404 with 'SegmentDefinition <SegmentDefinitionName> is not found' — the same variable, but the resource noun is collapsed to the shape name 'SegmentDefinition', 'with name' is dropped, and 'not found' becomes 'is not found'.
Why: the status and code are usable but the text is not AWS's, so a client matching the documented message (or presenting it to an operator) sees emulator prose for a routine missing-resource case.
Fix: the CreateSegmentSnapshot handler's segment-definition lookup — emit ResourceNotFoundException with AWS's fixed text, interpolating only the requested SegmentDefinitionName.
Traces: customer-profiles-create-segment-snapshot-validation#task#4.

Cause 3 of 3 — GetSegmentSnapshot's not-found message for an absent snapshot id is reworded (fixture customer-profiles-segment-definition-list-membership-and-delete, step task#9).
AWS: Smithy GetSegmentSnapshot declares ResourceNotFoundException with httpError 404; SnapshotId is an @required httpLabel on uuid (@pattern ^[a-f0-9]{32}$). The recorded 404 message is 'Segment snapshot <SnapshotId> not found' — fixed text 'Segment snapshot ' ... ' not found' with the 32-hex SnapshotId from the request path as its only variable part.
Emulator: returns 404 with 'SegmentSnapshot <SnapshotId> is not found' — resource noun collapsed to the shape name, and 'not found' reworded to 'is not found'.
Why: same class of breakage as Cause 2 on the snapshot-read path: a poller that distinguishes an unknown snapshot id by the documented message text cannot.
Fix: the GetSegmentSnapshot handler's snapshot lookup — emit ResourceNotFoundException with AWS's fixed text, interpolating only the requested SnapshotId.
Traces: customer-profiles-segment-definition-list-membership-and-delete#task#9.

## Evidence
Cause 1 (customer-profiles-create-segment-snapshot-validation#task#3, CreateSegmentSnapshot): expected status 400, actual 400; $.Message expected 'RoleArn is required parameter', actual 'Must specify DestinationUri. Domain: sim2real-probe-cp-57ff5f63, SegmentDefinitionName: sim2real-probe-seg-cda22d02' (the two identifiers are per-run values, not part of the template).

Cause 2 (customer-profiles-create-segment-snapshot-validation#task#4, CreateSegmentSnapshot): expected status 404, actual 404; $.Message expected 'Segment definition with name <SegmentDefinitionName> not found', actual 'SegmentDefinition <SegmentDefinitionName> is not found' (recorded run used SegmentDefinitionName sim2real-probe-seg-missing-bbfb17a1).

Cause 3 (customer-profiles-segment-definition-list-membership-and-delete#task#9, GetSegmentSnapshot): expected status 404, actual 404; $.Message expected 'Segment snapshot <SnapshotId> not found', actual 'SegmentSnapshot <SnapshotId> is not found' (recorded run used SnapshotId 0f1e2d3c4b5a69788796a5b4c3d2e1f0).

In all three the HTTP status and the error code agree with the recording; only the message text diverges, plus the member chosen for validation in Cause 1.

## Steps to Reproduce
1. git_clone, then replay_wire_corpus against the built emulator.
2. Cause 1: replay fixture customer-profiles-create-segment-snapshot-validation step task#3 — POST /domains/{DomainName}/segments/{SegmentDefinitionName}/snapshots with DataFormat set and both RoleArn and DestinationUri handled as the fixture records (RoleArn absent). Compare $.Message to 'RoleArn is required parameter'.
3. Cause 2: replay the same fixture step task#4 — CreateSegmentSnapshot against a SegmentDefinitionName that does not exist in the domain. Compare $.Message to 'Segment definition with name <name> not found'.
4. Cause 3: replay fixture customer-profiles-segment-definition-list-membership-and-delete step task#9 — GET /domains/{DomainName}/segments/{SegmentDefinitionName}/snapshots/{SnapshotId} with a well-formed 32-hex SnapshotId that was never created. Compare $.Message to 'Segment snapshot <SnapshotId> not found'.
5. All three return the correct status and error code; assert on the message text.
