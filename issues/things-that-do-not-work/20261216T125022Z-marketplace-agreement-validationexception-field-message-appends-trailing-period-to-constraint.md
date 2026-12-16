Issue-Source: trace-sweep-divergence
Issue-Trace: marketplace-agreement-validation-error-paths
Issue-Step: task#2
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: marketplace-agreement-validation-error-paths
Issue-Shape-Id: com.amazonaws.marketplaceagreement#AWSMPCommerceService_v20200301
Issue-Key: marketplace-agreement|ListAgreementCancellationRequests|4xx->4xx|$.fields[name="partyType"].message
Issue-Finder-Service: com.amazonaws.marketplaceagreement#AWSMPCommerceService_v20200301
Issue-Trace-Services: com.amazonaws.marketplaceagreement#AWSMPCommerceService_v20200301
Issue-Commit: 0ba049b38a1d462f687724ef553b0e8170b977ad

# ValidationException field message appends trailing period to constraint text

> _Note: this issue was identified against the code base at commit `0ba049b38a1d462f687724ef553b0e8170b977ad`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAgreementCancellationRequests

## Description
The per-field message the emulator puts in ValidationException.fields[] does not match AWS's wording: it appends a trailing period that AWS does not emit.

Cause 1 of 1: ListAgreementCancellationRequests rejects a request whose `partyType` violates its modelled input constraints. Both AWS and the emulator answer HTTP 400 ValidationException and both report the offending member under `fields[]` with `name` = "partyType", so the status, the error code and the field targeting are already right. Only the field's `message` text diverges.

AWS: Smithy model com.amazonaws.marketplaceagreement — ListAgreementCancellationRequests.partyType is @required, target PartyType with @length min 1 / max 32 and @pattern "^[A-Za-z]+$"; the operation models ValidationException (client error, httpError 400) whose `fields` member is a ValidationExceptionFieldList of ValidationExceptionField{name, message}, both @required. The model documents ValidationExceptionField.message only as "See applicable actions.", so it does not pin the sentence; recorded behavior only for the exact text. The recording shows AWS answering HTTP 400 with the field entry name="partyType" and message exactly "Member is invalid" — fixed text with NO terminating period. The whole string is fixed text for this error class; nothing in it is substituted from the request (the member being complained about is carried by the sibling `name` field, not interpolated into the message).

Emulator: answers HTTP 400 ValidationException with $.fields[name="partyType"].message = "Member is invalid." — the same sentence with a trailing '.' appended. Replay verdict `mismatch`, expected_status 400 / actual_status 400, divergence key keys=$.fields[name="partyType"].message, detail: value_mismatch (expected 'Member is invalid', got 'Member is invalid.').

Why: ValidationExceptionField.message is a wire-visible string clients surface and test against. A client that string-matches or snapshot-compares the field message (a common pattern in contract tests and in SDK/CLI error-rendering assertions) sees a value that never occurs against real AWS Marketplace Agreement Service, and UIs that concatenate the field message with their own punctuation render a doubled period. Because the status and error code are correct, the fault is silent: the request fails exactly as it should and only the human-readable detail is wrong, so it escapes any check that only inspects the error code.

Fix: the shared constraint-validation message builder that formats ValidationExceptionField entries for this service's input validation — the per-member message template must emit the fixed text without a terminating period for every member it rejects, not just `partyType`. Do not special-case this one operation: the same builder feeds every operation in the service that models ValidationException, so the punctuation must be corrected at the template, and any sibling templates (missing-member, pattern, length, range) should be checked for the same appended period.

Traces: fixture marketplace-agreement-validation-error-paths, step task#2 (ListAgreementCancellationRequests, invalid `partyType`) is the only recorded example; its cluster has no other members.

## Evidence
Fixture marketplace-agreement-validation-error-paths, step task#2, operation ListAgreementCancellationRequests.

Expected (recorded AWS): HTTP 400, ValidationException, $.fields[name="partyType"].message == "Member is invalid"
Actual (emulator):       HTTP 400, ValidationException, $.fields[name="partyType"].message == "Member is invalid."

Replay verdict: mismatch. expected_status 400, actual_status 400.
divergence_key: service=marketplace-agreement|ListAgreementCancellationRequests|status=400->400|keys=$.fields[name="partyType"].message
detail: $.fields[name="partyType"].message: value_mismatch (expected 'Member is invalid', got 'Member is invalid.')
affected_count: 1 (marketplace-agreement-validation-error-paths#task#2)

Message anatomy: "Member is invalid" is entirely fixed text for this error class; the member name is carried separately in the sibling ValidationExceptionField.name ("partyType"), so no part of the message is request- or state-derived. The divergence is the single appended '.' character.

Model references (smithy_query): ListAgreementCancellationRequests.partyType — required, @length{min 1,max 32}, @pattern ^[A-Za-z]+$; errors include ValidationException (client, httpError 400); ValidationException.fields -> ValidationExceptionFieldList of ValidationExceptionField{name: BoundedString required, message: BoundedString required}.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture `marketplace-agreement-validation-error-paths`, step `task#2`: call ListAgreementCancellationRequests with a `partyType` value that violates its modelled constraints (@length 1..32, @pattern ^[A-Za-z]+$) so the service must raise ValidationException.
3. Observe the 400 ValidationException body and read the `fields` entry whose `name` is "partyType".
4. Expected: its `message` is "Member is invalid" with no terminating period. Actual: "Member is invalid." with a trailing period, so the step is reported as a mismatch on key $.fields[name="partyType"].message while the status stays 400.
