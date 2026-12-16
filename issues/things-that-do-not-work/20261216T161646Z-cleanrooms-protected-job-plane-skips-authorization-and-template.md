Issue-Source: trace-sweep-divergence
Issue-Trace: cleanrooms-protected-job-cancel-settles-cancelled
Issue-Step: task#18
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cleanrooms-protected-job-cancel-settles-cancelled cleanrooms-collaboration-lookup-not-found-surface cleanrooms-start-protected-job-validation-surface
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|GetProtectedJob|2xx->2xx|$.protectedJob.jobParameters.parameters
Issue-Key: cleanrooms|GetProtectedJob|2xx->2xx|$.protectedJob.status
Issue-Key: cleanrooms|GetProtectedJob|4xx->4xx|$.message
Issue-Key: cleanrooms|GetProtectedJob|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cleanrooms|GetProtectedJob|4xx->4xx|status
Issue-Key: cleanrooms|StartProtectedJob|4xx->2xx|$.message
Issue-Key: cleanrooms|StartProtectedJob|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cleanrooms|StartProtectedJob|4xx->2xx|status
Issue-Key: cleanrooms|StartProtectedJob|2xx->2xx|$.protectedJob.jobParameters.parameters
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: 2a3905b5b8c2c77052845a40bd4284e909a3ab15

# cleanrooms protected-job plane skips authorization and template validation, cannot cancel, and omits jobParameters.parameters

> _Note: this issue was identified against the code base at commit `2a3905b5b8c2c77052845a40bd4284e909a3ab15`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartProtectedJob

## Description
Four independent Clean Rooms protected-job defects found by wire replay of simparity-wire-aws-v1 against the emulator built from this checkout (the emulator is serving: 654/761 steps passed, so these are fidelity divergences, not a bootstrap gap). This issue bundles FOUR causes; ALL FOUR must be closed before it is submitted.

