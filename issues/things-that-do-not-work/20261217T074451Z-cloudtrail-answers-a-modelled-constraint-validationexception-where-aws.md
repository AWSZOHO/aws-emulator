Issue-Source: trace-sweep-divergence
Issue-Trace: cloudtrail-get-insight-selectors-event-data-store-length-bound
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudtrail-get-insight-selectors-event-data-store-length-bound cloudtrail-get-insight-selectors-event-data-store-length-edge cloudtrail-get-insight-selectors-event-data-store-pattern-edge add-tags-tags-list-entry-count-bounds cloudtrail-create-trail-tag-key-length-bounds cloudtrail-create-trail-tags-list-count-edge cloudtrail-remove-tags-list-count-edge cloudtrail-put-insight-selectors-insights-destination-length-bound cloudtrail-put-resource-policy-arn-pattern-edge cloudtrail-put-resource-policy-length-edges cloudtrail-advanced-field-selector-equals-needs-one-value cloudtrail-put-event-selectors-equals-value-length-bounds
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail|GetInsightSelectors|4xx->4xx|$.Message
Issue-Key: cloudtrail|GetInsightSelectors|4xx->4xx|$.__type
Issue-Key: cloudtrail|AddTags|4xx->4xx|$.Message
Issue-Key: cloudtrail|AddTags|4xx->4xx|$.__type
Issue-Key: cloudtrail|CreateTrail|4xx->4xx|$.__type
Issue-Key: cloudtrail|RemoveTags|4xx->4xx|$.Message
Issue-Key: cloudtrail|RemoveTags|4xx->4xx|$.__type
Issue-Key: cloudtrail|PutInsightSelectors|4xx->4xx|$.Message
Issue-Key: cloudtrail|PutInsightSelectors|4xx->4xx|$.__type
Issue-Key: cloudtrail|PutResourcePolicy|4xx->4xx|$.Message
Issue-Key: cloudtrail|PutResourcePolicy|4xx->4xx|$.__type
Issue-Key: cloudtrail|PutEventSelectors|4xx->4xx|$.Message
Issue-Related: 20261215T175507Z-cloudtrail-answers-the-recorded-wire-body-wrongly-on.md
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: 9d0ba5c251f503c7ed4cd97900a03cbce9ba20e2

# CloudTrail answers a modelled-constraint ValidationException where AWS answers the operation's domain error

