Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cleanrooms.delete-configured-table-conflict-with-association-rejected cleanrooms.id-namespace-association-rename-seen-through-collaboration cleanrooms.list-protected-jobs-reports-completed-pyspark-job cleanrooms.start-protected-job-without-job-payer-rejected cleanrooms.update-protected-job-unknown-id-rejected
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms.delete-configured-table-conflict-with-association-rejected|run#20|AssertionError|assert gone == ("ResourceNotFoundException", f"No such table '{table_id}'"), (
Issue-Key: cleanrooms.id-namespace-association-rename-seen-through-collaboration|run#55|AssertionError|assert template == (
Issue-Key: cleanrooms.list-protected-jobs-reports-completed-pyspark-job|_result_rows#73|AssertionError|assert keys, f"no CSV result object under s3://{bucket}/{prefix}"
Issue-Key: cleanrooms.start-protected-job-without-job-payer-rejected|run#36|AssertionError|raise AssertionError(f"StartProtectedJob without a job payer started a job ({refused['status']!r})")
Issue-Key: cleanrooms.update-protected-job-unknown-id-rejected|run#50|AssertionError|assert (err["Code"], status_code) == ("ResourceNotFoundException", 404), (
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: 39abbcd1be6cd93157b8bb0e4b4a85f765819659

# cleanrooms protected-job plane does not run, validate or cancel jobs, and two not-found messages are emulator-worded (5 causes)

> _Note: this issue was identified against the code base at commit `39abbcd1be6cd93157b8bb0e4b4a85f765819659`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartProtectedJob

## Description
Five independent Clean Rooms defects observed by behavioral replay: the protected-job plane accepts a job AWS refuses, reports SUCCESS without ever producing results, and cannot cancel a job at all; and two ResourceNotFoundException paths answer with the emulator's own sentence instead of AWS's. This issue bundles FIVE causes; ALL FIVE must be closed before it is submitted.

Cause 1 of 5: DeleteConfiguredTable's not-found refusal is emulator-worded.
  AWS: Smithy: DeleteConfiguredTable is DELETE /configuredTables/{configuredTableIdentifier} (success 204, @idempotent) and declares ResourceNotFoundException (errorKind client, httpError 404), whose members message, resourceId and resourceType are required. Recorded behavior: deleting a configured table that has already been deleted answers 404 ResourceNotFoundException with message "No such table '<configuredTableIdentifier>'" — the FIXED text is "No such table '" and the closing apostrophe; the only VARIABLE part is the configured table identifier taken verbatim from the request path.
  Emulator: 404 ResourceNotFoundException (status and error class correct) with message "configured table <configuredTableIdentifier> not found" — the emulator's own word order, the quoting dropped, the subject re-named.
  Why: a client or test that keys on AWS's refusal sentence (or surfaces it to an operator) does not recognise the emulator's refusal even though the class is right, so delete-idempotency logic that matches the message misclassifies an already-deleted table.
  Fix: the ResourceNotFoundException message template in the DeleteConfiguredTable handler's lookup path (message only, not the status or class). The open issue 20261102T105318Z-cleanrooms-deleteconfiguredtable-stub.md asks for the operation to be implemented at all and does not state its refusal wording, so this wording cause is not closed by it.
  Traces: cleanrooms.delete-configured-table-conflict-with-association-rejected.

Cause 2 of 5: GetCollaborationIdNamespaceAssociation's not-found refusal is emulator-worded.
  AWS: Smithy: GetCollaborationIdNamespaceAssociation is GET /collaborations/{collaborationIdentifier}/idnamespaceassociations/{idNamespaceAssociationIdentifier} and declares ResourceNotFoundException (errorKind client, httpError 404) with required message/resourceId/resourceType. Recorded behavior: reading an association that no longer exists in the collaboration answers 404 with message "The ID namespace association: <idNamespaceAssociationIdentifier> does not exist for collaboration: <collaborationIdentifier>. Confirm the ID namespace association exists and try again." — the FIXED text is "The ID namespace association: ", " does not exist for collaboration: " and the whole remediation sentence "Confirm the ID namespace association exists and try again."; the two VARIABLE parts are the association id and the collaboration id from the request path.
  Emulator: 404 ResourceNotFoundException with message "ID namespace association <idNamespaceAssociationIdentifier> not found in collaboration <collaborationIdentifier>" — different fixed text, no colon-delimited labels, no remediation sentence, no terminating period.
  Why: message-matching clients and log-based alerting do not recognise the refusal, and the operator-facing instruction telling them to confirm the association exists is lost.
  Fix: the ResourceNotFoundException construction in the GetCollaborationIdNamespaceAssociation lookup path (message template only). The open issue 20261211T161932Z-cleanrooms-id-namespace-association-surface-drops-nested-workflow.md describes the same template as its cause 5, but it does not carry this behavioral check's replay key, so this check is still failing and is reported here.
  Traces: cleanrooms.id-namespace-association-rename-seen-through-collaboration.

