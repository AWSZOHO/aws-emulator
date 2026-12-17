Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: textract.create-project-duplicate-name-rejected textract.create-project-repeated-token-returns-same-project textract.create-blueprint-duplicate-name-rejected textract.delete-blueprint-frees-name-for-new-blueprint textract.start-document-insights-deleted-blueprint-rejected textract.list-projects-tracks-create-and-delete textract.create-blueprint-unknown-inference-type-rejected textract.list-blueprints-includes-created-then-omits-deleted textract.start-document-insights-docx-input-rejected textract.start-document-insights-output-prefix-write-denied-rejected
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: textract.create-project-duplicate-name-rejected|run#10|AssertionError|assert refused == expected, f"reusing the name gave {refused!r}, expected {expected!r}"
Issue-Key: textract.create-project-repeated-token-returns-same-project|run#14|AssertionError|assert refusal == expected, f"the same name under a new client token was refused with {refusal!r}"
Issue-Key: textract.create-blueprint-duplicate-name-rejected|run#8|AssertionError|assert message == "A blueprint with the same name already exists.", (
Issue-Key: textract.delete-blueprint-frees-name-for-new-blueprint|run#10|AssertionError|assert after == gone, f"reading the deleted blueprint gave {after!r}"
Issue-Key: textract.start-document-insights-deleted-blueprint-rejected|run#13|AssertionError|assert gone == ("ResourceNotFoundException", "The requested blueprint was not found."), (
Issue-Key: textract.list-projects-tracks-create-and-delete|run#15|AssertionError|assert (code, msg) == ("ResourceNotFoundException", "The requested project was not found."), (
Issue-Key: textract.create-blueprint-unknown-inference-type-rejected|run#3|AssertionError|raise AssertionError(f"an unknown inferenceType was accepted: {made['BlueprintArn']!r}")
Issue-Key: textract.list-blueprints-includes-created-then-omits-deleted|run#13|AssertionError|assert public, "ListBlueprints(SERVICE) returned no public blueprints"
Issue-Key: textract.start-document-insights-docx-input-rejected|_start_refusal#16|AssertionError|raise AssertionError(
Issue-Key: textract.start-document-insights-output-prefix-write-denied-rejected|_refused_start#16|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.textract#Textract
Issue-Trace-Services: com.amazonaws.textract#Textract
Issue-Commit: b9a19252c9379487c74376eb743a957120817e72

# Textract control plane: four refusal messages are emulator-authored, CreateBlueprint skips schema validation, ListBlueprints(SERVICE) is empty, and StartDocumentInsights validates neither input format nor output-prefix writability

