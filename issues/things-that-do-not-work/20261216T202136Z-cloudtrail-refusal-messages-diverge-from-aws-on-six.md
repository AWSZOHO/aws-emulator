Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail.advanced-event-selectors-over-500-values-rejected cloudtrail.create-trail-with-invalid-tags-rejected-and-creates-nothing cloudtrail.list-public-keys-future-start-without-end-time-rejected cloudtrail.lookup-attribute-value-separators-count-twice-rejected cloudtrail.lookup-events-next-token-replayed-into-the-insight-category-rejected cloudtrail.put-event-configuration-second-aggregation-entry-rejected cloudtrail.lookup-events-leaves-resource-type-null-for-an-add-tags-record-but-types-create-trail
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail.advanced-event-selectors-over-500-values-rejected|run#11|AssertionError|assert (code, message) == (
Issue-Key: cloudtrail.create-trail-with-invalid-tags-rejected-and-creates-nothing|run#12|AssertionError|assert (code, message) == (
Issue-Key: cloudtrail.list-public-keys-future-start-without-end-time-rejected|run#13|AssertionError|assert (code, msg) == (
Issue-Key: cloudtrail.lookup-attribute-value-separators-count-twice-rejected|run#9|AssertionError|assert got == want, f"{label} ({len(value)} raw characters): got {got!r}, expected {want!r}"
Issue-Key: cloudtrail.lookup-events-next-token-replayed-into-the-insight-category-rejected|run#21|AssertionError|assert got == ("InvalidNextTokenException", _TOKEN_MISMATCH), (
Issue-Key: cloudtrail.put-event-configuration-second-aggregation-entry-rejected|run#19|AssertionError|assert got == _TOO_MANY, f"a two-entry update gave {got!r}, expected {_TOO_MANY!r}"
Issue-Key: cloudtrail.lookup-events-leaves-resource-type-null-for-an-add-tags-record-but-types-create-trail|run#17|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: db62a63a29ba7078a650bae01b9dc7103edd4af0

# CloudTrail refusal messages diverge from AWS on six operations, and LookupEvents by ResourceName finds no trail events (7 causes)

