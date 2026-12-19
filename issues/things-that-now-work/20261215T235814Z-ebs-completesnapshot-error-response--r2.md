Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.ebs#Ebs
Issue-Commit: 0f846842f02a54555cd7955db61f88b7912ddb5b

# The constraint-report refusal for a skip_validation header bypasses the crate's message fit, so the Message runs far past ErrorMessage @length 0..256

_Filed: 2026-12-15T23:58:14Z_
_Operation: CompleteSnapshot | Class: error-response_

> _Note: this issue was identified against the code base at commit `0f846842f02a54555cd7955db61f88b7912ddb5b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CompleteSnapshot` takes its four header members off the request boundary (`skip_validation = ["ChangedBlocksCount", "Checksum", "ChecksumAlgorithm", "ChecksumAggregationMethod"]`) and re-judges them in the framework's own constraint walk, then hands the resulting envelope straight to the MODELLED `ValidationException$Message` (`modelled_form_refusal`). That member targets `ErrorMessage`, which the model constrains to `@length` 0..256 — but nothing holds the envelope to it.

Two compounding reasons the envelope overruns:

1. The framework echoes the rejected value up to `MAX_ECHOED_VALUE = 256` characters, and the clause's own fixed text (`Value '…' at 'checksumAlgorithm' failed to satisfy constraint: Member must have length less than or equal to 32`) plus the envelope prefix adds ~150 characters on top of it. A 300-character `x-amz-Checksum-Algorithm` therefore produces a 409-character `Message` from ONE clause alone.
2. `envelope()` joins several clauses with `"; "` and caps nothing, and this operation's walk can accumulate up to five clauses for one request (a `ChangedBlocksCount` below its minimum, `Checksum` pattern/length, `ChecksumAlgorithm` pattern/length AND its enum value set, `ChecksumAggregationMethod` pattern/length AND its enum value set). The crate's own test row "an algorithm far past the modelled maximum length" already pins a CompleteSnapshot `Message` of roughly 750 characters.

Because these members carry `skip_validation`, no bound holds their values by the time the refusal names them — which is precisely the case the crate says `fitted_message` exists for, and the one refusal path of this operation that never goes through it. (`PutSnapshotBlock` puts the same envelope in the same modelled member through its own `header_constraint_refusal`/`validation` pair; it is already carrying an open `error-response` issue, so the one finding is filed here.)

## Evidence

The Smithy bound — `smithy_query(query="shape",shape="com.amazonaws.ebs#ValidationException")` reports `"Message": {"target": "ErrorMessage", "length": {"min": 0, "max": 256}}`, and `smithy_query(query="shape",shape="com.amazonaws.ebs#ErrorMessage")` reports `{"type": "string", "length": {"min": 0, "max": 256}}`.

The rule this crate states for itself:
- `services/service-com-amazonaws-ebs-ebs/src/state.rs:888-893`: "/// The `@length` maximum of `ErrorMessage`, the shape EVERY modelled error's `Message` /// member targets … `ValidationException$Message`, /// `ResourceNotFoundException$Message` and each sibling target that shape) … pub const ERROR_MESSAGE_MAX_LENGTH: usize = 256;"
- `services/service-com-amazonaws-ebs-ebs/src/state.rs:918-923`: "/// Needed because an echoed member's own bound does not bound the sentence that carries /// it: a member whose maximum is as large as the message member's … leaves no room for /// the fixed text, and **a header member whose constraints an operation takes off the /// request boundary has no enforced bound at all by the time a refusal names its value**. So /// the fit happens here, once, for every refusal this service words around a request value."

