Issue-Source: trace-sweep-divergence
Issue-Trace: connecthealth-dataset-listing-in-new-domain
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connecthealth-dataset-listing-in-new-domain connecthealth-medical-coding-job-results-and-feedback
Issue-Shape-Id: com.amazonaws.connecthealth#ConnectHealth
Issue-Key: connecthealth|ListDatasets|4xx->4xx|$.message
Issue-Key: connecthealth|GetDataset|4xx->4xx|$.message
Issue-Key: connecthealth|DeleteDataset|4xx->4xx|$.message
Issue-Key: connecthealth|CreateDataset|4xx->4xx|$.message
Issue-Key: connecthealth|SubmitFeedback|4xx->2xx|$
Issue-Key: connecthealth|SubmitFeedback|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: connecthealth|SubmitFeedback|4xx->2xx|status
Issue-Key: connecthealth|StartMedicalCodingJob|4xx->2xx|$.message
Issue-Key: connecthealth|StartMedicalCodingJob|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: connecthealth|StartMedicalCodingJob|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.connecthealth#ConnectHealth
Issue-Trace-Services: com.amazonaws.connecthealth#ConnectHealth
Issue-Commit: 479ac13d18410581b063d6c35739e57eddcfccee

# connecthealth: 8 net-new causes — refusals of invalid dataset and medical-coding requests carry the wrong message or never happen