> _Note: this issue was identified against the code base at commit `b9a19252c9379487c74376eb743a957120817e72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDocumentInsights

## Description
Eight root causes in the Textract intelligence control plane (blueprints, projects, document-insights starts), all grounded in failing behavioral checks of this suite. Four are refusal messages the emulator authored instead of AWS's sentence, two are validations the emulator does not perform, one is a listing that answers empty, and one is a pre-flight access check that never runs. Related open issues exist but none of these checks is marked OWNED by one: 20261216T202127Z-textract-control-plane-refusals-carry-emulator-authored-message.md covers the CreateBlueprint/GetBlueprint/GetProject message constants from the WIRE corpus (Causes 2-4 here are the same constants seen from the behavioral suite, and Cause 1 is a constant it does NOT name), and 20261216T202127Z-textract-blueprint-lifecycle-accepts-invalid-schemas-deletes-versioned.md covers blueprint-schema validation from the wire corpus (Cause 5 here is the same validator reached through CreateBlueprint's public API). Causes 6-8 are not named by any open issue.

Cause 1 of 8: CreateProject's duplicate-name ConflictException carries the wrong message.
AWS: Smithy: CreateProject errors include ConflictException (httpError 400, members Message/Code, doc "Updating or deleting a resource can cause an inconsistent state"); CreateProjectRequest$ProjectName is a @required unique name. The model does not state message text, so recorded behavior only: HTTP 400, code ConflictException, Message "A project with the same name already exists." The whole sentence is FIXED text for this error class — it names no project, ARN or id, because the name the caller sent is already in its own request; there are no variable parts to fill.
Emulator: HTTP 400, code ConflictException, Message "A project with that name already exists." (PROJECT_NAME_IN_USE_MESSAGE).
Why: a client that keys name-collision handling on the refusal sentence (log assertions, user-facing surfacing, test fixtures) never matches, so the collision path does not fire.
Fix: the duplicate-name message constant CreateProject's ConflictException is built from, in the service's shared refusal text (state/intelligence.rs:158).
Traces: textract.create-project-duplicate-name-rejected, textract.create-project-repeated-token-returns-same-project (the second reuses a taken name under a FRESH ClientRequestToken and gets the same wrong sentence).

Cause 2 of 8: CreateBlueprint's duplicate-name ConflictException carries the wrong message.
AWS: Smithy: CreateBlueprint errors include ConflictException (httpError 400); BlueprintName is @required and unique. Recorded behavior only: HTTP 400, Message "A blueprint with the same name already exists." — entirely fixed text, no request-derived parts.
Emulator: HTTP 400, Message "A blueprint with that name already exists." (BLUEPRINT_NAME_IN_USE_MESSAGE).
Why: as Cause 1, for blueprint names.
Fix: the same shared refusal-text module (state/intelligence.rs:162).
Traces: textract.create-blueprint-duplicate-name-rejected.

Cause 3 of 8: every blueprint not-found refusal carries the wrong message.
AWS: Smithy: GetBlueprint/DeleteBlueprint model ResourceNotFoundException (httpError 400, doc "Returned when an operation tried to access a nonexistent resource"). Recorded behavior only: HTTP 400, Message "The requested blueprint was not found." — fixed text; the ARN is not echoed, so there are no variable parts.
Emulator: HTTP 400, Message "Blueprint not found." (BLUEPRINT_NOT_FOUND_MESSAGE), on GetBlueprint of a deleted ARN and on a repeated DeleteBlueprint of the same ARN.
Why: a caller cannot distinguish AWS's not-found wording from the emulator's, and teardown/retry code that matches the sentence treats a deleted blueprint as an unknown failure.
Fix: the shared blueprint not-found message constant (state/intelligence.rs:146).
Traces: textract.delete-blueprint-frees-name-for-new-blueprint, textract.start-document-insights-deleted-blueprint-rejected.

Cause 4 of 8: every project not-found refusal carries the wrong message.
AWS: Smithy: the project-addressed reads model ResourceNotFoundException (httpError 400). Recorded behavior only: HTTP 400, Message "The requested project was not found." — fixed text.
Emulator: HTTP 400, Message "Project not found." (PROJECT_NOT_FOUND_MESSAGE), when reading a deleted ProjectArn.
Why: as Cause 3, for projects.
Fix: the shared project not-found message constant (state/intelligence.rs:142).
Traces: textract.list-projects-tracks-create-and-delete.

Cause 5 of 8: CreateBlueprint accepts a schema whose field inferenceType is outside the Blueprint schema vocabulary.
AWS: Smithy: CreateBlueprintRequest$Schema (BlueprintSchema, @required, @length 1..100000) "defines the fields to extract and their expected structure"; CreateBlueprint models ValidationException (httpError 400, doc "Indicates that a request was not valid"). AWS validates the document against the Textract Blueprint schema, not merely that it parses: a property whose inferenceType is neither "explicit" nor "inferred" is refused with HTTP 400, code ValidationException and Message "The provided blueprint schema is not valid. Blueprint has invalid schema\n1 JSON schema incompatible with Textract Blueprint schema". Fixed text: the lead sentence "The provided blueprint schema is not valid." and the trailing detail line "JSON schema incompatible with Textract Blueprint schema"; the leading number on the detail line is the count of violations found in the submitted Schema, i.e. taken from the request.
Emulator: HTTP 200 with a minted BlueprintArn (the check saw arn:...:blueprint/<id> returned for a schema whose single property carries inferenceType "estimated"); the blueprint is stored and the name is consumed.
Why: a client that submits a malformed blueprint is told it exists, then runs document insights under a schema AWS would never have accepted, and never exercises the validation-failure path it must handle in production.
Fix: CreateBlueprint's validation — the blueprint-schema validator behind it must check each property's inferenceType (and the surrounding class/properties structure) against the Textract Blueprint schema rather than accepting any JSON object, and raise ValidationException with AWS's message.
Traces: textract.create-blueprint-unknown-inference-type-rejected.

Cause 6 of 8: ListBlueprints(ResourceOwner=SERVICE) returns an empty Blueprints list.
AWS: Smithy: ListBlueprintsRequest$ResourceOwner targets enum ResourceOwner with values ACCOUNT and SERVICE; ListBlueprintsResponse$Blueprints is @required. BlueprintArn's pattern admits service-owned ARNs of the form arn:aws*:textract:<region>:aws:blueprint/public-<name>. Recorded behavior only: the SERVICE owner answers HTTP 200 with a non-empty list of service-owned (public-*) blueprint summaries, none of them in the caller's account.
Emulator: HTTP 200 with Blueprints == [] for ResourceOwner SERVICE (no NextToken), so no public blueprint exists at all; the ACCOUNT listing is unaffected.
Why: a client that discovers AWS's public blueprints to run insights without authoring a schema finds nothing to select, and code that asserts the catalogue is non-empty cannot run against the emulator.
Fix: the ListBlueprints selection/state — the service-owned blueprint catalogue must be seeded in the intelligence store and returned under ResourceOwner SERVICE (never under ACCOUNT, and never mixed with account-owned ARNs).
Traces: textract.list-blueprints-includes-created-then-omits-deleted.

Cause 7 of 8: StartDocumentInsights accepts an unsupported input document format instead of refusing the start.
AWS: Smithy: StartDocumentInsights models ValidationException (httpError 400, members Message/Code) and takes InputConfiguration (@required) naming the S3 object. AWS validates the input file type at START time: a Word (DOCX) object is refused synchronously with HTTP 400, code ValidationException and Message "The format of the input document isn't supported." — fixed text for that class (no file name or type echoed) — and NO job is created, so nothing is written under the requested output prefix.
Emulator: StartDocumentInsights returns 200 with a JobArn, and the job later reaches terminal Status "FAILED" with ErrorType "UnsupportedDocumentException" and ErrorMessage "Request has unsupported document format" (the synchronous AnalyzeDocument wording, reported asynchronously).
Why: the refusal moves from a synchronous 400 the caller handles at the call site to a job failure minutes later; a client's submit path appears to succeed, it tracks a JobArn AWS never minted, and quota/retry logic keyed on the start refusal never runs.
Fix: StartDocumentInsights' validation — probe the input object's format before minting a job and answer the modeled ValidationException with AWS's sentence; start no job and write nothing under OutputConfiguration when the format is unsupported.
Traces: textract.start-document-insights-docx-input-rejected.

Cause 8 of 8: StartDocumentInsights does not check that it can write under the output prefix.
AWS: Smithy: StartDocumentInsights models AccessDeniedException (httpError 400, doc "You aren't authorized to perform the action") and OutputConfiguration is @required. AWS performs a write access check against the output prefix at start time (it leaves a .s3_access_check object under a writable prefix); when a bucket policy denies s3:PutObject under that prefix the start is refused with HTTP 400, code AccessDeniedException and Message "Access Denied. Check S3 URIs and read/write permissions." — fixed text — and no job is created and no object appears under the denied prefix.
Emulator: the start is accepted (200 with a JobArn) and the job runs to terminal Status "FAILED"; no access check is performed, so neither the synchronous refusal nor the access-check object exists.
Why: a caller that mis-scopes its output prefix learns about it only from a failed job instead of from the start call, and tooling that waits for the access-check object or matches the AccessDeniedException sentence never sees either.
Fix: StartDocumentInsights' handler — perform the output-prefix write probe (through this emulator's S3, honouring its bucket policy evaluation) before minting the JobArn, answer AccessDeniedException with AWS's message on denial, and leave the access-check object when the probe succeeds.
Traces: textract.start-document-insights-output-prefix-write-denied-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator (service heading '### textract'):
- [mismatch] textract.create-project-duplicate-name-rejected: "reusing the name gave ('ConflictException', 'A project with that name already exists.'), expected ('ConflictException', 'A project with the same name already exists.')".
- [mismatch] textract.create-project-repeated-token-returns-same-project: "the same name under a new client token was refused with ('ConflictException', 'A project with that name already exists.')".
- [mismatch] textract.create-blueprint-duplicate-name-rejected: "duplicate-name message was 'A blueprint with that name already exists.'" (expected 'A blueprint with the same name already exists.').
- [mismatch] textract.delete-blueprint-frees-name-for-new-blueprint: "reading the deleted blueprint gave ('ResourceNotFoundException', 'Blueprint not found.')" (expected 'The requested blueprint was not found.').
- [mismatch] textract.start-document-insights-deleted-blueprint-rejected: "reading the deleted blueprint answered ('ResourceNotFoundException', 'Blueprint not found.')" (same expectation).
- [mismatch] textract.list-projects-tracks-create-and-delete: "reading the deleted project gave 'ResourceNotFoundException' 'Project not found.'" (expected 'The requested project was not found.').
- [mismatch] textract.create-blueprint-unknown-inference-type-rejected: "an unknown inferenceType was accepted: 'arn:aws:textract:us-west-2:<account>:blueprint/<id>'" where a 400 ValidationException was expected.
- [mismatch] textract.list-blueprints-includes-created-then-omits-deleted: "ListBlueprints(SERVICE) returned no public blueprints" (the ACCOUNT assertions before it passed).
- [mismatch] textract.start-document-insights-docx-input-rejected: "StartDocumentInsights accepted the DOCX input; the job ended 'FAILED' with 'UnsupportedDocumentException': 'Request has unsupported document format'" where ('ValidationException', "The format of the input document isn't supported.") was expected from the start call.
- [mismatch] textract.start-document-insights-output-prefix-write-denied-rejected: "the start into the write-denied prefix was accepted; the job ended 'FAILED'" where ('AccessDeniedException', 'Access Denied. Check S3 URIs and read/write permissions.') was expected from the start call.
Emulator message sources: services/service-com-amazonaws-textract-textract/src/state/intelligence.rs lines 142 (PROJECT_NOT_FOUND_MESSAGE), 146 (BLUEPRINT_NOT_FOUND_MESSAGE), 158 (PROJECT_NAME_IN_USE_MESSAGE), 162 (BLUEPRINT_NAME_IN_USE_MESSAGE).

## Steps to Reproduce
1. Run the behavioral suite (simparity-behavioral-aws-v1) against the emulator and look at the '### textract' section.
2. Cause 1: CreateProject a project, then CreateProject the same ProjectName again (once with the same ClientRequestToken, once with a fresh one) — the second call answers ConflictException with 'A project with that name already exists.' instead of 'A project with the same name already exists.'.
3. Cause 2: CreateBlueprint a blueprint, then CreateBlueprint the same BlueprintName — ConflictException message reads 'A blueprint with that name already exists.'.
4. Causes 3/4: DeleteBlueprint (resp. DeleteProject) then GetBlueprint/GetProject on the deleted ARN, and DeleteBlueprint the same ARN a second time — ResourceNotFoundException messages read 'Blueprint not found.' / 'Project not found.'.
5. Cause 5: CreateBlueprint with Schema {"class":"GymPass",...,"properties":{"MemberSince":{"type":"string","inferenceType":"estimated",...}}} — answered 200 with a BlueprintArn instead of a 400 ValidationException.
6. Cause 6: ListBlueprints(ResourceOwner='SERVICE'), paging until NextToken is absent — Blueprints is empty.
7. Cause 7: put a DOCX object in S3 and call StartDocumentInsights with InputConfiguration.S3Uri naming it — answered 200 with a JobArn; GetDocumentInsights later reports FAILED/UnsupportedDocumentException.
8. Cause 8: put a bucket policy denying s3:PutObject under 'locked/*', then StartDocumentInsights with OutputConfiguration.S3Uri 's3://<bucket>/locked/results' — answered 200 with a JobArn (and no .s3_access_check object is written under an allowed prefix either).