Cause 3 of 5: a PYSPARK protected job reaches SUCCESS without ever producing results.
  AWS: Smithy: StartProtectedJob is POST /memberships/{membershipIdentifier}/protectedJobs with required type (ProtectedJobType) and jobParameters, plus resultConfiguration (ProtectedJobResultConfigurationInput) and computeConfiguration; its output member protectedJob is required, and GetProtectedJob/ListProtectedJobs report the job's status. Recorded behavior: when a PYSPARK job started from an analysis template reaches status SUCCESS, the job has actually executed — its result rows are written as CSV object(s) under the result location the membership's defaultJobResultConfiguration (S3 bucket + keyPrefix) names, and are readable with ListObjectsV2/GetObject; the rows are exactly those the PySpark entrypoint keeps. The requirement is that reaching SUCCESS implies result objects exist at the configured prefix and carry the script's output rows; the bucket name, prefix and row values are per-run.
  Emulator: GetProtectedJob settles the job to SUCCESS and ListProtectedJobs lists it with status SUCCESS, but no .csv object exists anywhere under the configured result prefix — the listing of the result prefix is empty. Hypothesis: the job status is advanced by a timer without the analysis template ever being executed or the result configuration ever being written to.
  Why: a client that waits for SUCCESS and then reads the output location gets nothing, so a successful job is indistinguishable from a job that never ran; any downstream step that consumes job output (or asserts on it) fails after the control plane said the work completed.
  Fix: the protected-job execution path behind StartProtectedJob/GetProtectedJob — the state transition to SUCCESS must run the referenced analysis template and materialise its rows through the job result configuration, not just flip the status. The fixed issue 20261108T183934Z-cleanrooms-startprotectedquery-never-executes-the-query-goes-to-failed.md covers protected QUERIES; protected JOBS are a separate path and are not closed by it.
  Traces: cleanrooms.list-protected-jobs-reports-completed-pyspark-job.

Cause 4 of 5: StartProtectedJob is accepted in a collaboration with no job-compute payer candidate.
  AWS: Smithy: StartProtectedJob declares ValidationException (errorKind client, httpError 400). Recorded behavior: in a collaboration whose creatorPaymentConfiguration declines job compute (jobCompute.isResponsible = false, so the collaboration has no payer candidate for job compute), StartProtectedJob is refused with HTTP 400 ValidationException and message "There are no payer candidates for job compute. You must configure a payer candidate for this collaboration before running a job." — the message is entirely fixed text, with no request- or state-derived values — and ListProtectedJobs for that membership lists no job afterwards.
  Emulator: HTTP 200 with protectedJob.status "SUBMITTED" — the job is created and listed; no validation of the collaboration's payment configuration happens at all.
  Why: the emulator is overly permissive: a client receives a job id for work AWS would have refused outright, so a billing-misconfiguration bug that AWS surfaces synchronously at start time is never surfaced, and tests that assert the refusal pass against AWS and fail against the emulator (or worse, leave a phantom job behind).
  Fix: the StartProtectedJob handler's pre-flight validation — resolve the collaboration's payment configuration for job compute and refuse with the modeled ValidationException before any job state is written.
  Traces: cleanrooms.start-protected-job-without-job-payer-rejected.

Cause 5 of 5: UpdateProtectedJob is an unimplemented scaffold stub, so no protected job can be cancelled and an unknown job id answers 501.
  AWS: Smithy: UpdateProtectedJob is PATCH /memberships/{membershipIdentifier}/protectedJobs/{protectedJobIdentifier} with required targetStatus (TargetProtectedJobStatus, only value CANCELLED), required output member protectedJob, and declares ResourceNotFoundException (404), ConflictException (409), ValidationException (400), AccessDeniedException (403), ThrottlingException (429) and InternalServerException (500). Recorded behavior: for a protected job identifier that was never started in the membership, the call is refused with HTTP 404 ResourceNotFoundException and message "No such protected job: <protectedJobIdentifier>" — fixed text "No such protected job: " followed by the identifier taken from the request path — and the other jobs in the membership are untouched; for a live job it moves it to CANCELLED.
  Emulator: HTTP 501 with error code NotImplemented and message "operation UpdateProtectedJob is scaffolded but not implemented in this emulator". 501/NotImplemented is not a modeled error for this operation, so an SDK cannot classify it.
  Why: no client can cancel a protected job, and no client can distinguish an unknown job id from an unwritten emulator operation; error-handling code branching on ResourceNotFoundException sees an unmodeled server error instead.
  Fix: implement the handler in services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/src/ops/update_protected_job.rs (its handle() currently returns crate::scaffolded::Scaffolded::not_implemented("UpdateProtectedJob") and the file still carries the SCAFFOLDED marker), returning the modeled ResourceNotFoundException with AWS's sentence for an unknown identifier and driving a live job to CANCELLED otherwise.
  Traces: cleanrooms.update-protected-job-unknown-id-rejected.