> _Note: this issue was identified against the code base at commit `479ac13d18410581b063d6c35739e57eddcfccee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDataset

## Description
Eight independent defects in how ConnectHealth refuses a request, found by replaying the wire fixture corpus against the emulator. Six are wrong refusal TEXT (right status, right error code, message that is not AWS's), and two are refusals that do not happen at all (the emulator answers success for a request AWS rejects). Each is a separate root cause and EACH must be closed before this issue is submitted.

Cause 1 of 8: a constraint refusal of a URI-bound member ECHOES the submitted value, which this service's refusals never do.
AWS: ListDatasets.maxResults is @range(min:1, max:100) and bound to the query string (Smithy: ListDatasets input maxResults -> Integer, httpQuery "maxResults", range 1..100; error ValidationException @httpError 400). A value past the bound is refused with HTTP 400 ValidationException and the clause rendered INSIDE AWS's envelope but with the value WITHHELD: "1 validation error detected: Value at '<memberPath>' failed to satisfy constraint: Member must have value less than or equal to <max>". The fixed text is "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must have value less than or equal to "; the variable parts are the member path as the model spells it and the bound the model declares — the value the caller submitted is NOT part of the message. This is the same withheld-value wording the service already keeps on its runtime endpoint (src/service/authorizer_refusal.rs, request_line_refusal: "the clause names the member and the requirement it failed and NO part of it is read off the request").
Emulator: the control plane renders the framework's value-echoing clause instead — "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" — so the refusal interpolates the caller's own value into the sentence.
Why: a client that matches on the service's refusal text (log scrapers, retry/clamp logic, assertion-driven SDK tests) sees a sentence AWS never emits, and the emulator discloses a request value in a response body where the real service deliberately does not.
Fix: the control-plane refusal wording — the boundary-walk refusal seam for the dataset operations (the same `Violation { value: None, sensitive: true }` selection authorizer_refusal.rs already uses, applied to the control plane rather than only the runtime host) — must withhold the value for every URI-bound member it refuses, instead of letting the framework's default echoing clause out.
Traces: connecthealth-dataset-listing-in-new-domain#task#4.

Cause 2 of 8: GetDataset words an unresolvable dataset as "Dataset not found: <id>" instead of AWS's "Dataset <id> not found".
AWS: GetDataset models ResourceNotFoundException @httpError 404 for a datasetId the domain does not hold (Smithy: GetDataset errors ResourceNotFoundException, httpError 404; datasetId @required len 1..64). Recorded behavior for the message: "Dataset <datasetId> not found" — the fixed text is "Dataset " and " not found", and the only variable part is the datasetId the request addressed, taken from the request.
Emulator: answers the correct 404 ResourceNotFoundException but with "Dataset not found: a0b1c2d3e4f5a6b7c8d9e0f1" — the identifier is placed after a colon rather than inside the sentence.
Why: the status is right, so a client branching on the code is fine, but any client or test that reads the message (and every operator reading a log) gets text the service never produces, and the two orderings are not interchangeable for anything parsing the id out of the sentence.
Fix: the shared message constructor crate::service::error_detail::dataset_not_found_message must state the recorded form "Dataset {id} not found" (keeping its bounded `echoed` rendering of the id).
Traces: connecthealth-dataset-listing-in-new-domain#task#5.

Cause 3 of 8: a @pattern refusal echoes the value AND quotes the pattern with the model's anchors.
AWS: GetDataset.datasetId is an @httpLabel bound to ^[a-z0-9]{1,64}$ (Smithy: GetDataset input datasetId -> DatasetId, httpLabel, pattern ^[a-z0-9]{1,64}$; ValidationException @httpError 400). A label outside that pattern is refused 400 with "1 validation error detected: Value at '<memberPath>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" — fixed text "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: "; the member path is the model's member name and the pattern is quoted UNANCHORED ([a-z0-9]{1,64}), and the submitted value does not appear at all.
Emulator: "1 validation error detected: Value 'Not-A-Dataset-Id' at 'datasetId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-z0-9]{1,64}$" — it both echoes the caller's value and prints the leading ^ and trailing $.
Why: same class of consequence as cause 1, plus a second mismatch: a client comparing the quoted pattern against the one it holds from the model sees a different string than AWS sends.
Fix: the control-plane constraint-refusal wording (same seam as cause 1) must withhold the value and render the member's @pattern without its anchors.
Traces: connecthealth-dataset-listing-in-new-domain#task#6.

Cause 4 of 8: DeleteDataset words an unresolvable dataset the same wrong way as cause 2.
AWS: DeleteDataset models ResourceNotFoundException @httpError 404 (Smithy: DeleteDataset errors include ResourceNotFoundException; success code 202). Recorded message: "Dataset <datasetId> not found" — fixed text "Dataset "/" not found" with the requested datasetId between them.
Emulator: 404 ResourceNotFoundException with "Dataset not found: f1e0d9c8b7a6f5e4d3c2b1a0".
Why: as cause 2; it is listed separately because the delete path is a second caller of the message, so a fix that only touches the read path leaves it diverging.
Fix: same constructor as cause 2 (error_detail::dataset_not_found_message) — both lookups go through it, so correcting it there closes the delete path too; confirm the delete handler states no wording of its own.
Traces: connecthealth-dataset-listing-in-new-domain#task#7.

Cause 5 of 8: a required BODY member the request omits is refused with the per-member clause instead of this service's fixed body-refusal sentence.
AWS: CreateDataset.config is @required and lives in the JSON body (Smithy: CreateDataset input config -> DatasetConfig @required; ValidationException @httpError 400). A body the operation's shapes reject is refused 400 with ONE fixed sentence that names neither the member nor the value: "Request validation failed" (no variable parts) — the sentence the service already holds as crate::service::error_detail::REQUEST_VALIDATION_FAILED_MESSAGE for body refusals.
Emulator: the framework's boundary walk answers 400 with "1 validation error detected: Value null at 'config' failed to satisfy constraint: Member must not be null", naming the body member and its state.
Why: AWS deliberately says nothing about the body a request carried; the emulator discloses which body member was at fault and emits a sentence the service never produces, so clients and tests keyed to the documented refusal text do not match.
Fix: the dataset plane must word a refusal that names any BODY member with the fixed REQUEST_VALIDATION_FAILED_MESSAGE (the collapse that src/service/authorizer_refusal.rs::body_refusal already implements for the runtime host), rather than letting the framework's per-member clause out of the control plane.
Traces: connecthealth-dataset-listing-in-new-domain#task#8.

Cause 6 of 8: an unresolvable domain is worded "Domain not found: <id>" instead of "Domain <id> not found".
AWS: ListDatasets models ResourceNotFoundException @httpError 404 for a domainId that resolves to no domain (Smithy: ListDatasets errors include ResourceNotFoundException; domainId @httpLabel @required, pattern ^(hai-|dom-)[a-z0-9]+$). Recorded message: "Domain <domainId> not found" — fixed text "Domain " and " not found", the domainId taken from the request.
Emulator: 404 ResourceNotFoundException with "Domain not found: dom-f70395b9948ecffe".
Why: as cause 2, on the identifier every operation of this service is scoped by, so it is the message clients meet most often.
Fix: crate::service::error_detail::domain_not_found_message (src/service/error_detail.rs:146-148) must state "Domain {id} not found", keeping the bounded `echoed` rendering; the unit tests in that module that assert the colon form must move with it.
Traces: connecthealth-dataset-listing-in-new-domain#task#12.

Cause 7 of 8: SubmitFeedback ACCEPTS an artifactSourceId that names no medical coding job of the request's domain.
AWS: SubmitFeedback.artifactSourceId is required and, for MEDICAL_CODES, is the medical coding job id (Smithy: SubmitFeedback input artifactSourceId @required, uuid pattern; errors include ResourceNotFoundException @httpError 404; success code 202). An artifactSourceId the request's domain holds no such job for is refused with HTTP 404 ResourceNotFoundException, x-amzn-errortype: ResourceNotFoundException, and the body detail keyed under "Message" (this plane's key, as crate::ops::types::exception_wire::AnsweringPlane records for the planes that capitalise it) carrying the FIXED sentence "The medical coding job was not found." — no variable parts.
Emulator: answers HTTP 202 with an empty JSON body and no x-amzn-errortype header, and records the feedback: the handler resolves the domain (and subscriptionId when present) but stores artifactSourceId verbatim without resolving it against the domain's medical coding jobs.
Why: a write path silently succeeds for a resource that does not exist. A caller that mistyped or reused a stale job id is told its feedback was attached, and code that relies on the modelled 404 to detect a wrong/stale artifact id never sees it.
Fix: SubmitFeedback's handler must resolve artifactSourceId within the request's domain for the given artifactType BEFORE anything is recorded, and answer the modelled 404 with that fixed sentence keyed as this plane keys it. Note: open issue 20261216T224526Z-connecthealth-3-net-new-causes-the-medical-coding.md describes the same handler gap from the behavioral suite (its Cause 2) — it does NOT carry this fixture step's replay key, so this wire cause is filed here and must be re-replayed against this step.
Traces: connecthealth-medical-coding-job-results-and-feedback#task#8.

Cause 8 of 8: StartMedicalCodingJob STARTS a job for a request AWS refuses as invalid.
AWS: StartMedicalCodingJob is served on the runtime host (Smithy: endpoint hostPrefix "runtime."; input text @required pattern [\s\S]*\S[\s\S]* @sensitive, outputDataConfig @required; errors include ValidationException @httpError 400; success code 200). A request whose own values its shapes reject is refused with HTTP 400 ValidationException, x-amzn-errortype: ValidationException, and this endpoint's one fixed sentence "Request validation failed" (no variable parts — it names neither the member nor the value, exactly as error_detail::REQUEST_VALIDATION_FAILED_MESSAGE documents for the runtime host).
Emulator: answers HTTP 200 — it mints a job id/ARN and persists a SUBMITTED job — with no message and no x-amzn-errortype header. src/service/authorizer_refusal.rs:62-66 states the reason outright: GetMedicalCodingJob, StartMedicalCodingJob and SubmitFeedback are "left as they are" because nothing recorded showed how the runtime host answers for them, so no front door validates their bodies; the handler itself (src/ops/start_medical_coding_job.rs) validates only domainId/datasetId resolution and the per-domain job ceiling.
Why: the worst class of divergence — an invalid request is accepted and leaves durable state. A client gets a jobId for work that AWS never started, then polls GetMedicalCodingJob and observes a job progressing, so the error is never surfaced at all.
Fix: serve StartMedicalCodingJob (and its runtime-host siblings) behind the same front door the patient-insights operations use — src/service/authorizer_refusal.rs::serve / body_refusal / request_line_refusal — so a request its shapes reject is refused 400 ValidationException with the fixed "Request validation failed" before the handler mints anything.
Traces: connecthealth-medical-coding-job-results-and-feedback#task#9.

Related open issues, none of which covers the above: 20261114T103624Z-connecthealth-3-net-new-causes-in-startpatientinsightsjob-clienttoken.md, 20261127T230030Z-connecthealth-3-net-new-causes-the-scribe-streaming.md, 20261130T123332Z-connecthealth-deletedomain-a-never-allocated-domainid-is-refused.md, 20261216T224526Z-connecthealth-3-net-new-causes-the-medical-coding.md. The CreateDomain onboardingGeneration divergence seen in the same replay is already owned by 20261212T055613Z-connecthealth-createdomain-reports-onboardinggeneration-legacy-instead-of-the.md and is not re-filed here.

## Evidence
Replay of trace set simparity-wire-aws-v1 (15 fixtures, 142 steps, 132 passed, 10 mismatched).

Cause 1 — connecthealth-dataset-listing-in-new-domain#task#4, ListDatasets, status 400 expected and 400 observed:
  Expected $.message: "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"
  Actual   $.message: "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"
  (the emulator's own unit test asserts the echoing form: src/service/error_detail.rs:418-442.)

Cause 2 — connecthealth-dataset-listing-in-new-domain#task#5, GetDataset, 404 expected and 404 observed:
  Expected $.message: 'Dataset <datasetId> not found'
  Actual   $.message: 'Dataset not found: <datasetId>'  (src/service/error_detail.rs:188-190)

Cause 3 — connecthealth-dataset-listing-in-new-domain#task#6, GetDataset, 400 expected and 400 observed:
  Expected $.message: "1 validation error detected: Value at 'datasetId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{1,64}"
  Actual   $.message: "1 validation error detected: Value 'Not-A-Dataset-Id' at 'datasetId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-z0-9]{1,64}$"

Cause 4 — connecthealth-dataset-listing-in-new-domain#task#7, DeleteDataset, 404 expected and 404 observed:
  Expected $.message: 'Dataset <datasetId> not found'
  Actual   $.message: 'Dataset not found: <datasetId>'

Cause 5 — connecthealth-dataset-listing-in-new-domain#task#8, CreateDataset, 400 expected and 400 observed:
  Expected $.message: 'Request validation failed'
  Actual   $.message: "1 validation error detected: Value null at 'config' failed to satisfy constraint: Member must not be null"

Cause 6 — connecthealth-dataset-listing-in-new-domain#task#12, ListDatasets, 404 expected and 404 observed:
  Expected $.message: 'Domain <domainId> not found'
  Actual   $.message: 'Domain not found: <domainId>'  (src/service/error_detail.rs:146-148)

Cause 7 — connecthealth-medical-coding-job-results-and-feedback#task#8, SubmitFeedback:
  Expected: status 404, body {'Message': 'The medical coding job was not found.'}, header x-amzn-errortype present
  Actual:   status 202, body {}, no x-amzn-errortype header

Cause 8 — connecthealth-medical-coding-job-results-and-feedback#task#9, StartMedicalCodingJob:
  Expected: status 400, $.message 'Request validation failed', header x-amzn-errortype present
  Actual:   status 200 (a job minted and persisted), $.message absent, no x-amzn-errortype header

## Steps to Reproduce
Replay the wire corpus: replay_wire_corpus() on trace set simparity-wire-aws-v1 and read the two fixtures named below, or reproduce by hand against the emulator.

Common setup: CreateDomain, then CreateDataset to obtain a dataset in the domain.

Cause 1: GET /domains/{domainId}/datasets?maxResults=101. Observe 400 whose message interpolates '101'; AWS withholds the value.
Cause 2: GET /domains/{domainId}/datasets/{datasetId} for an id the domain does not hold. Observe 'Dataset not found: <id>'; expect 'Dataset <id> not found'.
Cause 3: GET /domains/{domainId}/datasets/Not-A-Dataset-Id (a label outside ^[a-z0-9]{1,64}$). Observe the value echoed and the anchored pattern quoted; expect neither.
Cause 4: DELETE /domains/{domainId}/datasets/{unknown datasetId}. Observe 'Dataset not found: <id>'; expect 'Dataset <id> not found'.
Cause 5: POST /domains/{domainId}/datasets with a body that omits the required 'config'. Observe the per-member clause; expect 'Request validation failed'.
Cause 6: GET /domains/{unallocated but well-formed domainId}/datasets. Observe 'Domain not found: <id>'; expect 'Domain <id> not found'.
Cause 7: POST /domain/{domainId}/feedback with artifactType=MEDICAL_CODES and an artifactSourceId (a well-formed uuid) that names no medical coding job of that domain. Observe 202 with an empty body; expect 404 ResourceNotFoundException with {"Message":"The medical coding job was not found."}.
Cause 8: POST /domain/{domainId}/medical-coding-job with a request body its shapes reject. Observe 200 with a minted jobArn/jobId (and GetMedicalCodingJob then reporting that job); expect 400 ValidationException 'Request validation failed' and no job created.
