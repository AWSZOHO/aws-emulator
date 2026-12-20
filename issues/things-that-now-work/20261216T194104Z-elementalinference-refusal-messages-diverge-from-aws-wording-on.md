Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elementalinference.create-question-set-duplicate-question-name-rejected elementalinference.create-question-set-without-questions-rejected elementalinference.create-question-set-version-stale-sha256-rejected elementalinference.delete-function-referenced-by-feed-rejected elementalinference.update-function-passthrough-frames-rejected
Issue-Shape-Id: com.amazonaws.elementalinference#ElementalInference
Issue-Key: elementalinference.create-question-set-duplicate-question-name-rejected|run#6|AssertionError|assert clash == expected, f"a duplicated question name gave {clash!r}, expected {expected!r}"
Issue-Key: elementalinference.create-question-set-without-questions-rejected|run#8|AssertionError|assert empty == expected, f"a create with no lists gave {empty!r}, expected {expected!r}"
Issue-Key: elementalinference.create-question-set-version-stale-sha256-rejected|run#13|AssertionError|assert got == ("ConflictException", _STALE), f"publishing with the superseded sha256 gave {got!r}"
Issue-Key: elementalinference.delete-function-referenced-by-feed-rejected|run#19|AssertionError|assert refused == (
Issue-Key: elementalinference.update-function-passthrough-frames-rejected|run#8|AssertionError|assert got == ("ValidationException", _REFUSED), (
Issue-Finder-Service: com.amazonaws.elementalinference#ElementalInference
Issue-Trace-Services: com.amazonaws.elementalinference#ElementalInference
Issue-Commit: cb1af06f728102bbfed03ae0d38c7c7d491922d5

# ElementalInference refusal messages diverge from AWS wording on question-set validation, stale-sha256 publish, DeleteFunction reference conflict and the passthrough media.frames rule (5 causes)

