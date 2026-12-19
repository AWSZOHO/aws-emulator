Issue-Source: trace-sweep-divergence
Issue-Trace: cleanroomsml-trained-model-inference-job-refusals-in-membership
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cleanroomsml-trained-model-inference-job-refusals-in-membership
Issue-Shape-Id: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Key: cleanroomsml|GetTrainedModelInferenceJob|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Trace-Services: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Commit: f5d332db8bf582ea2fc2735fa0b5705385e43ec2

# cleanroomsml GetTrainedModelInferenceJob not-found message names the membership's resolved collaboration id instead of the requested membershipIdentifier

> _Note: this issue was identified against the code base at commit `f5d332db8bf582ea2fc2735fa0b5705385e43ec2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTrainedModelInferenceJob

## Description
Cause 1 of 1: GetTrainedModelInferenceJob's ResourceNotFoundException message now uses AWS's " not found in collaboration <id>." sentence, but it fills the scope-identifier slot with the identifier the emulator resolves out of its own state (the collaboration the addressed membership belongs to) rather than with the identifier taken from the request. Fixture cleanroomsml-trained-model-inference-job-refusals-in-membership, step task#5.

AWS: GetTrainedModelInferenceJob is GET /memberships/{membershipIdentifier}/trained-model-inference-jobs/{trainedModelInferenceJobArn}; both path labels are required @httpLabel (membershipIdentifier -> UUID, length 36/36, pattern ^[0-9a-f]{8}-...; trainedModelInferenceJobArn -> TrainedModelInferenceJobArn, pattern ^arn:aws[-a-z]*:cleanrooms-ml:...:membership/<uuid>/trained-model-inference-job/...$), and the operation models ResourceNotFoundException with httpError 404 alongside AccessDeniedException(403), ThrottlingException(429) and ValidationException(400) — Smithy: services/service-com-amazonaws-cleanroomsml-awsstarkcontrolservice/smithy-model/com-amazonaws-cleanroomsml-awsstarkcontrolservice.json, GetTrainedModelInferenceJob errors + http binding. ResourceNotFoundException's message text is NOT modeled, so the wording is recorded behavior only. The recording shows HTTP 404 with message "Trained Model Inference Job: <trainedModelInferenceJobArn> not found in collaboration <scope identifier>." FIXED text of that template: the resource-kind prefix "Trained Model Inference Job: ", the clause " not found in collaboration ", and the terminating ".". VARIABLE parts: the job ARN, echoed verbatim from the request's trainedModelInferenceJobArn path label, and the scope identifier, which in the recording is the UUID the request itself addressed — the membershipIdentifier path label, identical to the membership segment of the requested ARN. The recorded response's scope identifier and its membershipIdentifier are the same value, and that value is NOT the identifier of the collaboration the emulator has the membership joined to.

Emulator: the same GET answers 404 with error code ResourceNotFoundException (status and code are correct and not at issue) and the correct prefix/clause, but substitutes a DIFFERENT uuid in the scope slot: the collaboration id it holds in state for the addressed membership. Replay detail for this step: `$.message: value_mismatch (expected 'Trained Model Inference Job: arn:aws:cleanrooms-ml:us-west-2:000000000000:membership/f0e05d0c-156b-422c-a9d8-93de6843afcf/trained-model-inference-job/9b4f6a20-3e7d-4c1a-b5f8-f241ebfe923b not found in collaboration f0e05d0c-156b-422c-a9d8-93de6843afcf.', got '... not found in collaboration ff224a3a-4def-4073-8192-d16a6ce6e125.')`. Both the account id and the three uuids in that line are per-run values; the requirement is the RELATION — the trailing identifier must be the one the request addressed (the membershipIdentifier path label / the ARN's membership segment), not a second, unrelated identifier read from state.

Why: the error message is part of the contract a client sees. A caller that parses the identifier out of the refusal — to correlate the failure with the membership it just called, to decide whether it looked in the wrong scope, or simply to assert the message in a test — receives a uuid that appears nowhere in its request and that it may never have seen (a collaboration id it is not otherwise told about). Correlation by the requested membership id silently fails, cross-membership diagnostics point at the wrong scope, and message assertions fail for reasons unrelated to the behavior under test. It also leaks an internal state linkage into an error string that AWS populates purely from the request.

Fix: the GetTrainedModelInferenceJob handler's not-found path in the cleanroomsml crate (services/service-com-amazonaws-cleanroomsml-awsstarkcontrolservice), and specifically the membership-scoped resource-not-found message builder it calls: it must format the scope identifier from the request's membershipIdentifier path label, not from a state lookup of that membership's collaboration. No status or error-code change is needed.

Related already-open issues (earlier stage of the same message, different keys, neither carries this fixture#step): 20261208T223452Z-cleanroomsml-gettrainedmodelinferencejob-answers-a-membership-scoped-unknown-job.md (behavioral check cleanroomsml.cancel-inference-job-unknown-arn-rejected — filed when the handler still emitted " does not exist."; the clause is now right and only the identifier is wrong) and 20261216T203440Z-cleanroomsml-canceltrainedmodelinferencejob-not-found-refusal-uses-the-get.md (the sibling Cancel operation, which must keep the " does not exist." wording). Neither covers this divergence, which is why it is filed separately.

Traces: cleanroomsml-trained-model-inference-job-refusals-in-membership#task#5 (GetTrainedModelInferenceJob, expected 404 / actual 404, key $.message).

## Evidence
Fixture cleanroomsml-trained-model-inference-job-refusals-in-membership, step task#5, verdict mismatch, divergence key service=cleanroomsml|GetTrainedModelInferenceJob|status=404->404|keys=$.message (affected_count 1).

Request: GET /memberships/{membershipIdentifier}/trained-model-inference-jobs/{trainedModelInferenceJobArn} where membershipIdentifier is a membership the caller holds and the ARN is a well-formed trained-model-inference-job ARN under that SAME membership naming no existing job.

Expected (AWS, recorded): HTTP 404, code ResourceNotFoundException, message "Trained Model Inference Job: <requested arn> not found in collaboration <the request's membershipIdentifier>."
Actual (emulator): HTTP 404, code ResourceNotFoundException, message "Trained Model Inference Job: <requested arn> not found in collaboration <the collaboration id the emulator has stored for that membership>."

Verbatim replay detail: $.message: value_mismatch (expected 'Trained Model Inference Job: arn:aws:cleanrooms-ml:us-west-2:000000000000:membership/f0e05d0c-156b-422c-a9d8-93de6843afcf/trained-model-inference-job/9b4f6a20-3e7d-4c1a-b5f8-f241ebfe923b not found in collaboration f0e05d0c-156b-422c-a9d8-93de6843afcf.', got 'Trained Model Inference Job: arn:aws:cleanrooms-ml:us-west-2:000000000000:membership/f0e05d0c-156b-422c-a9d8-93de6843afcf/trained-model-inference-job/9b4f6a20-3e7d-4c1a-b5f8-f241ebfe923b not found in collaboration ff224a3a-4def-4073-8192-d16a6ce6e125.')

Fixed vs variable: fixed text — "Trained Model Inference Job: ", " not found in collaboration ", trailing "."; variable — the job ARN (echoed from the request path label) and the scope identifier (the request's membershipIdentifier). The region, 12-digit account id and the uuids quoted above are per-run values, not literals to reproduce; what must hold is that the trailing identifier equals the membershipIdentifier the request addressed (equivalently, the membership segment of the requested ARN).

Smithy citation: services/service-com-amazonaws-cleanroomsml-awsstarkcontrolservice/smithy-model/com-amazonaws-cleanroomsml-awsstarkcontrolservice.json — GetTrainedModelInferenceJob http GET /memberships/{membershipIdentifier}/trained-model-inference-jobs/{trainedModelInferenceJobArn}, errors AccessDeniedException(403) / ResourceNotFoundException(404) / ThrottlingException(429) / ValidationException(400); message text unmodeled (recorded behavior only). Status 404 and code ResourceNotFoundException both match and are not part of this finding.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout.
2. Replay the wire corpus simparity-wire-aws-v1 and look at fixture cleanroomsml-trained-model-inference-job-refusals-in-membership, step task#5.
3. Or reproduce by hand:
   a. cleanrooms CreateCollaboration, then CreateMembership on it; keep BOTH the collaboration id and the membership id (they must differ).
   b. cleanroomsml GetTrainedModelInferenceJob(membershipIdentifier=<membership id>, trainedModelInferenceJobArn=arn:aws:cleanrooms-ml:<region>:<account>:membership/<membership id>/trained-model-inference-job/<fresh uuid>).
4. Observe: HTTP 404 ResourceNotFoundException whose message ends " not found in collaboration <collaboration id>." — the id of the collaboration the membership belongs to.
5. Expected: the message ends " not found in collaboration <membership id>." — the membershipIdentifier supplied in the request path (identical to the membership segment of the requested ARN).
