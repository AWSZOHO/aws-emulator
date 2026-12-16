Issue-Source: trace-sweep-divergence
Issue-Trace: codecommit-get-blob-missing-blob-id-rejected
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codecommit-get-blob-missing-blob-id-rejected codecommit-merge-options-commit-required
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit|GetBlob|4xx->4xx|$.message
Issue-Key: codecommit|GetMergeOptions|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: f13c9ffd9ac688682750734e00fb598299bd77e1

# CodeCommit required-parameter refusals carry an error message the recorded AWS response omits (2 causes)

> _Note: this issue was identified against the code base at commit `f13c9ffd9ac688682750734e00fb598299bd77e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBlob

## Description
Two causes, one shared fault: when a required input member is absent from the request, the codecommit error path refuses with the correct HTTP status and the correct error type, but it also synthesizes a `message` member ('<memberName> is required.') that the recorded AWS response for that same call does not carry at all. The field set of the error body therefore diverges from AWS on this refusal class.

Cause 1 of 2: GetBlob called with a valid repositoryName and no blobId.

AWS: Smithy (services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json): GetBlobInput.blobId targets ObjectId and is @required; the operation's modeled errors include BlobIdRequiredException (errorKind client, httpError 400), whose sole member is `message`. The recorded response for the call that omits blobId is HTTP 400 carrying the error type and NO `message` member — recorded behavior only for that absence: the model permits `message` but the recording shows AWS does not populate it on this absent-member refusal. Status and error code are taken from the recorded response (HTTP 400, the blob-id-required error type), and both match; only the presence of `message` diverges. Hypothesis: AWS rejects a wholly absent required member in request validation, emitting the bare error type, and reserves the '<memberName> is required.' message text for the refusal raised once the member is present but empty/invalid.

Emulator: HTTP 400 with the matching error type, but the body additionally carries $.message = 'blobId is required.' (expected None, got 'blobId is required.'). In that string 'blobId' is the omitted input member's name taken from the request and ' is required.' is fixed text the emulator's shared required-member formatter appends — none of it appears in AWS's recorded body for this call.

Why: a client that treats a non-empty `message` as the authoritative human-readable reason reports a reason AWS never returned, and any consumer that compares the error payload's field set (contract tests, error-body normalizers, SDK error-shape round-trips) sees a member AWS does not send, so error handling calibrated against AWS diverges on exactly the malformed-request path it is meant to cover.

Fix: the GetBlob input validation / the shared required-member refusal path in the codecommit error serializer — it must distinguish the absent-member refusal (emit the error type with no `message` member) from the refusal class that does carry a populated message, instead of unconditionally formatting '<memberName> is required.' into `message`.

Traces: codecommit-get-blob-missing-blob-id-rejected#task#4.

Cause 2 of 2: GetMergeOptions called with a valid repositoryName and no sourceCommitSpecifier.

AWS: Smithy: GetMergeOptionsInput.sourceCommitSpecifier targets CommitName and is @required (as is destinationCommitSpecifier); the operation's modeled errors include CommitRequiredException (errorKind client, httpError 400), whose sole member is `message`. The recorded response for the call that omits sourceCommitSpecifier is HTTP 400 carrying the error type and NO `message` member — recorded behavior only, same as Cause 1. Status and error code match; only `message` presence diverges.

Emulator: HTTP 400 with the matching error type plus $.message = 'sourceCommitSpecifier is required.' (expected None). 'sourceCommitSpecifier' is the omitted member's name from the request; ' is required.' is the formatter's fixed text.

Why: same client-visible consequence as Cause 1, on the merge-options preflight that callers use to decide whether a merge is possible: the refusal body contains a member AWS does not send, so error-payload comparisons and message-driven reporting disagree with AWS.

Fix: same component as Cause 1 — the shared required-member refusal path, reached here from GetMergeOptions' input validation; the two causes are the same formatter applied to two operations, so one correction closes both, but BOTH fixtures must be re-replayed.

Traces: codecommit-merge-options-commit-required#task#6 (the same cluster also covers codecommit-merge-options-commit-required#task#7).

Related, and deliberately NOT the same defect: the open issue "CodeCommit GetBlobDifferences omits the error message on the missing-afterBlobId refusal" (20261216T131545Z-codecommit-getblobdifferences-omits-the-error-message-on-the.md) reports the OPPOSITE direction on GetBlobDifferences, where the recorded AWS body does carry 'afterBlobId is required.' and the emulator omits it. It carries no replay key for either step filed here and does not cover them. Taken together the two issues show the rule is not "always add" or "always omit" the message: the refusal class decides, and the fixer must preserve the populated message where AWS sends it while dropping it on the absent-member refusals recorded in this issue. Also not covered by "CodeCommit pull-request and batch operations return the wrong status and response shape" (20261209T140712Z-codecommit-pull-request-and-batch-operations-return-the.md), whose causes are status/shape/state faults on other operations.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, /__admin/health 200; 844 steps total, 822 passed, 22 mismatched, 0 errored, 0 blocked; score 97.4%; bootstrap_signal=false):

- Cause 1 — fixture codecommit-get-blob-missing-blob-id-rejected, step task#4, service codecommit, operation GetBlob, verdict mismatch. Expected status 400, got 400. Divergence detail: "$.message: unexpected_present (expected None, got 'blobId is required.')". Cluster key service=codecommit|GetBlob|status=400->400|keys=$.message, affected_count 1.
- Cause 2 — fixture codecommit-merge-options-commit-required, step task#6, service codecommit, operation GetMergeOptions, verdict mismatch. Expected status 400, got 400. Divergence detail: "$.message: unexpected_present (expected None, got 'sourceCommitSpecifier is required.')". Cluster key service=codecommit|GetMergeOptions|status=400->400|keys=$.message, affected_count 2 (codecommit-merge-options-commit-required#task#6, codecommit-merge-options-commit-required#task#7).

Neither cluster carries a stub_path (no unimplemented operation blocks them) and neither carries an owned_by, so no already-filed issue holds their replay keys.

Model consulted: services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json — GetBlobInput.blobId @required, errors include BlobIdRequiredException (client, httpError 400, sole member `message`); GetMergeOptionsInput.sourceCommitSpecifier @required, errors include CommitRequiredException (client, httpError 400, sole member `message`). The model states `message` is permitted on both errors; it does not state that AWS populates it on an absent-member refusal, and the recordings show it empty.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: fixture codecommit-get-blob-missing-blob-id-rejected, step task#4 — create a repository, then call GetBlob with that repositoryName and the blobId member omitted entirely from the request body. Observe HTTP 400 whose JSON body contains "message": "blobId is required."; AWS's recorded body for the same call is HTTP 400 with the same error type and no `message` member.
4. Cause 2: fixture codecommit-merge-options-commit-required, step task#6 (and task#7 in the same cluster) — call GetMergeOptions with a valid repositoryName and the sourceCommitSpecifier member omitted. Observe HTTP 400 whose JSON body contains "message": "sourceCommitSpecifier is required."; AWS's recorded body has the error type and no `message` member.
5. Re-replay BOTH fixtures (codecommit-get-blob-missing-blob-id-rejected#task#4 and codecommit-merge-options-commit-required#task#6) after the fix, plus codecommit-blob-differences-after-blob-required#task#5 to confirm the populated-message refusal class was not regressed.
