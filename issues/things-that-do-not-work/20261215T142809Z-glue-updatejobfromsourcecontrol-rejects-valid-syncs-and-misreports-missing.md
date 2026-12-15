Issue-Source: trace-sweep-divergence
Issue-Trace: glue-job-source-control-push-then-pull-restores-definition
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-job-source-control-push-then-pull-restores-definition glue-update-job-from-source-control-errors
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|UpdateJobFromSourceControl|2xx->4xx|$.JobName
Issue-Key: glue|UpdateJobFromSourceControl|2xx->4xx|status
Issue-Key: glue|UpdateJobFromSourceControl|4xx->4xx|$.Message
Issue-Key: glue|UpdateJobFromSourceControl|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 80a483f2536429f5fc0337a517fd3575e67f4272

# Glue UpdateJobFromSourceControl rejects valid syncs and misreports missing AuthToken

> _Note: this issue was identified against the code base at commit `80a483f2536429f5fc0337a517fd3575e67f4272`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateJobFromSourceControl

## Description
Two net-new causes in the Glue UpdateJobFromSourceControl handler: a well-formed synchronize request against an existing, source-control-linked job is refused with a 4xx instead of returning the synchronized job, and a request that omits the auth token is refused with the wrong error class and message. Both point at the same handler: it appears to fail to resolve the target job at all, so it never reaches the request validation that AWS performs first, and it never produces a success response.

Cause 1 of 2: a valid pull (synchronize from the repository) is refused.
AWS: UpdateJobFromSourceControl "synchronizes a job from the source control repository... takes the job artifacts that are located in the remote repository and updates the Glue internal stores with these artifacts" (Smithy: AWSGlue#UpdateJobFromSourceControl, documentation). On success it returns HTTP 200 with UpdateJobFromSourceControlResponse.JobName (Smithy: output member JobName, target NameString, @length 1..255) echoing the JobName of the job that was synchronized. The operation's modelled 4xx errors (AccessDeniedException, AlreadyExistsException, EntityNotFoundException, InvalidInputException, OperationTimeoutException, ValidationException) apply only when the request is bad or the job/repository does not exist; a job that was created and then pushed with UpdateSourceControlFromJob exists and must pull back.
Emulator: returns HTTP 400 and no body member JobName at all, for a job that the same fixture created and pushed in earlier steps of the run.
Why: the push/pull round trip a client uses to manage a job definition in Git can never complete. Every caller that synchronizes a job from its repository sees a hard client error on a request AWS accepts, so the job is never updated from the repository and no JobName is returned to key subsequent calls on.
Fix: the UpdateJobFromSourceControl handler in the Glue service crate — job lookup (it must find the job by the request's JobName and its recorded SourceControlDetails) and the success path that applies the repository artifacts and serializes JobName. Nothing on the success path currently emits a 200.
Traces: glue-job-source-control-push-then-pull-restores-definition#task#11 (expected status 200 with JobName '<jobName from the request>', got 400 with JobName missing).

Cause 2 of 2: a synchronize request with no auth token reports the wrong error class and message.
AWS: when the request omits AuthToken (Smithy: input member AuthToken, target AuthTokenString, @length 1..255 — optional in the model, required by the service to run a synchronize), Glue rejects the request with InvalidInputException (Smithy: AWSGlue#InvalidInputException, client error, HTTP 400) and the message "`Auth token` must be provided in order to run synchronize operation". That message is entirely fixed text for this error class — there are no request- or state-derived values in it, so it must be reproduced verbatim, including the backtick-quoted member name.
Emulator: returns HTTP 400 with __type 'EntityNotFoundException' and Message 'Job not found.' — the wrong error code for the condition, and a message whose fixed text belongs to a different error class (and which, as recorded behavior shows, is wrong about the job as well).
Why: a client cannot tell a malformed request from a missing job. SDK error handling branches on the error code, so a caller that would retry or re-prompt for credentials on InvalidInputException instead treats the job as nonexistent (EntityNotFoundException) and may recreate it or abort the pipeline. The message also names nothing the caller can act on.
Fix: the UpdateJobFromSourceControl handler's input validation in the Glue service crate — validate AuthToken (and the other synchronize preconditions) BEFORE the job lookup, and raise InvalidInputException with the exact AWS message rather than falling through to the EntityNotFoundException path.
Traces: glue-update-job-from-source-control-errors#task#1.

Neither cause is carried by an open issue. The open issue 20261209T190429Z-glue-job-run-bookmark-source-control-and-upgrade.md covers the adjacent step glue-job-source-control-push-then-pull-restores-definition#task#12 (GetJob after the pull still reports the Glue-only Description and omits SourceControlDetails.LastCommitId/LastSyncTimestamp) but carries neither of the replay keys above, and it assumes the pull itself succeeds — which, per Cause 1, it does not.

## Evidence
Cause 1 (glue-job-source-control-push-then-pull-restores-definition#task#11, UpdateJobFromSourceControl): expected HTTP 200 with $.JobName = the request's JobName; actual HTTP 400 and $.JobName missing (reported as 'status: expected 200, got 400' and '$.JobName: missing').
Cause 2 (glue-update-job-from-source-control-errors#task#1, UpdateJobFromSourceControl with no AuthToken): expected $.__type 'InvalidInputException' with $.Message '`Auth token` must be provided in order to run synchronize operation'; actual $.__type 'EntityNotFoundException' with $.Message 'Job not found.' (status 400 in both).
Fixed vs variable text: the Cause 2 message is wholly fixed text for this error class — no request or state values appear in it. In Cause 1 the expected JobName is a value taken from the request, not a literal requirement; the requirement is that the member is present and echoes the request's JobName.

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 against the emulator and inspect:
1. glue-job-source-control-push-then-pull-restores-definition, step task#11 — create a job with SourceControlDetails, push it with UpdateSourceControlFromJob, then call UpdateJobFromSourceControl for the same JobName: the emulator answers 400 instead of 200 with JobName.
2. glue-update-job-from-source-control-errors, step task#1 — call UpdateJobFromSourceControl without AuthToken: the emulator answers EntityNotFoundException / 'Job not found.' instead of InvalidInputException / '`Auth token` must be provided in order to run synchronize operation'.
