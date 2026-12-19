Issue-Source: trace-sweep-divergence
Issue-Trace: codecommit-blob-read-repository-name-length-edge
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codecommit-blob-read-repository-name-length-edge codecommit-merge-options-repository-name-length-edge
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit|GetBlob|4xx->4xx|$.message
Issue-Key: codecommit|GetMergeOptions|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: cb1ee64b0e26731d73f708dace6710f5c1b85d64

# GetBlob and GetMergeOptions refuse an over-length repositoryName with the character-set message (2 causes)

> _Note: this issue was identified against the code base at commit `cb1ee64b0e26731d73f708dace6710f5c1b85d64`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBlob

## Description
TWO net-new root causes, one per operation. CodeCommit distinguishes TWO InvalidRepositoryNameException refusal classes: a name that breaks the character-set/pattern rule, and a name that merely exceeds the length bound. Each class has its own leading sentence. On both paths below the emulator returns the correct HTTP status (400) and the correct error code, but emits the CHARACTER-SET sentence where AWS emits the OVER-LENGTH one. A fixer must close BOTH.

Shared AWS requirement for both causes: Smithy RepositoryName @length min 1 max 100, pattern ^[\w\.-]+$ (member repositoryName is @required on both GetBlobInput and GetMergeOptionsInput); both operations model InvalidRepositoryNameException (errorKind client, httpError 400 [defaulted]). For a repositoryName that satisfies the pattern but exceeds 100 characters the recorded AWS response is HTTP 400, __type 'InvalidRepositoryNameException', message 'The repository name exceeds the maximum number of allowed characters. Repository names can be any valid combination of letters, numbers, periods, underscores, and dashes between 1 and 100 characters in length. Names are case sensitive. For more information, see Limits in the AWS CodeCommit User Guide.' That message is ENTIRELY fixed text for this error class - 1 and 100 are the modeled @length bounds, and no value taken from the request or from emulator state appears in it, so nothing in it is a per-run value.

Shared emulator behavior (from the replay output): HTTP 400 and the modeled error code are right; the message is 'The repository name is not valid. Repository names can be any valid combination of letters, numbers, periods, underscores, and dashes between 1 and 100 characters in length. Names are case sensitive. For more information, see Limits in the AWS CodeCommit User Guide.' Only the leading sentence differs, and that sentence is AWS's wording for the PATTERN violation, not the length one.

Shared why: the leading sentence is the only thing separating the two refusal classes - the trailing text is identical. A client that surfaces the message tells its user the repository name contains illegal characters when the name is only too long, and a client that branches on the message text cannot choose a remedy (strip characters vs truncate). AWS words the two cases apart precisely so that choice is possible.

Shared fix: the repositoryName input validator reached by these two handlers must select the over-length sentence when the ONLY rule broken is @length max 100, and keep the character-set sentence for a pattern violation. If a shared formatter backs both, one correction closes both - but BOTH fixture/step pairs listed must be re-replayed, because each handler reaches validation on its own path.

=== Cause 1 of 2: GetBlob ===
AWS: as above, for GetBlob (errors include InvalidRepositoryNameException, client, httpError 400 [defaulted]; repositoryName targets RepositoryName, @required, @length 1..100, pattern ^[\w\.-]+$).
Emulator: HTTP 400 with the modeled error code, but $.message carries the character-set sentence 'The repository name is not valid. ...' instead of 'The repository name exceeds the maximum number of allowed characters. ...'.
Why / Fix: as above, in the GetBlob handler's input validation.
Traces: codecommit-blob-read-repository-name-length-edge#task#3.

=== Cause 2 of 2: GetMergeOptions ===
AWS: as above, for GetMergeOptions (errors include InvalidRepositoryNameException, client, httpError 400 [defaulted]; same repositoryName constraints).
Emulator: HTTP 400 with the modeled error code, but $.message carries the character-set sentence instead of the over-length sentence.
Why / Fix: as above, in the GetMergeOptions handler's input validation.
Traces: codecommit-merge-options-repository-name-length-edge#task#5.