> _Note: this issue was identified against the code base at commit `9d0ba5c251f503c7ed4cd97900a03cbce9ba20e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetInsightSelectors

## Description
Seven net-new root causes sharing one fault: the emulator rejects these requests from the generic modelled-constraint layer and returns ValidationException, where AWS lets the request past modelled validation and refuses it from the operation's own semantic layer with a typed domain error and a domain message. On six of the seven the `__type` itself is wrong, so error-class dispatch in a client takes the wrong branch. Each cause must be closed before submitting.

Cause 1 of 7: GetInsightSelectors refuses a short EventDataStore ARN as a length violation instead of as an invalid ARN format.
AWS: Smithy: GetInsightSelectors.EventDataStore targets EventDataStoreArn (@length min 3 max 256, @pattern ^[a-zA-Z0-9._/\-:]+$); the modelled errors include InvalidParameterException (client, HTTP 400). AWS answers InvalidParameterException / 400 with "The event data store ARN <value> format is not valid." — fixed text "The event data store ARN " + " format is not valid." around the caller's EventDataStore value.
Emulator: ValidationException / 400 with "1 validation error detected: Value 'kk' at 'eventDataStore' failed to satisfy constraint: Member must have length greater than or equal to 3".
Why: a client catching InvalidParameterException to distinguish a malformed identifier from a transport-level validation failure never sees it; the error class, not just the text, is wrong.
Fix: GetInsightSelectors' handler — validate the EventDataStore identifier semantically (ARN format) before/instead of the generic length constraint for this member.
Traces: cloudtrail-get-insight-selectors-event-data-store-length-bound#task#1..#task#4, cloudtrail-get-insight-selectors-event-data-store-length-edge#task#1 and #task#2, cloudtrail-get-insight-selectors-event-data-store-pattern-edge#task#1 and #task#2.

Cause 2 of 7: AddTags refuses an over-long TagsList as a list-length violation instead of as a tag-limit violation.
AWS: Smithy: AddTags.TagsList @length min 0 max 200, and AddTags models InvalidTagParameterException (client, HTTP 400). A TagsList above the limit is refused with InvalidTagParameterException / 400 and the fixed message "You cannot have more tags on this resource." (no value or count interpolated).
Emulator: ValidationException / 400 with "1 validation error detected: Value '201 items' at 'tagsList' failed to satisfy constraint: Member must have length less than or equal to 200".
Why: tag-aware clients branch on InvalidTagParameterException (and on TagsLimitExceededException) to retry with fewer tags; against the emulator they see a generic ValidationException instead.
Fix: AddTags' handler/validation — enforce the tag-count limit as a tag-domain refusal, not via the generic list-length constraint.
Traces: add-tags-tags-list-entry-count-bounds#task#8.

Cause 3 of 7: RemoveTags has the same substitution on the same member.
AWS: Smithy: RemoveTags.TagsList @length min 0 max 200, RemoveTags models InvalidTagParameterException (client, HTTP 400); the refusal is InvalidTagParameterException / 400 with "You cannot have more tags on this resource."
Emulator: ValidationException / 400 with "1 validation error detected: Value '201 items' at 'tagsList' failed to satisfy constraint: Member must have length less than or equal to 200".
Why: as cause 2.
Fix: RemoveTags' handler/validation.
Traces: cloudtrail-remove-tags-list-count-edge#task#5.

Cause 4 of 7: CreateTrail refuses a blank tag key as a member-length violation instead of as a blank-key tag violation.
AWS: Smithy: Tag.Key targets TagKey, @length min 1 max 128, required; CreateTrail models InvalidTagParameterException (client, HTTP 400). An empty key is refused with InvalidTagParameterException / 400 and the fixed message "Tag key cannot be blank." (wholly fixed — no value interpolated).
Emulator: ValidationException / 400 with "1 validation error detected: Value '' at 'tagsList.1.member.key' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: as cause 2; a caller cannot tell a blank key from any other schema problem.
Fix: CreateTrail's tag validation.
Traces: cloudtrail-create-trail-tag-key-length-bounds#task#4, cloudtrail-create-trail-tags-list-count-edge#task#3.

Cause 5 of 7: PutInsightSelectors validates InsightsDestination's length instead of resolving it, so a not-found event data store is reported as a schema violation.
AWS: Smithy: PutInsightSelectors.InsightsDestination targets EventDataStoreArn (@length min 3 max 256); the modelled errors include InvalidParameterException (client, HTTP 400). AWS resolves the destination and answers InvalidParameterException / 400 with "The event data store <arn> was not found." — fixed text "The event data store " + " was not found." around the destination ARN the caller sent (or, for this operation, the ARN the service resolved the request to).
Emulator: ValidationException / 400 with "1 validation error detected: Value 'qq' at 'insightsDestination' failed to satisfy constraint: Member must have length greater than or equal to 3".
Why: Insights setup clients branch on InvalidParameterException to report an unknown destination; the emulator gives them a transport-shaped error with no resource identity in it.
Fix: PutInsightSelectors' handler — resolve InsightsDestination against event-data-store state and raise the modelled InvalidParameterException.
Traces: cloudtrail-put-insight-selectors-insights-destination-length-bound#task#1..#task#4.

Cause 6 of 7: PutResourcePolicy refuses a malformed ARN as a @pattern violation instead of as ResourceARNNotValidException.
AWS: Smithy: PutResourcePolicy.ResourceArn targets ResourceArn (@pattern ^[a-zA-Z0-9._/\-:]+$) and PutResourcePolicy models ResourceARNNotValidException (client, HTTP 400). AWS answers ResourceARNNotValidException / 400 with "The ARN <arn> is invalid." — fixed text "The ARN " + " is invalid." around the caller's ResourceArn.
Emulator: ValidationException / 400 with "1 validation error detected: Value at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9._/\-:]+$".
Why: ResourceARNNotValidException exists precisely so a caller can distinguish a bad ARN from a bad policy; it is never raised.
Fix: PutResourcePolicy's handler — classify ARN-shape failures as ResourceARNNotValidException.
Traces: cloudtrail-put-resource-policy-arn-pattern-edge#task#1 and #task#3, cloudtrail-put-resource-policy-length-edges#task#3.

Cause 7 of 7: PutEventSelectors reports an empty advanced field-selector `Equals` list as a list-length violation instead of as the empty-selector refusal.
AWS: an advanced event selector whose eventCategory field selector carries an empty Equals list is refused with the domain message "One or more of the selectors for the eventCategory field is empty." — fixed text apart from the field name ("eventCategory"), which comes from the request's Field member. Smithy: PutEventSelectors models InvalidEventSelectorsException (client, HTTP 400) for advanced-selector problems.
Emulator: the message is the generic constraint rendering, "Value '0 items' at 'advancedEventSelectors.1.member.fieldSelectors.1.member.equals' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: the caller is pointed at a member index instead of being told which selector field is empty, and the text is not AWS's.
Fix: PutEventSelectors' advanced-event-selector validation — emit the empty-selector domain message for an empty Equals list.
Traces: cloudtrail-advanced-field-selector-equals-needs-one-value#task#4, cloudtrail-put-event-selectors-equals-value-length-bounds#task#5 and #task#9.

## Evidence
Every cause is a 400->400 mismatch; six also mismatch $.__type.
Cause 1 (cloudtrail-get-insight-selectors-event-data-store-length-bound#task#1, 8 steps) — expected __type 'InvalidParameterException', Message 'The event data store ARN kk format is not valid.'; actual __type 'ValidationException', Message "1 validation error detected: Value 'kk' at 'eventDataStore' failed to satisfy constraint: Member must have length greater than or equal to 3".
Cause 2 (add-tags-tags-list-entry-count-bounds#task#8) — expected ('InvalidTagParameterException','You cannot have more tags on this resource.'); actual ('ValidationException',"1 validation error detected: Value '201 items' at 'tagsList' failed to satisfy constraint: Member must have length less than or equal to 200").
Cause 3 (cloudtrail-remove-tags-list-count-edge#task#5) — identical expected/actual pair to cause 2, on RemoveTags.
Cause 4 (cloudtrail-create-trail-tag-key-length-bounds#task#4, 2 steps) — expected ('InvalidTagParameterException','Tag key cannot be blank.'); actual ('ValidationException',"1 validation error detected: Value '' at 'tagsList.1.member.key' failed to satisfy constraint: Member must have length greater than or equal to 1").
Cause 5 (cloudtrail-put-insight-selectors-insights-destination-length-bound#task#1, 4 steps) — expected ('InvalidParameterException','The event data store <arn> was not found.'); actual ('ValidationException',"1 validation error detected: Value 'qq' at 'insightsDestination' failed to satisfy constraint: Member must have length greater than or equal to 3").
Cause 6 (cloudtrail-put-resource-policy-arn-pattern-edge#task#1, 3 steps) — expected ('ResourceARNNotValidException','The ARN <arn> is invalid.'); actual ('ValidationException',"1 validation error detected: Value at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9._/\\-:]+$").
Cause 7 (cloudtrail-advanced-field-selector-equals-needs-one-value#task#4, 3 steps) — expected Message 'One or more of the selectors for the eventCategory field is empty.'; actual "Value '0 items' at 'advancedEventSelectors.1.member.fieldSelectors.1.member.equals' failed to satisfy constraint: Member must have length greater than or equal to 1".

## Steps to Reproduce
Replay the simparity-wire-aws-v1 fixtures and compare $.__type and $.Message/$.message.
Cause 1: GetInsightSelectors(EventDataStore="kk").
Cause 2: AddTags on an existing trail with a 201-entry TagsList.
Cause 3: RemoveTags on an existing trail with a 201-entry TagsList.
Cause 4: CreateTrail with a TagsList entry whose Key is "".
Cause 5: PutInsightSelectors(InsightsDestination="qq", InsightSelectors=[...]).
Cause 6: PutResourcePolicy with a ResourceArn containing a character outside ^[a-zA-Z0-9._/\-:]+$ (e.g. '@').
Cause 7: PutEventSelectors with an advanced event selector whose eventCategory field selector has Equals=[].