> _Note: this issue was identified against the code base at commit `db62a63a29ba7078a650bae01b9dc7103edd4af0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
LookupEvents

## Description
Seven net-new root causes. The first six are wrong error text on a correctly-classified refusal; the seventh is a missing audit record. Each must be closed before submitting.

Cause 1 of 7: PutEventSelectors' over-limit advanced-selector refusal uses the wrong message.
AWS: more than 500 condition values across all advanced event selectors is refused with InvalidEventSelectorsException (Smithy: PutEventSelectors errors include InvalidEventSelectorsException, client, HTTP 400) and the fixed message "There are too many filters applied. The maximum allowed number of filters is 500."
Emulator: same code, message "Specify up to 500 values for all conditions in all advanced event selectors for a trail".
Why: a client matching on the message (or surfacing it to a user) sees text AWS never sends.
Fix: the PutEventSelectors validation's message for the advanced-selector value cap.
Traces: cloudtrail.advanced-event-selectors-over-500-values-rejected.

Cause 2 of 7: CreateTrail's duplicate-tag-key refusal uses the wrong message.
AWS: InvalidTagParameterException with the fixed message "Multiple tags cannot have the same key." (the neighbouring over-long-key refusal is "Tag key length cannot be more than 128 characters." and does pass).
Emulator: InvalidTagParameterException with "TagsList carries the tag key 'owner' more than once" — invented text that additionally interpolates the offending key, which AWS's message does not.
Why: message-matching clients and user-facing error surfaces diverge.
Fix: the CreateTrail tag validation's message.
Traces: cloudtrail.create-trail-with-invalid-tags-rejected-and-creates-nothing.

Cause 3 of 7: ListPublicKeys' future-StartTime refusal uses the wrong message.
AWS: a StartTime in the future with no EndTime is refused with InvalidTimeRangeException (Smithy: ListPublicKeys errors include InvalidTimeRangeException, client, HTTP 400) and the fixed message "Invalid input parameter! Start time is after current time".
Emulator: InvalidTimeRangeException with "Invalid input parameter! Start time is after end time" — it reports the wrong comparison, because the implicit EndTime is "now".
Why: the message misdirects the caller about which bound is wrong.
Fix: the ListPublicKeys time-range validation's message for the implicit-EndTime case.
Traces: cloudtrail.list-public-keys-future-start-without-end-time-rejected.

Cause 4 of 7: LookupEvents' over-length AttributeValue refusal reports the wrong problem and ignores the separator-doubling rule.
AWS: an AttributeValue longer than the 2000-character limit is refused with InvalidLookupAttributesException (Smithy: LookupEvents errors include InvalidLookupAttributesException, client, HTTP 400) and the message "The maximum attribute value length is <limit> characters." — fixed text with <limit> the service limit (2000). When the value is over the limit only because '_', ' ', ',' or newline each count twice, the message appends the fixed sentence " The following characters ('_', ' ', ',', '\n') count as two characters towards this limit."
Emulator: the refusal carries "Lookup attribute key is invalid." — it blames the AttributeKey for a value-length violation, and no separator-doubling variant exists (a value of 1001 underscores, spaces, or 1999 'q' plus a comma, is not refused the way AWS refuses it).
Why: a caller is told to fix the key when the value is too long, and cannot learn the real limit.
Fix: the LookupEvents LookupAttributes validation — length accounting (separators weigh two) and the two messages above.
Traces: cloudtrail.lookup-attribute-value-separators-count-twice-rejected.

Cause 5 of 7: LookupEvents' invalid-NextToken refusal uses the wrong message.
AWS: a pagination token replayed into a request with a different EventCategory is refused with InvalidNextTokenException (Smithy: LookupEvents errors include InvalidNextTokenException, client, HTTP 400) and the fixed message "The pagination token included in this request is invalid. This can occur if you are reusing a pagination token (also known as a NextToken) from a different request. Try running the request again to get a new pagination token."
Emulator: InvalidNextTokenException with "Your pagination token does not match your request".
Why: clients that surface or match the documented text diverge.
Fix: the LookupEvents pagination-token validation's message.
Traces: cloudtrail.lookup-events-next-token-replayed-into-the-insight-category-rejected.

Cause 6 of 7: PutEventConfiguration's constraint-violation message inserts an item count AWS does not.
AWS: two AggregationConfigurations entries violate the modelled list length (Smithy: AggregationConfigurations length max 1) and are refused with ValidationException and the standard rendering "1 validation error detected: Value at 'aggregationConfigurations' failed to satisfy constraint: Member must have length less than or equal to 1" — for a list-length violation AWS prints "Value at '<member>'" with no value echo.
Emulator: "1 validation error detected: Value '2 items' at 'aggregationConfigurations' failed to satisfy constraint: Member must have length less than or equal to 1" — it injects "'2 items'" into the slot AWS leaves empty for length constraints.
Why: any client asserting on the standard validation rendering mismatches.
Fix: the constraint-violation message renderer for list-length failures.
Traces: cloudtrail.put-event-configuration-second-aggregation-entry-rejected.

Cause 7 of 7: a trail's own management events are not retrievable by ResourceName.
AWS: CreateTrail and AddTags on a trail are recorded in event history and found by LookupAttributes AttributeKey=ResourceName with the trail ARN; the CreateTrail record types the resource (ResourceType "AWS::CloudTrail::Trail") while the AddTags record leaves ResourceType null. Recorded behavior only.
Emulator: the ResourceName lookup of the trail ARN returns 0 events — neither CreateTrail nor AddTags is found (CreateTrail=False, AddTags=False among 0 events).
Why: a client cannot audit changes to its own trails, and the ResourceType distinction cannot be observed at all.
Fix: the CloudTrail event-history recorder/state — record CloudTrail's own management events and index them by resource name/ARN.
Traces: cloudtrail.lookup-events-leaves-resource-type-null-for-an-add-tags-record-but-types-create-trail.

## Evidence
Cause 1 — expected ('InvalidEventSelectorsException','There are too many filters applied. The maximum allowed number of filters is 500.'); actual ('InvalidEventSelectorsException','Specify up to 500 values for all conditions in all advanced event selectors for a trail').
Cause 2 — expected ('InvalidTagParameterException','Multiple tags cannot have the same key.'); actual ('InvalidTagParameterException',"TagsList carries the tag key 'owner' more than once").
Cause 3 — expected ('InvalidTimeRangeException','Invalid input parameter! Start time is after current time'); actual ('InvalidTimeRangeException','Invalid input parameter! Start time is after end time').
Cause 4 — expected ('InvalidLookupAttributesException','The maximum attribute value length is 2000 characters.') (and the doubled-separator variant); actual ('InvalidLookupAttributesException','Lookup attribute key is invalid.').
Cause 5 — expected ('InvalidNextTokenException','The pagination token included in this request is invalid. This can occur if you are reusing a pagination token (also known as a NextToken) from a different request. Try running the request again to get a new pagination token.'); actual ('InvalidNextTokenException','Your pagination token does not match your request').
Cause 6 — expected "1 validation error detected: Value at 'aggregationConfigurations' failed to satisfy constraint: Member must have length less than or equal to 1"; actual "1 validation error detected: Value '2 items' at 'aggregationConfigurations' failed to satisfy constraint: Member must have length less than or equal to 1".
Cause 7 — expected a ResourceName lookup of the trail ARN to hold its CreateTrail and AddTags records; actual "after 5s a ResourceName lookup of the trail ARN held CreateTrail=False, AddTags=False among 0 events".

## Steps to Reproduce
Cause 1: PutEventSelectors with 501 condition values across advanced event selectors.
Cause 2: CreateTrail with TagsList repeating a key (e.g. owner twice).
Cause 3: ListPublicKeys(StartTime=now+1h) with no EndTime.
Cause 4: LookupEvents with LookupAttributes AttributeValue of 2001 'q', and of 1001 underscores/spaces, and 1999 'q' plus a comma.
Cause 5: page LookupEvents, then replay the NextToken with EventCategory=insight.
Cause 6: PutEventConfiguration with two AggregationConfigurations entries.
Cause 7: CreateTrail, AddTags on it, then LookupEvents with AttributeKey=ResourceName, AttributeValue=<trail ARN>.