> _Note: this issue was identified against the code base at commit `cb1af06f728102bbfed03ae0d38c7c7d491922d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateQuestionSet

## Description
Five net-new root causes, all in this service's refusal MESSAGES. In every case the HTTP status and the error code the emulator answers with are correct (400 ValidationException / 409 ConflictException as modelled), but the message text is the emulator's own sentence rather than the sentence AWS emits for that error class. An error message is part of the contract: clients, SDK wrappers and operator tooling surface and match on it.

Cause 1 of 5 — CreateQuestionSet duplicate question name.
AWS: recorded behavior only (the Smithy model documents the RULE — CreateQuestionSet: "The name of each question must be unique across all three types" — but not the message; CreateQuestionSet models ValidationException, HTTP 400). The recording shows 400 ValidationException with the message template "Question name <questionName> is used more than once. Question names must be unique within a question set." Fixed text: "Question name " … " is used more than once. Question names must be unique within a question set."; the only variable part is <questionName>, the duplicated question's name taken from the request.
Emulator: answers ValidationException with "The question name <questionName> is used more than once. The name of each question must be unique across all three types." — a different leading clause ("The question name" vs "Question name") and a different second sentence.
Why: a client that reports or matches the service's validation message gets text AWS never emits; a message-based dispatch on the uniqueness refusal never fires.
Fix: the shared question-set content validator that both CreateQuestionSet and UpdateQuestionSet call.
Traces: elementalinference.create-question-set-duplicate-question-name-rejected; state helper at services/service-com-amazonaws-elementalinference-elementalinference/src/state/question_sets.rs lines 106-111 (invalid_question_set_message), reached from src/ops/create_question_set.rs lines 261-266.

Cause 2 of 5 — CreateQuestionSet with no question in any list.
AWS: recorded behavior only (model rule: CreateQuestionSet "You must specify at least one question"; errors include ValidationException, HTTP 400). The recording shows 400 ValidationException with the message "A question set must have at least one question." — entirely fixed text, no variable part.
Emulator: answers ValidationException with "A question set must contain at least one question. Specify at least one of yesNo, yesNoPerOption, and chooseOne, and try again." Both the omitted-lists request and the three-empty-lists request get this emulator-authored sentence.
Why: same as cause 1 — the refusal is correctly classified but carries text AWS does not emit, so a caller cannot recognise the documented refusal from its message.
Fix: the same shared question-set content validator.
Traces: elementalinference.create-question-set-without-questions-rejected; src/state/question_sets.rs lines 96-103.

Cause 3 of 5 — CreateQuestionSetVersion with a superseded sha256.
AWS: recorded behavior only (CreateQuestionSetVersion models ConflictException, HTTP 409, retryable; sha256 is documented as the hash "so that Elemental Inference publishes DRAFT only if it hasn't changed"). The recording shows 409 ConflictException with the message "The question set's DRAFT has changed since you read it, so its sha256 no longer matches. Get the question set and try again." — entirely fixed text; it states no hash value.
Emulator: answers ConflictException with "The DRAFT version of this question set has the SHA-256 hash <currentDraftSha256>. Read the question set again and retry with the hash of the DRAFT you want to publish." — different wording, and it discloses the current DRAFT hash, which AWS's sentence does not carry at all (the hex digest in the replay output is one run's value, not part of any template).
Why: a client comparing the conflict message, or one that does not expect state to be echoed into the refusal, diverges; the message also leaks the server-side hash into an error text AWS keeps value-free.
Fix: the stale-hash refusal builder used by CreateQuestionSetVersion.
Traces: elementalinference.create-question-set-version-stale-sha256-rejected; src/state/question_sets.rs lines 377-382 (question_set_sha256_mismatch_message).

Cause 4 of 5 — DeleteFunction while a feed references the function.
AWS: recorded behavior only (DeleteFunction models ConflictException, HTTP 409; the operation's docs state the rule, including "A disabled function output still references the function"). The recording shows 409 ConflictException with the message template "Cannot delete function because it is referenced by <n> feed(s). Remove the function output from those feeds, or delete the feeds, then try again. A disabled output still references the function. GetFunction lists the feeds in references." Fixed text: everything but <n>; the only variable part is <n>, the number of feeds currently referencing the function, taken from state (the same count GetFunction's references list has).
Emulator: answers ConflictException with "This function is referenced by <n> feed(s). Remove the function output from each feed that references it, or delete those feeds, and try again." — a different opening clause and two whole sentences of AWS's message (the disabled-output note and the GetFunction pointer) missing.
Why: the caller loses the guidance AWS's refusal carries (that a DISABLED output still holds the reference, and where to find the referencing feeds), and message-based matching fails.
Fix: the referenced-function conflict message builder DeleteFunction uses.
Traces: elementalinference.delete-function-referenced-by-feed-rejected; src/state/functions.rs lines 238-243 (function_referenced_message).

Cause 5 of 5 — UpdateFunction setting a passthrough function's requestExpression to read media.frames.
AWS: recorded behavior only (UpdateFunction models ValidationException, HTTP 400; the model documents the rule on PassthroughFunctionTarget / requestExpression — "For a passthrough target, it can't reference media.frames"). The recording shows 400 ValidationException with the message "A passthrough function invokes no model, so its request expression can't reference media.frames. Remove it, or use a Bedrock target." — entirely fixed text, no variable part.
Emulator: answers ValidationException with the single clause "A passthrough function can't reference media.frames." — AWS's reason clause ("invokes no model") and its remedy clause ("Remove it, or use a Bedrock target.") are absent.
Why: the refusal no longer tells the caller why the expression is inadmissible or what the alternative is, and does not match the text AWS emits.
Fix: the passthrough/frames validation message used by CreateFunction and UpdateFunction.
Traces: elementalinference.update-function-passthrough-frames-rejected; src/state/functions.rs lines 174-182 (passthrough_frames_message).

## Evidence
Behavioral replay, service elementalinference (32/39 passed).

1) create-question-set-duplicate-question-name-rejected
   expected: ('ValidationException', 'Question name closing_titles is used more than once. Question names must be unique within a question set.')
   actual:   ('ValidationException', 'The question name closing_titles is used more than once. The name of each question must be unique across all three types.')
   ('closing_titles' is the request's duplicated question name — the variable part; the rest is template text.)

2) create-question-set-without-questions-rejected
   expected: ('ValidationException', 'A question set must have at least one question.')
   actual:   ('ValidationException', 'A question set must contain at least one question. Specify at least one of yesNo, yesNoPerOption, and chooseOne, and try again.')

3) create-question-set-version-stale-sha256-rejected
   expected: ('ConflictException', "The question set's DRAFT has changed since you read it, so its sha256 no longer matches. Get the question set and try again.")
   actual:   ('ConflictException', 'The DRAFT version of this question set has the SHA-256 hash <64-hex digest of the current DRAFT>. Read the question set again and retry with the hash of the DRAFT you want to publish.')
   (The hex digest differs per run and is not part of any template — AWS's message carries no hash at all.)

4) delete-function-referenced-by-feed-rejected
   expected: ('ConflictException', 'Cannot delete function because it is referenced by <n> feed(s). Remove the function output from those feeds, or delete the feeds, then try again. A disabled output still references the function. GetFunction lists the feeds in references.')
   actual:   ('ConflictException', 'This function is referenced by <n> feed(s). Remove the function output from each feed that references it, or delete those feeds, and try again.')
   (<n> = number of referencing feeds, 1 in the replay; status 409 and the REFERENCED function state are otherwise correct.)

5) update-function-passthrough-frames-rejected
   expected: ('ValidationException', "A passthrough function invokes no model, so its request expression can't reference media.frames. Remove it, or use a Bedrock target.")
   actual:   ('ValidationException', "A passthrough function can't reference media.frames.")

In all five the HTTP status and error code match AWS; only the message text diverges. Not covered by the open issue 20261029T183811Z-elementalinference-archived-feed-association-refusal-searchfixtures-7-day.md, which carries the ARCHIVED-feed association and SearchFixtures 7-day-window refusals (the two checks the report marks OWNED).

## Steps to Reproduce
Against the emulator's elementalinference endpoint:

1. Duplicate question name: CreateQuestionSet(name=<new name>, yesNo=[{name:'closing_titles',question:...}], chooseOne=[{name:'closing_titles',question:...,options:[2 options]}]). Read Error.Code/Error.Message — expect ValidationException 'Question name closing_titles is used more than once. Question names must be unique within a question set.'
2. No questions: CreateQuestionSet(name=<new name>) and CreateQuestionSet(name=<new name>, yesNo=[], yesNoPerOption=[], chooseOne=[]). Expect ValidationException 'A question set must have at least one question.' for both.
3. Stale sha256: CreateQuestionSet(...) -> record sha256; UpdateQuestionSet(id, yesNo=[...]) so the DRAFT hash changes; CreateQuestionSetVersion(id, sha256=<the first, now superseded hash>). Expect 409 ConflictException "The question set's DRAFT has changed since you read it, so its sha256 no longer matches. Get the question set and try again." with no hash in the text.
4. DeleteFunction conflict: CreateFunction(target={passthrough:{}}, requestExpression='{"tick": 1}'); wait for AVAILABLE; CreateFeed with an output whose outputConfig.function.functionArn is that function and status DISABLED; wait until GetFunction reports REFERENCED; DeleteFunction(id). Expect 409 ConflictException 'Cannot delete function because it is referenced by 1 feed(s). Remove the function output from those feeds, or delete the feeds, then try again. A disabled output still references the function. GetFunction lists the feeds in references.'
5. Passthrough frames: CreateFunction(target={passthrough:{}}, requestExpression='{"mood": media.contextual.scene.mood}'); wait for AVAILABLE; UpdateFunction(id, requestExpression='{"images": $count(media.frames)}'). Expect 400 ValidationException "A passthrough function invokes no model, so its request expression can't reference media.frames. Remove it, or use a Bedrock target."