Cause 1 of 4: a protected job that was asked to cancel never reaches CANCELLED — it settles to SUCCESS.
  AWS: Smithy: UpdateProtectedJob is PATCH /memberships/{membershipIdentifier}/protectedJobs/{protectedJobIdentifier} with required targetStatus (TargetProtectedJobStatus, whose only value is CANCELLED) and required output member protectedJob; GetProtectedJob is GET /memberships/{membershipIdentifier}/protectedJobs/{protectedJobIdentifier} with required output member protectedJob, whose status (ProtectedJobStatus) is required. Recorded behavior: after a cancel is accepted for a live job, the job settles to status CANCELLED and every later read of it (GetProtectedJob, and ListProtectedJobs for that membership) reports CANCELLED — it never advances to SUCCESS afterwards. The requirement is the terminal status, not any particular job id or timing.
  Emulator: GetProtectedJob polled the job after the cancel and answered HTTP 200 with protectedJob.status 'SUCCESS' on both attempts ('SUCCESS' is in the step's fail_on set after 2 attempts), so the job terminates as if it had run to completion. UpdateProtectedJob is still a scaffolded stub, so no code path can move a job to CANCELLED; the only status advance is the clock-driven settle that promotes a running job to SUCCESS.
  Why: a client cannot stop work it started — it asks for cancellation, gets no error, and then observes the job complete, so budget/usage controls and any 'cancel then verify' flow are silently defeated and the job's result is produced anyway.
  Fix: the protected-job status machine behind UpdateProtectedJob and the settle path GetProtectedJob drives — a cancel must record a terminal CANCELLED state that the clock-driven settle will not overwrite with SUCCESS.
  Traces: cleanrooms-protected-job-cancel-settles-cancelled#task#18 (GetProtectedJob). The handler that must grow the behavior is services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/src/ops/update_protected_job.rs (its handle() at line 170 still returns crate::scaffolded::Scaffolded::not_implemented("UpdateProtectedJob") and the file still carries the SCAFFOLDED marker at line 4); the settle call is get_protected_job.rs line 168. The open issue 20261216T053831Z-cleanrooms-protected-job-plane-does-not-run-validate.md describes the UpdateProtectedJob stub as its behavioral cause 5, but it carries no key for this wire step, so this divergence is still failing and is reported here.

Cause 2 of 4: GetProtectedJob answers 404 ResourceNotFoundException where AWS refuses with 403 AccessDeniedException because the collaboration has no CAN_RUN_JOB member.
  AWS: Smithy: GetProtectedJob declares AccessDeniedException (errorKind client, httpError 403; members message and reason) alongside ResourceNotFoundException (errorKind client, httpError 404). Recorded behavior: when the membership's collaboration contains no member holding CAN_RUN_JOB abilities, the read is refused with HTTP 403 AccessDeniedException and message "The action could not be completed because there is no member with CAN_RUN_JOB abilities in collaboration <collaborationId>." — the FIXED text is "The action could not be completed because there is no member with CAN_RUN_JOB abilities in collaboration " plus the terminating period, and the only VARIABLE part is the collaboration id of the membership addressed, taken from emulator state. The authorization refusal precedes the job lookup: the recording addressed a protected job id that does not exist and still received 403, not 404.
  Emulator: HTTP 404 with x-amzn-errortype ResourceNotFoundException and the emulator's own message "membership <membershipId> holds no protected job <protectedJobIdentifier>" — the ability check is absent, so the request falls through to the job lookup and is answered as a missing resource.
  Why: a client cannot tell 'you are not allowed to run or read jobs in this collaboration' from 'that job id does not exist'. Code that treats 404 as 'job already reaped' proceeds, and code that would surface the collaboration's missing CAN_RUN_JOB ability to an operator never sees it.
  Fix: a pre-lookup authorization check in the GetProtectedJob handler — resolve the membership's collaboration member abilities and return the modeled AccessDeniedException before the protected-job lookup runs.
  Traces: cleanrooms-collaboration-lookup-not-found-surface#task#6 (GetProtectedJob). services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/src/ops/get_protected_job.rs lines 172-203 go straight from the membership existence check to the job lookup with no ability check in between.

Cause 3 of 4: StartProtectedJob accepts a jobParameters.analysisTemplateArn that names no analysis template in the collaboration.
  AWS: Smithy: StartProtectedJob is POST /memberships/{membershipIdentifier}/protectedJobs with required type and required jobParameters (ProtectedJobParameters, whose analysisTemplateArn is required and pattern-bound to ^arn:aws[-a-z]*:cleanrooms:...:membership/<id>/analysistemplate/<id>$), and it declares ResourceNotFoundException (errorKind client, httpError 404). Recorded behavior: when the referenced analysis template does not exist in the collaboration behind the membership, the start is refused with HTTP 404 ResourceNotFoundException and message "No analysis template found with ARN <analysisTemplateArn> for collaboration <collaborationId>" — the FIXED text is "No analysis template found with ARN " and " for collaboration "; the VARIABLE parts are the analysisTemplateArn copied from the request's jobParameters and the collaboration id of the membership. No job is created.
  Emulator: HTTP 200 with a protectedJob body — the job is created and listed, with no $.message and no x-amzn-errortype, because the analysis template reference is never resolved against state.
  Why: the emulator is over-permissive: a client gets a job id for work AWS refuses outright, so a typo'd or cross-collaboration template ARN surfaces as a phantom job (which then settles SUCCESS) instead of a synchronous 404, and error-handling branches on ResourceNotFoundException are never exercised.
  Fix: the StartProtectedJob handler's pre-flight validation — resolve jobParameters.analysisTemplateArn in the membership's collaboration and return the modeled ResourceNotFoundException before any job state is written.
  Traces: cleanrooms-start-protected-job-validation-surface#task#5 (StartProtectedJob).

Cause 4 of 4: the protected-job response omits jobParameters.parameters instead of echoing the empty parameter map.
  AWS: Smithy: ProtectedJob.jobParameters targets ProtectedJobParameters, whose parameters member is a sensitive JobParameterMap ('runtime configuration values passed to the PySpark analysis script'). Recorded behavior only: a job started with no runtime parameters still carries jobParameters.parameters as an EMPTY MAP ({}) in StartProtectedJob's protectedJob and in every later GetProtectedJob of that job — the member is present and empty, not absent.
  Emulator: the member is missing entirely from $.protectedJob.jobParameters (expected {}, got None) in both the start response and the later read.
  Why: a client that reads job.jobParameters.parameters to echo, diff or re-submit a job's runtime configuration dereferences an absent member instead of an empty map, so a round-trip of a parameterless job is not shape-stable against AWS, and strongly typed SDK consumers see null where AWS always supplies a map.
  Fix: the protected-job serializer/state construction — persist and emit jobParameters.parameters as an empty map when the request supplied none, rather than dropping the member.
  Traces: cleanrooms-protected-job-cancel-settles-cancelled#task#15 (StartProtectedJob) and the same key on task#18 (GetProtectedJob). The open issue 20261209T181751Z-cleanrooms-success-responses-omit-modeled-members-and-mis.md collects other omitted members, but it carries no key for these protected-job steps, so this divergence is still failing and is reported here.

## Evidence
Wire replay of simparity-wire-aws-v1 against the emulator booted from this checkout (emulator_up=true, /__admin/health 200; 654 of 761 steps passed, 107 mismatched).

Cause 1 - cleanrooms-protected-job-cancel-settles-cancelled#task#18, GetProtectedJob, status 200 expected and 200 received:
  $.protectedJob.status: value_mismatch (expected 'CANCELLED', got 'SUCCESS')
  $.protectedJob.status: poll: 'SUCCESS' is in fail_on after 2 attempt(s) (expected 'CANCELLED', got 'SUCCESS')

Cause 2 - cleanrooms-collaboration-lookup-not-found-surface#task#6, GetProtectedJob:
  status: expected 403, got 404
  $.message: value_mismatch (expected 'The action could not be completed because there is no member with CAN_RUN_JOB abilities in collaboration <collaborationId>.', got 'membership <membershipId> holds no protected job <protectedJobIdentifier>')
  $headers.x-amzn-errortype: shape_mismatch (expected a shaped AccessDenied error type, got 'ResourceNotFoundException')
  (the recorded run's values were collaboration 3fcdeeb1-6835-4e81-956d-a6ffcebd3108, membership 657275f6-da8d-4175-a62e-9676217fe59f and job id 00000000-0000-0000-0000-000000000000; the ids are this run's, the requirement is the 403/AccessDeniedException and the message template)

Cause 3 - cleanrooms-start-protected-job-validation-surface#task#5, StartProtectedJob:
  status: expected 404, got 200
  $.message: missing (expected 'No analysis template found with ARN <analysisTemplateArn> for collaboration <collaborationId>', got None)
  $headers.x-amzn-errortype: missing (expected a shaped ResourceNotFound error type, got None)
  (recorded ARN arn:aws:cleanrooms:us-west-2:000000000000:membership/6bed1995-da2c-4efb-ad62-126ab5c5c667/analysistemplate/00000000-0000-0000-0000-000000000000, collaboration 1d6c86c1-7758-4695-94ee-b83f3ae4d969 - per-run values filling the template)

Cause 4 - cleanrooms-protected-job-cancel-settles-cancelled#task#15 (StartProtectedJob) and #task#18 (GetProtectedJob):
  $.protectedJob.jobParameters.parameters: missing (expected {}, got None)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Cause 1: create a collaboration + membership, StartProtectedJob, PATCH /memberships/{membershipId}/protectedJobs/{jobId} with targetStatus=CANCELLED, then poll GET /memberships/{membershipId}/protectedJobs/{jobId} - AWS settles on status CANCELLED, the emulator reports SUCCESS. Re-replay cleanrooms-protected-job-cancel-settles-cancelled, step task#18.
3. Cause 2: in a collaboration whose members hold no CAN_RUN_JOB ability, GET /memberships/{membershipId}/protectedJobs/00000000-0000-0000-0000-000000000000 - expect 403 AccessDeniedException with the CAN_RUN_JOB sentence; the emulator answers 404 ResourceNotFoundException. Re-replay cleanrooms-collaboration-lookup-not-found-surface, step task#6.
4. Cause 3: POST /memberships/{membershipId}/protectedJobs with jobParameters.analysisTemplateArn naming a template id that was never created - expect 404 ResourceNotFoundException with 'No analysis template found with ARN ... for collaboration ...' and no job created; the emulator answers 200 and creates the job. Re-replay cleanrooms-start-protected-job-validation-surface, step task#5.
5. Cause 4: StartProtectedJob with jobParameters carrying no parameters and inspect $.protectedJob.jobParameters.parameters in the start response and in a later GetProtectedJob - AWS reports {}, the emulator omits the member. Re-replay cleanrooms-protected-job-cancel-settles-cancelled, steps task#15 and task#18.
