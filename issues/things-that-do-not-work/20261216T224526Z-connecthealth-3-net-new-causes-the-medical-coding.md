Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connecthealth.medical-coding-job-succeeds-and-writes-codes-file connecthealth.submit-feedback-job-from-another-domain-rejected connecthealth.submit-feedback-reused-token-with-changed-uri-rejected
Issue-Shape-Id: com.amazonaws.connecthealth#ConnectHealth
Issue-Key: connecthealth.medical-coding-job-succeeds-and-writes-codes-file|run#31|KeyError|codes = json.loads(obj["Body"].read())["medicalCodes"]
Issue-Key: connecthealth.submit-feedback-job-from-another-domain-rejected|_code_and_message#19|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: connecthealth.submit-feedback-reused-token-with-changed-uri-rejected|_refusal#24|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.connecthealth#ConnectHealth
Issue-Trace-Services: com.amazonaws.connecthealth#ConnectHealth
Issue-Commit: 90ab7802670ab9777e8814960e23f76c9aff07da

# connecthealth: 3 net-new causes — the medical-coding output document uses non-AWS keys and carries no codes, and SubmitFeedback neither scopes artifactSourceId to its domain nor refuses a reused clientToken whose parameters changed

> _Note: this issue was identified against the code base at commit `90ab7802670ab9777e8814960e23f76c9aff07da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitFeedback

## Description
Three independent defects in the ConnectHealth medical-coding/feedback data plane, all found by replaying behavioral checks against the emulator. Each is a separate root cause and each must be closed before this issue is submitted.

Cause 1 of 3: the medical-coding job's output document is written with this emulator's own PascalCase schema and an always-empty code set, instead of the documented medical-codes.json schema.
AWS: StartMedicalCodingJob "generates medical codes (ICD-10 and CPT) for clinical text" and writes them under the configured outputDataConfig.s3OutputPath (Smithy: MedicalCodingOutputDataConfig.s3OutputPath @required; GetMedicalCodingJob.medicalCodingOutput -> MedicalCodingOutput.uri "The Amazon S3 location of the medical codes that the job generated"). The model declares no shape for the document body, so this is recorded behavior only: the recording shows the object at <s3OutputPath>/<jobId>/medical-codes.json served with ContentType application/json and a JSON body whose TOP-LEVEL member is `medicalCodes`, a NON-EMPTY array; every element carries `system` drawn from {ICD10, CPT}, a code `name`, `unit` = 1, and an `evidence` list whose entries carry `text` plus `startOffset`/`endOffset` that index the job's own input text, so that text[startOffset:endOffset] == text (see https://docs.aws.amazon.com/connecthealth/latest/userguide/mc-outputs.html).
Emulator: the job reaches SUCCEEDED and the object is written and readable, but its body is {"JobId":…, "GeneratedAt":…, "DatasetId":…, "InputCharacterCount":…, "MedicalCodes":{"Icd10Codes":[],"CptCodes":[],"TotalCount":0}}. A client reading the documented member gets KeyError: 'medicalCodes'; even after renaming, the code set is empty and no code carries system/name/unit/evidence.
Why: every consumer of a medical coding job reads the result document — the API only hands back a URI. A client that parses medical-codes.json cannot find the member at all, so the whole happy path of the feature is unusable against the emulator; code review/feedback flows that depend on evidence offsets into the note have nothing to anchor on.
Fix: the codes-document builder in the medical-coding run state must emit the documented schema — a top-level `medicalCodes` array of {system, name, unit, evidence[{text, startOffset, endOffset}]} entries derived from the job's own stored input text so each evidence span is literally that text at its offsets — rather than the service's private PascalCase summary with an empty code set.
Traces: connecthealth.medical-coding-job-succeeds-and-writes-codes-file.

Cause 2 of 3: SubmitFeedback accepts an artifactSourceId that belongs to a medical coding job of ANOTHER domain.
AWS: SubmitFeedback's artifactSourceId is "For a set of medical codes, this is the medical coding job ID" and the operation models ResourceNotFoundException (Smithy: SubmitFeedback errors include ResourceNotFoundException, httpError 404; http code 202 on success). A medical coding job is scoped to the domain it was started in, so naming a job of a different domain is refused with ResourceNotFoundException and the fixed message "The medical coding job was not found." (no variable parts). The recording confirms the same isolation on the read path: GetMedicalCodingJob under the wrong domain answers ResourceNotFoundException "Job <jobArn> does not exist.", where "Job " and " does not exist." are fixed text and <jobArn> is the ARN built from the request's domain/job ids.
Emulator: SubmitFeedback(domainId=<other domain>, artifactType=MEDICAL_CODES, artifactSourceId=<job of the home domain>) returns HTTP 202 with an empty body and records the feedback. The handler resolves only the domain and, when present, the subscriptionId; artifactSourceId is stored verbatim and never resolved against the domain's medical coding jobs or scribe sessions.
Why: cross-domain isolation is broken on a write path. A caller that mistargets a domain gets a silent 202 and believes feedback was attached to a job it names, while no such job exists in that domain; code that relies on the 404 to detect a wrong-domain/stale job id never sees it.
Fix: SubmitFeedback's handler must resolve artifactSourceId within the request's domain for the given artifactType (medical coding job for MEDICAL_CODES, listening session for CLINICAL_DOC) and answer the modelled 404 ResourceNotFoundException with "The medical coding job was not found." when it does not resolve, before anything is recorded.
Traces: connecthealth.submit-feedback-job-from-another-domain-rejected.

Cause 3 of 3: SubmitFeedback treats any repeat of a clientToken as an accepted retry, even when the request's parameters differ.
AWS: clientToken is @idempotencyToken (Smithy: IdempotencyToken, len 1..128) and "If this token matches a previous request, the service ignores the request but does not return an error" — that applies to a request that MATCHES. A token replayed with a DIFFERENT signedArtifactS3Uri is a conflicting submission and is refused with ValidationException (httpError 400) whose message is "clientToken was already used for a different submission for accountId=<accountId>, domainId=<domainId>, artifactType=<artifactType>, artifactSourceId=<artifactSourceId>." — the clause "clientToken was already used for a different submission for accountId=", ", domainId=", ", artifactType=", ", artifactSourceId=" and the trailing "." are fixed text; the accountId is the caller's account, and domainId/artifactType/artifactSourceId are the values from the request. The same changed request under a fresh token is accepted with HTTP 202.
Emulator: the third call — same token, signedArtifactS3Uri changed to the second object — answers HTTP 202 with an empty body instead of the ValidationException. The handler's repeat test only asks whether the domain already holds a feedback record carrying that clientToken; it never compares the stored submission's parameters with the new request's, so every token repeat is swallowed as a retry.
Why: an idempotency token silently stops being a safety mechanism. A client that reuses a token by mistake (a retry loop that rebuilt the artifact URI, a resubmission after re-signing) is told its new submission succeeded while the service recorded nothing, losing the feedback with no error to act on.
Fix: SubmitFeedback's handler must key the recorded submission by clientToken together with the submission's parameters: an identical repeat stays a 202 no-op, and a repeat that differs in any recorded parameter (signedArtifactS3Uri, generatedArtifactS3Uri, artifactType, artifactSourceId, subscriptionId, comments) is refused with the modelled ValidationException and the message above.
Traces: connecthealth.submit-feedback-reused-token-with-changed-uri-rejected.

Related open issues (none of them covers the above): 20261114T103624Z-connecthealth-3-net-new-causes-in-startpatientinsightsjob-clienttoken.md (StartPatientInsightsJob token handling), 20261127T230030Z-connecthealth-3-net-new-causes-the-scribe-streaming.md (scribe streaming / StartPatientInsightsJob), 20261130T123332Z-connecthealth-deletedomain-a-never-allocated-domainid-is-refused.md (DeleteDomain).

## Evidence
Cause 1 — connecthealth.medical-coding-job-succeeds-and-writes-codes-file:
  Expected: GetObject on medicalCodingOutput.uri (s3://<bucket>/codes/<jobId>/medical-codes.json) returns ContentType application/json and a body whose top-level "medicalCodes" is a non-empty list; every code has system in {ICD10, CPT}, unit == 1, and evidence passages where _NOTE[startOffset:endOffset] == text.
  Actual: json.loads(obj["Body"].read())["medicalCodes"] raises KeyError: 'medicalCodes'. The emulator's document (services/service-com-amazonaws-connecthealth-connecthealth/src/state/medical_coding_run.rs:272-286, fn codes_document) is {"JobId","GeneratedAt","DatasetId","InputCharacterCount","MedicalCodes":{"Icd10Codes":[],"CptCodes":[],"TotalCount":0}} — wrong member names and, by construction, no codes at all.

Cause 2 — connecthealth.submit-feedback-job-from-another-domain-rejected:
  Expected: SubmitFeedback(domainId=<other>, artifactType=MEDICAL_CODES, artifactSourceId=<job started in <home>>, signedArtifactS3Uri=s3://<bucket>/signed/final.json) is refused with ("ResourceNotFoundException", "The medical coding job was not found.") — HTTP 404.
  Actual: AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 202, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '2', ...}}} — HTTP 202, empty body, feedback recorded. Handler: services/service-com-amazonaws-connecthealth-connecthealth/src/ops/submit_feedback.rs:199-276 resolves only domainId (and subscriptionId when given); input.artifact_source_id is stored at line 260 without any lookup.

Cause 3 — connecthealth.submit-feedback-reused-token-with-changed-uri-rejected:
  Sequence: submit(first, token) -> 202; submit(first, token) again -> 202 (correct no-op retry); submit(second, token) with signedArtifactS3Uri changed.
  Expected: ("ValidationException", "clientToken was already used for a different submission for accountId=<id>, domainId=<id>, artifactType=MEDICAL_CODES, artifactSourceId=<id>.") — HTTP 400; then submit(second, <new token>) -> 202.
  Actual: AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 202, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '2', ...}}}. Handler: submit_feedback.rs:223-235 — the `repeat` test matches on client_token alone and returns Ok(SubmitFeedbackOutput {}) for any token the domain has already seen.

## Steps to Reproduce
Common setup: create an S3 bucket in the request Region, CreateDomain, StartMedicalCodingJob(domainId, text=<clinical note>, outputDataConfig={s3OutputPath: s3://<bucket>/<prefix>/}, clientToken=<uuid>), then poll GetMedicalCodingJob until jobStatus is SUCCEEDED.

Cause 1: read medicalCodingOutput.uri from the completed job and GetObject it; parse the body as JSON and read the top-level "medicalCodes" member. Observed: the member is absent (body uses "MedicalCodes" with Icd10Codes/CptCodes/TotalCount and no codes). Expected: a non-empty "medicalCodes" array of {system, name, unit:1, evidence:[{text, startOffset, endOffset}]} whose evidence spans cut the job's input text.

Cause 2: CreateDomain a SECOND domain, PutObject a signed artifact into the bucket, then call SubmitFeedback(domainId=<second domain>, artifactType=MEDICAL_CODES, artifactSourceId=<jobId from the first domain>, signedArtifactS3Uri=s3://<bucket>/signed/final.json, clientToken=<uuid>). Observed: HTTP 202. Expected: HTTP 404 ResourceNotFoundException "The medical coding job was not found." (GetMedicalCodingJob(domainId=<second domain>, jobId=<jobId>) does correctly answer ResourceNotFoundException "Job <jobArn> does not exist.").

Cause 3: PutObject two signed artifacts (final/first.json, final/second.json). With one token T, call SubmitFeedback(domainId, MEDICAL_CODES, artifactSourceId=<jobId>, signedArtifactS3Uri=s3://<bucket>/final/first.json, comments=…, clientToken=T) twice — both answer 202. Call it a third time with signedArtifactS3Uri=s3://<bucket>/final/second.json and the SAME token T. Observed: HTTP 202. Expected: HTTP 400 ValidationException "clientToken was already used for a different submission for accountId=<accountId>, domainId=<domainId>, artifactType=MEDICAL_CODES, artifactSourceId=<artifactSourceId>." Finally, the changed request under a fresh token must answer 202.