The code that breaks it:
- `services/service-com-amazonaws-ebs-ebs/src/ops/complete_snapshot.rs:210-212`: "if let Some(message) = header_constraint_refusal(&input) { return Err(modelled_form_refusal(message)); }"
- `services/service-com-amazonaws-ebs-ebs/src/ops/complete_snapshot.rs:409`: "::aws_smithy_schema_server::envelope(&validator.into_violations())" — the envelope goes out whole.
- `services/service-com-amazonaws-ebs-ebs/src/ops/complete_snapshot.rs:449-455`: "fn modelled_form_refusal(message: String) -> CompleteSnapshotError { CompleteSnapshotErrorModeled::ValidationException(ValidationException { message: Some(message), reason: None })" — no `fitted_message`, no bound.
- `services/service-com-amazonaws-ebs-ebs/src/ops/types/complete_snapshot_types.rs:41`: "skip_validation = [\"ChangedBlocksCount\", \"Checksum\", \"ChecksumAlgorithm\", \"ChecksumAggregationMethod\"]" — so no boundary bound holds these header values.

What the envelope can grow to (framework, citable):
- `vendor/smithy-schema-server/src/constraints.rs:406`: "const MAX_ECHOED_VALUE: usize = 256;"
- `vendor/smithy-schema-server/src/constraints.rs:1401-1415`: "pub fn envelope(violations: &[Violation]) -> Option<String> { … n => { let clauses: Vec<String> = violations.iter().map(Violation::message).collect(); Some(format!(\"{n} validation errors detected: {}\", clauses.join(\"; \")))" — no ceiling on the joined envelope.

The crate's own tests prove both halves of the inconsistency:
- `services/service-com-amazonaws-ebs-ebs/tests/all/judged_header_members_keep_their_modelled_form.rs:128`: "let far_past = \"A\".repeat(MAX_ECHOED_VALUE + 44);" (a 300-character algorithm), rows at :177-185 and the CompleteSnapshot assertion at :218-227 ("let mut with_enum = row.clauses.clone(); with_enum.push(clause(&echoed(&row.algorithm), \"checksumAlgorithm\", &enum_requirement(&[SUPPORTED_ALGORITHM]))); … assert_constraint_refusal(&complete_case, &completed, &constraint_report(&with_enum));") pin that whole over-long Message, and that suite asserts NO length for these rows.
- The same file :313-321 asserts the opposite rule for the in-form rows: "assert!(message.chars().count() <= ERROR_MESSAGE_MAX_LENGTH, \"case {case:?}: expected a Message of at most {ERROR_MESSAGE_MAX_LENGTH} characters …\")", with `ERROR_MESSAGE_MAX_LENGTH: usize = 256` declared at :69 from the model.
- `services/service-com-amazonaws-ebs-ebs/tests/all/refusal_messages_fit_the_modelled_length.rs:84-89` asserts the same bound for every sentence the service words around a request value.
Rendering the test's pinned string: "1 validation error detected: " (29) + "Value '" (7) + 256 echoed characters + "... [300 bytes]" (15) + "' at 'checksumAlgorithm' failed to satisfy constraint: " (55) + "Member must have length less than or equal to 32" (47) = 409 characters; CompleteSnapshot adds the enum clause for the same 300-character value, taking the Message past 700.

## Steps to Reproduce

1. Mount the ebs service and POST /snapshots with {"VolumeSize": 1} to mint a pending snapshot.
2. PUT /snapshots/{snap}/blocks/0 with a 524288-byte payload, x-amz-Data-Length: 524288, x-amz-Checksum-Algorithm: SHA256 and the block's Base64 SHA256 checksum.
3. POST /snapshots/completion/{snap} with x-amz-ChangedBlocksCount: 1 and x-amz-Checksum-Algorithm set to 300 repetitions of 'A'.
4. Observe HTTP 400 ValidationException; measure Message: the length clause alone renders 409 characters and the enum clause for the same member pushes it past 700.
5. Compare with com.amazonaws.ebs#ErrorMessage @length 0..256 (the shape ValidationException$Message targets) and with the crate's own assertion in tests/all/judged_header_members_keep_their_modelled_form.rs:313-321, which holds this very operation's other refusals to 256 characters.
6. Repeat with x-amz-Checksum set to 300 characters outside ^[A-Za-z0-9+/=]+$ for the same overrun through the sibling header.