## Evidence
Replay of the behavioral suite simparity-behavioral-aws-v1 against the emulator built and booted from this checkout (34/54 checks passed; the emulator is serving, so these are fidelity failures, not a bootstrap gap).

Cause 1 — [mismatch] cleanrooms.delete-configured-table-conflict-with-association-rejected:
  assert gone == ("ResourceNotFoundException", f"No such table '{table_id}'")
  AssertionError: expected the configured table to be gone after the accepted delete, got ('ResourceNotFoundException', 'configured table d3150d94-31a5-4b53-88d4-8ec84a7927b5 not found')

Cause 2 — [mismatch] cleanrooms.id-namespace-association-rename-seen-through-collaboration:
  expected message template: "The ID namespace association: <association-id> does not exist for collaboration: <collaboration-id>. Confirm the ID namespace association exists and try again."
  AssertionError: not-found message, ids masked, was 'ID namespace association <association-id> not found in collaboration <collaboration-id>'

Cause 3 — [mismatch] cleanrooms.list-protected-jobs-reports-completed-pyspark-job: the job polled to status SUCCESS and was listed once under status=SUCCESS, then
  got = _result_rows(s3, result_bucket, "jobs")
  AssertionError: no CSV result object under s3://sim2real-crj-out-0abede6abdfa/jobs
  (the bucket name is this run's value; the requirement is that CSV result objects exist under the configured job result prefix once the job reads SUCCESS).

Cause 4 — [mismatch] cleanrooms.start-protected-job-without-job-payer-rejected: the collaboration was created with creatorPaymentConfiguration {"queryCompute": {"isResponsible": true}, "jobCompute": {"isResponsible": false}}; the check expected (400, "ValidationException", "There are no payer candidates for job compute. You must configure a payer candidate for this collaboration before running a job.") and got
  AssertionError: StartProtectedJob without a job payer started a job ('SUBMITTED')

Cause 5 — [mismatch] cleanrooms.update-protected-job-unknown-id-rejected:
  assert (err["Code"], status_code) == ("ResourceNotFoundException", 404)
  AssertionError: cancelling an unknown job id gave 'NotImplemented' / 501
  (the check then expects message "No such protected job: <protectedJobIdentifier>").

All identifiers, bucket names and account ids quoted above are this run's values; the requirements are the HTTP statuses, the error codes, the message templates and the side effects.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite simparity-behavioral-aws-v1.
2. Cause 1: create a Glue-backed configured table, associate it with a membership, DELETE /configuredTables/{configuredTableIdentifier}, then repeat the DELETE and compare the 404's message with "No such table '<id>'". Re-replay cleanrooms.delete-configured-table-conflict-with-association-rejected.
3. Cause 2: create an ID namespace association through a membership, delete it, then GET /collaborations/{collaborationId}/idnamespaceassociations/{idNamespaceAssociationId} and compare the 404 message with AWS's "The ID namespace association: ... does not exist for collaboration: .... Confirm the ID namespace association exists and try again." Re-replay cleanrooms.id-namespace-association-rename-seen-through-collaboration.
4. Cause 3: create a SPARK collaboration/membership with a defaultJobResultConfiguration pointing at an S3 bucket+prefix, StartProtectedJob type=PYSPARK against an analysis template, poll GetProtectedJob until SUCCESS, then ListObjectsV2 under that prefix — AWS has CSV result objects there, the emulator has none. Re-replay cleanrooms.list-protected-jobs-reports-completed-pyspark-job.
5. Cause 4: create a collaboration with creatorPaymentConfiguration jobCompute.isResponsible = false, then POST /memberships/{membershipId}/protectedJobs — expect 400 ValidationException with the no-payer-candidate sentence and no job listed. Re-replay cleanrooms.start-protected-job-without-job-payer-rejected.
6. Cause 5: PATCH /memberships/{membershipId}/protectedJobs/{anyUnknownUuid} with targetStatus=CANCELLED — expect 404 ResourceNotFoundException "No such protected job: <id>"; the emulator answers 501 NotImplemented. Then cancel a live job and expect it to settle CANCELLED. Re-replay cleanrooms.update-protected-job-unknown-id-rejected.
