Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cleanroomsml.cancel-inference-job-unknown-arn-rejected cleanroomsml.cancel-inference-job-of-another-membership-rejected cleanroomsml.cancel-inference-job-foreign-membership-arn-rejected
Issue-Shape-Id: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Key: cleanroomsml.cancel-inference-job-unknown-arn-rejected|run#13|AssertionError|assert got == (
Issue-Key: cleanroomsml.cancel-inference-job-of-another-membership-rejected|run#12|AssertionError|assert control == (
Issue-Key: cleanroomsml.cancel-inference-job-foreign-membership-arn-rejected|run#7|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Trace-Services: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Commit: f48b7e73ca83953660ff517423ed4292503cc093

# cleanroomsml CancelTrainedModelInferenceJob not-found refusal uses the Get-style "not found in collaboration <id>." sentence instead of AWS's "does not exist."

> _Note: this issue was identified against the code base at commit `f48b7e73ca83953660ff517423ed4292503cc093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelTrainedModelInferenceJob

## Description
REOPENS 20261201T194553Z-cleanroomsml-not-found-refusals-use-the-wrong-sentence.md: its fix left the call refused.

Cause 1 of 1: CancelTrainedModelInferenceJob's ResourceNotFoundException message is wrong. When a well-formed trained-model-inference-job ARN that names a membership the caller DOES hold addresses no job, AWS refuses with the Cancel-specific sentence "<kind>: <arn> does not exist.", but the emulator now answers with the Get-specific collaboration-scoped sentence "<kind>: <arn> not found in collaboration <collaboration id>.". Failing checks: cleanroomsml.cancel-inference-job-unknown-arn-rejected, cleanroomsml.cancel-inference-job-of-another-membership-rejected, cleanroomsml.cancel-inference-job-foreign-membership-arn-rejected.

AWS: CancelTrainedModelInferenceJob is PATCH /memberships/{membershipIdentifier}/trained-model-inference-jobs/{trainedModelInferenceJobArn}; both path labels are required @httpLabel (membershipIdentifier -> UUID, length 36/36, pattern ^[0-9a-f]{8}-...; trainedModelInferenceJobArn -> TrainedModelInferenceJobArn, length 20..2048, pattern ^arn:aws[-a-z]*:cleanrooms-ml:...:membership/<uuid>/trained-model-inference-job/...$), and the operation models AccessDeniedException(403), ConflictException(409), ResourceNotFoundException(404), ThrottlingException(429), ValidationException(400) — Smithy: services/service-com-amazonaws-cleanroomsml-awsstarkcontrolservice/smithy-model/com-amazonaws-cleanroomsml-awsstarkcontrolservice.json, CancelTrainedModelInferenceJob errors + http binding. The model does not state message text, so the wording is recorded behavior only: the recording shows HTTP 404, code ResourceNotFoundException, message "Trained Model Inference Job: <trainedModelInferenceJobArn> does not exist." FIXED text of that template: the resource-kind prefix "Trained Model Inference Job: ", the clause " does not exist", and the terminating ".". VARIABLE part: the job ARN alone, echoed verbatim from the request's trainedModelInferenceJobArn path label. AWS deliberately words Cancel and Get differently on the same unknown ARN: GetTrainedModelInferenceJob answers "Trained Model Inference Job: <arn> not found in collaboration <scope id>." while Cancel answers "... does not exist." — the collaboration clause belongs to Get only.

Emulator: the same PATCH answers 404 with code ResourceNotFoundException (status and code are correct and not at issue) but message "Trained Model Inference Job: <arn> not found in collaboration <uuid>." — Get's collaboration-scoped clause, with a scope identifier appended that AWS's Cancel sentence does not carry at all. The appended identifier is also not the request's membershipIdentifier: in cleanroomsml.cancel-inference-job-foreign-membership-arn-rejected the ARN/request membership is one uuid while the emulator names a different uuid (the membership's collaboration id). Context: the open issue 20261208T223452Z-cleanroomsml-gettrainedmodelinferencejob-answers-a-membership-scoped-unknown-job.md and the fixed issue 20261208T172557Z-cleanroomsml-gettrainedmodelinferencejob-not-found-message-is-emulator-authored.md both ask for the collaboration clause on GET; Hypothesis: that clause was applied to the shared not-found message builder (or to the Cancel path) rather than to Get's path only, so Cancel regressed from the wording the earlier fixed issue 20261201T194553Z established.

Why: the error message is part of the contract a client sees. A caller that matches, logs or surfaces AWS's text sees Cancel and Get collapsed into one sentence, losing AWS's deliberate distinction between "no such job" (Cancel) and "not visible in this scope" (Get); a caller that parses the trailing scope identifier out of a refusal reads a collaboration id out of a Cancel response where AWS supplies none, and message assertions in client suites fail for reasons unrelated to the behavior under test. Because all three checks abort at this first refusal, the membership-scoping behaviour they go on to assert (an ARN sent under a membership it does not name must be refused with ValidationException "Resource <arn> must belong to membership Id <membershipIdentifier>.") is left unverified behind this defect.

Fix: the CancelTrainedModelInferenceJob handler's not-found path in the cleanroomsml crate, and the shared membership-scoped resource-not-found message builder it calls. Cancel must emit the kind-prefixed "<kind>: <arn> does not exist." sentence with the ARN taken from the request path label and no scope identifier, while Get keeps the "<kind>: <arn> not found in collaboration <scope id>." sentence — the two operations must not share one message template.

Traces: cleanroomsml.cancel-inference-job-unknown-arn-rejected, cleanroomsml.cancel-inference-job-of-another-membership-rejected, cleanroomsml.cancel-inference-job-foreign-membership-arn-rejected.

## Evidence
Three failing checks (verdict: mismatch), all aborting on the first CancelTrainedModelInferenceJob refusal:

1. cleanroomsml.cancel-inference-job-foreign-membership-arn-rejected, line 85:
AssertionError: cancelling under the ARN's own membership returned ('ResourceNotFoundException', 'Trained Model Inference Job: arn:aws:cleanrooms-ml:us-west-2:000000000000:membership/7a711132-82e8-4ce3-ae51-5f48aad46ef6/trained-model-inference-job/8037d791-7283-4bf2-ba82-a030826f30ba not found in collaboration 2acf7c51-82da-42ee-9283-4712b2ee7943.')
   Note the request/ARN membership (7a711132-...) and the uuid the emulator names (2acf7c51-...) differ, so the emulator appends the collaboration id, not the request's membershipIdentifier.

2. cleanroomsml.cancel-inference-job-of-another-membership-rejected, line 85:
AssertionError: cancelling an unknown job under its own membership answered ('ResourceNotFoundException', 'Trained Model Inference Job: arn:aws:cleanrooms-ml:us-west-2:000000000000:membership/ef1b5c08-3dd4-436f-82ee-fc131c852918/trained-model-inference-job/da2f1074-a0b6-4680-94b5-6027110310b6 not found in collaboration 4167e5ee-175f-4b01-bdcc-5bd19213d025.')

3. cleanroomsml.cancel-inference-job-unknown-arn-rejected, line 84:
AssertionError: cancelling a job that was never started returned ('ResourceNotFoundException', 'Trained Model Inference Job: arn:aws:cleanrooms-ml:us-west-2:000000000000:membership/51e00dae-e7c7-4a4a-aabc-03fa24e1fce1/trained-model-inference-job/cc3ca8b8-cde9-4312-9f69-5e7cfc179ea5 not found in collaboration 818158eb-81e0-4d20-8295-f481d4e58583.')

Request: PATCH /memberships/{membershipIdentifier}/trained-model-inference-jobs/{trainedModelInferenceJobArn}, where membershipIdentifier is a membership the caller holds and the ARN is arn:aws:cleanrooms-ml:<region>:<account>:membership/<that membership id>/trained-model-inference-job/<fresh uuid> (no such job).

Expected (AWS, recorded): HTTP 404, code ResourceNotFoundException, message "Trained Model Inference Job: <requested arn> does not exist."
Actual (emulator): HTTP 404, code ResourceNotFoundException, message "Trained Model Inference Job: <requested arn> not found in collaboration <collaboration id of the addressed membership>."

Fixed vs variable: fixed — "Trained Model Inference Job: " and " does not exist."; variable — the job ARN only, echoed from the request path label. The region, the account id and the uuids in the quoted strings are per-run values, not literals to reproduce.

Smithy citation: CancelTrainedModelInferenceJob http = PATCH /memberships/{membershipIdentifier}/trained-model-inference-jobs/{trainedModelInferenceJobArn}, errors = AccessDeniedException(403), ConflictException(409), ResourceNotFoundException(404), ThrottlingException(429), ValidationException(400); ResourceNotFoundException's message text is not modeled (recorded behavior only).

Related: fixed 20261201T194553Z-cleanroomsml-not-found-refusals-use-the-wrong-sentence.md (claimed to fix Cancel's not-found sentence); fixed 20261208T172557Z-cleanroomsml-gettrainedmodelinferencejob-not-found-message-is-emulator-authored.md and open 20261208T223452Z-cleanroomsml-gettrainedmodelinferencejob-answers-a-membership-scoped-unknown-job.md (both about GET's wording; neither covers Cancel).

## Steps to Reproduce
1. Boot the emulator from this checkout and run the behavioral suite (simparity-behavioral-aws-v1).
2. Replay cleanroomsml.cancel-inference-job-unknown-arn-rejected, cleanroomsml.cancel-inference-job-of-another-membership-rejected and cleanroomsml.cancel-inference-job-foreign-membership-arn-rejected, or reproduce by hand:
   a. cleanrooms CreateCollaboration (members=[], creatorMemberAbilities=[CAN_QUERY, CAN_RECEIVE_RESULTS], creatorDisplayName=<any>, queryLogStatus=DISABLED), then CreateMembership on it; keep the membership id.
   b. cleanroomsml ListTrainedModelInferenceJobs(membershipIdentifier=<membership id>) — empty, as expected.
   c. cleanroomsml CancelTrainedModelInferenceJob(membershipIdentifier=<membership id>, trainedModelInferenceJobArn=arn:aws:cleanrooms-ml:<region>:<account>:membership/<membership id>/trained-model-inference-job/<fresh uuid>).
3. Observe the 404 body's message ends in " not found in collaboration <uuid>." and names a collaboration id AWS's Cancel refusal does not carry.
4. Expected: HTTP 404, code ResourceNotFoundException, message "Trained Model Inference Job: <requested arn> does not exist." — with no scope identifier.
5. Then confirm GetTrainedModelInferenceJob with the SAME membershipIdentifier and ARN still answers "Trained Model Inference Job: <arn> not found in collaboration <scope id>.": the two operations must diverge in wording, not share one template.
6. Finally re-run the scoping assertions these checks never reached: the same ARN sent under a second membership of the same caller must be refused with ValidationException "Resource <arn> must belong to membership Id <membershipIdentifier>.", and both memberships must still list no inference jobs.
