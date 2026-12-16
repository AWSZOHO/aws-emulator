Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize.list-tags-for-foreign-service-arn-rejected
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize.list-tags-for-foreign-service-arn-rejected|run#13|AssertionError|assert message == expected, f"unexpected refusal message {message!r}"
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 91e558e68196c256d1184abc6ee775d6decce9c3

# Personalize pattern-constraint refusal quotes the rejected value and reports the regex with its ^/$ anchors, unlike AWS's validation sentence

> _Note: this issue was identified against the code base at commit `91e558e68196c256d1184abc6ee775d6decce9c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
ListTagsForResource called with an ARN belonging to another service is correctly refused HTTP 400 ValidationException, but the message the emulator renders for a @pattern violation is not AWS's wording for that error class. Two distinct defects in the pattern-violation arm of the Personalize input-validation message formatter are involved; both show up in the same sentence, and both must be closed. 2 causes.

Cause 1 of 2: the rejected value is spliced into the sentence. Failing check: personalize.list-tags-for-foreign-service-arn-rejected.
AWS: Smithy ListTagsForResource.resourceArn targets Arn, @required, @length min 0 max 256, @pattern "^arn:([a-z\\d-]+):personalize:.*:.*:.+$"; the operation declares InvalidInputException (httpError 400). The recorded refusal is HTTP 400 with error code ValidationException and the message "1 validation error detected: Value at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>". The fixed text is "<n> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: "; the variable parts are the violation count, the member path taken from the request, and the pattern taken from the model. For this member AWS does NOT quote the offending value — there is no "Value '<x>' at ..." clause.
Emulator: emits "1 validation error detected: Value 'arn:aws:s3:::<name>' at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ...", i.e. it inserts "'<rejected value>' " between "Value" and "at". (The value shown is whatever ARN the request carried; it is not part of the template.)
Why: a client or test that matches AWS's constraint sentence for a pattern violation, or that relays it to an operator, sees a sentence AWS never emits; it also leaks the caller-supplied ARN into a message AWS keeps value-free.
Fix: the pattern-violation arm of the constraint-violation message formatter used by the Personalize input validation layer (same formatter whose range arm is reported by open issue 20261209T092121Z-personalize-error-messages-diverge-from-aws-wording-on.md, Cause 2 — that issue covers maxResults @range only and does not cover the pattern arm or the anchor stripping below).
Traces: personalize.list-tags-for-foreign-service-arn-rejected.

Cause 2 of 2: the regex is reported with its anchors. Failing check: personalize.list-tags-for-foreign-service-arn-rejected.
AWS: the model's pattern trait is "^arn:([a-z\\d-]+):personalize:.*:.*:.+$", but the recorded validation sentence reports it anchor-stripped: "Member must satisfy regular expression pattern: arn:([a-z\\d-]+):personalize:.*:.*:.+" — the leading ^ and trailing $ are not part of the reported pattern. This is the general rule for Personalize pattern refusals, not a property of this one ARN.
Emulator: reports the trait verbatim, "Member must satisfy regular expression pattern: ^arn:([a-z\\d-]+):personalize:.*:.*:.+$", keeping both anchors.
Why: the pattern text is the part of the message clients key on to tell which constraint was violated; with the anchors attached an exact-match assertion on AWS's sentence fails, and an operator copying the regex out of the message gets a different expression than AWS documents.
Fix: the same pattern-violation formatter — strip a leading ^ and a trailing $ from the model pattern when rendering it into the message.
Traces: personalize.list-tags-for-foreign-service-arn-rejected.

## Evidence
Check personalize.list-tags-for-foreign-service-arn-rejected (group tag-lookup). The check creates a dataset group with tags, confirms ListTagsForResource lists them, then calls ListTagsForResource with an S3 ARN (arn:aws:s3:::<run-unique name>).
Error code: ValidationException in both AWS and the emulator (the code assertion passes).
Expected message (AWS): "1 validation error detected: Value at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:([a-z\\d-]+):personalize:.*:.*:.+"
Actual message (emulator): "1 validation error detected: Value 'arn:aws:s3:::sim2real-behav-pz-tagged-2bc744f9366c' at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:([a-z\\d-]+):personalize:.*:.*:.+$"
Assertion: check_personalize_list_tags_for_foreign_service_arn_rejected.py line 97, `assert message == expected` -> AssertionError: unexpected refusal message.
Two differences, both template-level and independent of the run-specific ARN: (a) the extra "'<value>' " clause after "Value"; (b) the ^ and $ retained around the reported regex.

## Steps to Reproduce
1. Boot the emulator and create a Personalize dataset group (CreateDatasetGroup name=<unique>, tags=[{tagKey:owner,tagValue:ranking},{tagKey:tier,tagValue:bronze}]); wait for ACTIVE.
2. Call ListTagsForResource(resourceArn=<that dataset group ARN>) and confirm it lists exactly those two tags.
3. Call ListTagsForResource(resourceArn="arn:aws:s3:::<any-bucket-name>") — an ARN of another service, which fails the resourceArn @pattern.
4. Read Error.Code and Error.Message from the 400 response. Code is ValidationException as expected; the message carries the quoted rejected value and the anchored regex instead of AWS's "1 validation error detected: Value at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:([a-z\\d-]+):personalize:.*:.*:.+".
5. Re-replay check personalize.list-tags-for-foreign-service-arn-rejected to confirm both causes are closed.
