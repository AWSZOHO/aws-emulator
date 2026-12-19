Issue-Source: trace-sweep-divergence
Issue-Trace: iotwireless-device-profile-tags-list-merge-and-remove
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iotwireless-device-profile-tags-list-merge-and-remove
Issue-Shape-Id: com.amazonaws.iotwireless#iotwireless
Issue-Key: iotwireless|ListTagsForResource|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.iotwireless#iotwireless
Issue-Trace-Services: com.amazonaws.iotwireless#iotwireless
Issue-Commit: 8e36695d8956bdd5c9b2d7b4c93f1edd6c8b98ab

# iotwireless ListTagsForResource refusals are worded for an id-addressed read, not for a resourceArn

> _Note: this issue was identified against the code base at commit `8e36695d8956bdd5c9b2d7b4c93f1edd6c8b98ab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
2 causes. Both refusals of ListTagsForResource carry the right HTTP status and the right error class but the wrong Message: the tag plane re-uses each resource kind's id-addressed not-found sentence, and the invalid-ARN refusal falls back to a generic framework sentence. The tag operations are addressed by `resourceArn`, so AWS words both refusals in terms of the ARN the request gave.

Cause 1 of 2: the not-found Message names a resource type and id instead of the resource ARN.
AWS: Smithy iotwireless#ListTagsForResource errors include ResourceNotFoundException (HTTP 404), whose members are Message, ResourceId and ResourceType. For an ARN-addressed tag read of a resource the account does not hold, AWS's Message is the fixed text 'Cannot complete the step because resource is not found, with resource ARN ' followed by one variable part — the request's `resourceArn` value, verbatim.
Emulator: 404 ResourceNotFoundException with Message 'Cannot complete the step because resource is not found, with resource type DeviceProfile, resource Id <id>' — the fixed text of the kind's OWN id-addressed reader ('..., with resource type ' + ResourceType + ', resource Id ' + ResourceId), with the ARN nowhere in it. Produced by `tagged_resource_not_found` in services/service-com-amazonaws-iotwireless-iotwireless/src/state/tags.rs, which deliberately delegates to each kind's reader wording (lines 117-150).
Why: a client or operator diagnosing a failed tag call is told about a type/id pair it never supplied and cannot correlate the refusal with the ARN it sent; message-matching assertions and support tooling keyed on AWS's ARN sentence do not fire.
Fix: the tag plane's refusal construction (state/tags.rs `tagged_resource_not_found`, used by the ListTagsForResource/TagResource/UntagResource handlers) must word an ARN-addressed miss with the resource ARN, independently of the kind's id-addressed reader wording.
Traces: iotwireless-device-profile-tags-list-merge-and-remove#task#9.

Cause 2 of 2: an unparseable resourceArn is refused with a generic 'Bad Request' instead of AWS's invalid-ARN sentence.
AWS: Smithy iotwireless#ListTagsForResource errors include ValidationException (HTTP 400, member Message). For a `resourceArn` that is not a well-formed ARN of this service, AWS's Message is the fixed text 'Invalid ARN ' followed by one variable part — the rejected `resourceArn` value from the request.
Emulator: 400 with Message 'Bad Request' — the service's generic malformed-identifier sentence (`invalid_resource_arn()` returns MALFORMED_IDENTIFIER_MESSAGE, src/state/tags.rs lines 102-115), which interpolates nothing and names neither the member nor the value.
Why: the client is given no indication of WHICH input was rejected or why; a caller cannot distinguish a malformed ARN from any other 400 the service emits, and retries or corrects the wrong field.
Fix: the ListTagsForResource validation path — the invalid-ARN refusal in state/tags.rs must carry AWS's 'Invalid ARN <resourceArn>' text, echoing the request's value, rather than the shared generic sentence.
Traces: iotwireless-device-profile-tags-list-merge-and-remove#task#10.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (service iotwireless, operation ListTagsForResource); both steps match on status and error class and diverge only in Message:

1) iotwireless-device-profile-tags-list-merge-and-remove#task#9 — status 404 expected, 404 actual. $.Message: value_mismatch (expected 'Cannot complete the step because resource is not found, with resource ARN arn:aws:iotwireless:us-west-2:000000000000:DeviceProfile/97402c0b-e1fc-4234-bb80-dda3a015a5f8', got 'Cannot complete the step because resource is not found, with resource type DeviceProfile, resource Id 97402c0b-e1fc-4234-bb80-dda3a015a5f8'). Fixed text: 'Cannot complete the step because resource is not found, with resource ARN '; variable part: the request's resourceArn (the ARN, region, account and profile id above are this recording's values, not requirements).
2) iotwireless-device-profile-tags-list-merge-and-remove#task#10 — status 400 expected, 400 actual. $.Message: value_mismatch (expected 'Invalid ARN not-an-arn', got 'Bad Request'). Fixed text: 'Invalid ARN '; variable part: the rejected resourceArn value taken from the request ('not-an-arn' is this recording's value).

Code: services/service-com-amazonaws-iotwireless-iotwireless/src/state/tags.rs — `invalid_resource_arn()` (generic MALFORMED_IDENTIFIER_MESSAGE, no interpolation) and `tagged_resource_not_found()` (dispatches to each kind's id-addressed not-found sentence, e.g. device_profile_not_found(resource_id)); both are surfaced by src/ops/list_tags_for_resource.rs via `tags_for_resource_arn`.

## Steps to Reproduce
1. Boot the emulator; create and then delete an iotwireless device profile (or use any ARN of a kind this service mints that holds no record).
2. Call ListTagsForResource with that resourceArn: expect HTTP 404 ResourceNotFoundException with Message 'Cannot complete the step because resource is not found, with resource ARN <resourceArn>'; observe the type/id wording instead.
3. Call ListTagsForResource with resourceArn='not-an-arn': expect HTTP 400 ValidationException with Message 'Invalid ARN not-an-arn'; observe Message 'Bad Request'.
4. Replay iotwireless-device-profile-tags-list-merge-and-remove, steps task#9 and task#10.