Not covered by any open issue: the three open issues that name this same message split - 20261218T043441Z-codecommit-read-operations-refuse-an-over-length-repositoryname-with.md, 20261218T043441Z-codecommit-write-operations-refuse-an-over-length-repositoryname-with.md and 20261218T043441Z-codecommit-merge-operations-refuse-an-over-length-repositoryname-with.md - enumerate other operations and carry NO wire replay key for GetBlob or GetMergeOptions. The read-operations issue explicitly notes that the related issue 20261216T154844Z-codecommit-required-parameter-refusals-carry-an-error-message.md concerns ABSENT required members on GetBlob/GetMergeOptions, not over-length ones, so neither of these two causes is owned anywhere. The replay report confirms it: both clusters came back with an empty owned_by and an empty stub_path.

## Evidence
Wire corpus replay 'simparity-wire-aws-v1' against the emulator built from this checkout (trace_set_id simparity-wire-aws-v1, emulator_up true, bootstrap_signal false; 1216 steps, 1141 passed, 75 mismatched, 0 errored, 0 blocked, score 93.8%). Both causes are verdict 'mismatch' with expected_status 400 and actual_status 400; the single diverging key in each is $.message.

expected $.message (both causes): 'The repository name exceeds the maximum number of allowed characters. Repository names can be any valid combination of letters, numbers, periods, underscores, and dashes between 1 and 100 characters in length. Names are case sensitive. For more information, see Limits in the AWS CodeCommit User Guide.'
actual   $.message (both causes): 'The repository name is not valid. Repository names can be any valid combination of letters, numbers, periods, underscores, and dashes between 1 and 100 characters in length. Names are case sensitive. For more information, see Limits in the AWS CodeCommit User Guide.'

Fixed vs variable text: for this error class the whole message is fixed text; the only numbers in it (1 and 100) are the modeled @length bounds of RepositoryName, not values echoed from the request. The offending repositoryName itself does NOT appear in AWS's message, so no part of it should be templated from the request.

1. GetBlob - divergence_key service=codecommit|GetBlob|status=400->400|keys=$.message - codecommit-blob-read-repository-name-length-edge#task#3 (affected_count 1, owned_by empty, stub_path empty)
2. GetMergeOptions - divergence_key service=codecommit|GetMergeOptions|status=400->400|keys=$.message - codecommit-merge-options-repository-name-length-edge#task#5 (affected_count 1, owned_by empty, stub_path empty)

Model consulted: services/service-com-amazonaws-codecommit-codecommit-20150413/smithy-model/com-amazonaws-codecommit-codecommit-20150413.json - GetBlob.repositoryName and GetMergeOptions.repositoryName both target RepositoryName (@required, @length min 1 max 100, pattern ^[\w\.-]+$); both operations list InvalidRepositoryNameException (errorKind client, httpError 400 [defaulted]) alongside RepositoryNameRequiredException and RepositoryDoesNotExistException.

## Steps to Reproduce
1. git clone the repo, build and boot the emulator from this checkout.
2. Point an AWS client (or raw JSON 1.1 POSTs with X-Amz-Target CodeCommit_20150413.<Operation>) at the emulator's data listener.
3. Cause 1: call GetBlob with repositoryName set to 101 characters drawn only from the legal set (e.g. 'a' * 101) and any blobId. It returns HTTP 400 with __type 'InvalidRepositoryNameException'; compare $.message against the expected text in Evidence - the emulator's begins 'The repository name is not valid.' where AWS's begins 'The repository name exceeds the maximum number of allowed characters.'
4. Cause 2: call GetMergeOptions with the same over-length repositoryName plus any sourceCommitSpecifier/destinationCommitSpecifier. Same 400, same error code, same wrong leading sentence.
5. Confirm the distinction is still honoured for a genuine pattern violation (e.g. repositoryName 'bad name!'), which must keep the 'The repository name is not valid.' sentence.
6. Re-replay the representative fixture step codecommit-blob-read-repository-name-length-edge#task#3 AND codecommit-merge-options-repository-name-length-edge#task#5; both must pass before submitting.
