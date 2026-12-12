Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-segment-definition-list-membership-and-delete
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-segment-definition-list-membership-and-delete
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|GetSegmentMembership|2xx->2xx|$.LastComputedAt
Issue-Key: customer-profiles|GetSegmentMembership|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: d4b31da8fe17b2acd082d4d170fde3584dfec604

# customer-profiles GetSegmentMembership invents a LastComputedAt and rewords the not-found refusal

> _Note: this issue was identified against the code base at commit `d4b31da8fe17b2acd082d4d170fde3584dfec604`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSegmentMembership

## Description
Two divergences in GetSegmentMembership's response construction: an optional output timestamp is serialized when AWS omits it, and the not-found refusal carries emulator-authored text instead of AWS's sentence. 2 causes.

Cause 1 of 2: LastComputedAt is serialized for a segment definition whose membership has not been computed.
AWS: Smithy GetSegmentMembership output member LastComputedAt -> timestamp, jsonName 'LastComputedAt', NOT @required — it is optional precisely because a segment definition only acquires a computation time once its membership has actually been computed. Recorded behavior only: in the recording, the membership response for a freshly created segment definition carries no LastComputedAt key at all; the member appears only after a computation has happened.
Emulator: the key is always present, filled with a synthesized epoch-seconds timestamp (the replay reports $.LastComputedAt type_mismatch — expected absent, got an integer), so the emulator reports a computation that never ran.
Why: LastComputedAt's presence is the signal a client uses to decide whether segment membership is meaningful yet. A client that polls GetSegmentMembership until LastComputedAt appears, or that uses it as the freshness of the membership it just read, sees a bogus 'already computed' state on the emulator and will treat empty/placeholder membership as authoritative — the inverse of the AWS behavior it was written against. Code branching on absence is never exercised.
Fix: the GetSegmentMembership response serializer/state — carry a computation timestamp on the segment definition's state only when a membership computation has occurred, and leave the output member unset otherwise instead of defaulting it to now.
Traces: customer-profiles-segment-definition-list-membership-and-delete#task#6 (cluster also covers task#7).

Cause 2 of 2: the refusal for a segment definition that does not exist uses emulator-authored wording.
AWS: Smithy GetSegmentMembership models ResourceNotFoundException (httpError 404). Recorded behavior: when the named SegmentDefinitionName does not exist in the domain, AWS answers 404 with the message "Segment Definition not found." — that sentence is entirely FIXED text (capital D, trailing period) and has NO variable part; in particular AWS does not echo the requested name here.
Emulator: 404 with the right error class but the message "SegmentDefinition <segmentDefinitionName> is not found" — a different sentence, interpolating the requested name that AWS deliberately leaves out.
Why: the message is part of the error contract; clients that match, log-scrape or assert on the service's text (and fixtures/tests recorded against AWS) see a message that never occurs on AWS, and a client stripping the resource name out of the text gets nothing to strip. Note this is a DIFFERENT operation and a different sentence from the GetSegmentDefinition miss already covered by the open issue 20261209T104327Z-customer-profiles-accepts-invalid-and-absent-resources-instead.md (which owns 'Segment definition <name> is not found' for GetSegmentDefinition, a 200-instead-of-404 fault); that issue does not cover GetSegmentMembership's refusal text.
Fix: the GetSegmentMembership handler's segment-definition lookup-miss branch — raise ResourceNotFoundException (404) with AWS's fixed sentence "Segment Definition not found." rather than a formatted per-name string.
Traces: customer-profiles-segment-definition-list-membership-and-delete#task#8.

## Evidence
Cause 1 customer-profiles-segment-definition-list-membership-and-delete#task#6 GetSegmentMembership: status 200 == 200; $.LastComputedAt type_mismatch — expected the member to be absent, got an epoch-seconds integer (the recorded run shows 1797117905, a per-run clock value; the requirement is the member's ABSENCE, not any particular number). Same cluster also fails at task#7.
Cause 2 customer-profiles-segment-definition-list-membership-and-delete#task#8 GetSegmentMembership: status 404 == 404 and the error class matches; $.Message expected 'Segment Definition not found.', got 'SegmentDefinition <segmentDefinitionName> is not found' (the recorded actual interpolated the probe's definition name).
Model basis: Smithy GetSegmentMembership — POST /domains/{DomainName}/segments/{SegmentDefinitionName}/membership, output members SegmentDefinitionName/Profiles/Failures/LastComputedAt (timestamp, optional, none @required), modeled errors include ResourceNotFoundException httpError 404 and BadRequestException httpError 400.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Cause 1: create a domain and a segment definition, then POST /domains/{d}/segments/{name}/membership with a ProfileIds list before any membership computation has run; the emulator's 200 body contains a LastComputedAt timestamp where AWS omits the member entirely. Fixture customer-profiles-segment-definition-list-membership-and-delete, step task#6 (and task#7).
3. Cause 2: POST /domains/{d}/segments/{name}/membership naming a segment definition that does not exist in the domain; the emulator answers 404 with 'SegmentDefinition <name> is not found' instead of AWS's fixed 'Segment Definition not found.'. Same fixture, step task#8.
