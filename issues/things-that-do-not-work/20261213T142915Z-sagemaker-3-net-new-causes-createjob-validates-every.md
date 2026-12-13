Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.create-job-duplicate-name-rejected-until-deleted sagemaker.data-quality-job-runs-word-count-and-deletes sagemaker.job-schema-version-past-latest-not-found sagemaker.list-actions-filters-by-source-uri-and-action-type
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|CreateJob|ValidationException
Issue-Key: sagemaker.job-schema-version-past-latest-not-found|run#2|AssertionError|assert message == expected, f"refusal message {message!r}, expected {expected!r}"
Issue-Key: sagemaker.list-actions-filters-by-source-uri-and-action-type|run#24|AssertionError|assert (code, message) == (
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: bca4c6ff1779226611c35c09764e9dd3767e6897

# sagemaker: 3 net-new causes — CreateJob validates every JobCategory against one hard-coded config schema, and DescribeJobSchemaVersion / ListActions refusals use emulator wording

> _Note: this issue was identified against the code base at commit `bca4c6ff1779226611c35c09764e9dd3767e6897`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateJob

## Description
Three independent net-new root causes under the `sagemaker` service heading. This issue bundles THREE causes (Cause 1 of 3 ... Cause 3 of 3) and ALL THREE must be closed before submitting.

Cause 1 of 3: CreateJob validates the configuration document against ONE hard-coded schema, whatever JobCategory/JobConfigSchemaVersion the request names, so a valid DataQualityEvaluation job is refused.
AWS:      Smithy: CreateJob requires JobName, RoleArn, JobCategory (enum JobCategory = AgentRFT | SyntheticDataGeneration | DataQualityEvaluation | AgentRFTEvaluation | GenAIEvaluation | GapAnalysis | DataTransformation), JobConfigSchemaVersion (JobSchemaVersion, @length 5..16, @pattern ^\d+\.\d+\.\d+$) and JobConfigDocument (@length 1..262144); its modeled errors are ResourceInUse, ResourceLimitExceeded and ResourceNotFound (all HTTP 400). CreateJob's own documentation states the contract: "Before creating a job, call ListJobSchemaVersions and DescribeJobSchemaVersion to retrieve the configuration schema for your job category. The JobConfigDocument must conform to the schema specified by JobConfigSchemaVersion." i.e. the schema a document is judged against is selected by the (JobCategory, JobConfigSchemaVersion) PAIR — a schema is per-category, which is why ListJobSchemaVersions/DescribeJobSchemaVersion both take JobCategory as a required member. Recorded behavior: a CreateJob with JobCategory=DataQualityEvaluation, JobConfigSchemaVersion=3.0.0 and a document carrying InputDataConfig / OutputDataConfig / EvaluationConfig is ACCEPTED (HTTP 200) and returns a JobArn of the form arn:<partition>:sagemaker:<region>:<account>:job/<JobCategory>/<JobName>.
Emulator: the same request is refused HTTP 400 ValidationException with `Job config document failed schema validation: object instance has properties which are not allowed by the schema: ["EvaluationConfig"]; object has missing required properties (["AgentConfig","ModelPackageConfig","TrainingConfig"])` — the required-property set named in the diagnostic (AgentConfig/ModelPackageConfig/TrainingConfig) is a FINE-TUNING category's schema, not the DataQualityEvaluation schema. The category and the requested schema version are never consulted: services/service-com-amazonaws-sagemaker-sagemaker/src/ops/create_job.rs:292 calls `crate::state::job_config_document_refusal(&input.job_config_document)` with the document ALONE — neither `input.job_category` nor `input.job_config_schema_version` is passed — so the single schema stated in `crate::state::job_config_schema` is applied to all seven categories and every advertised version.
Why:      every job category other than the one whose schema happens to be hard-coded is unusable: a client that did exactly what the API documents (ListJobSchemaVersions → DescribeJobSchemaVersion → CreateJob with a conforming document) has its valid request refused as malformed, and the diagnostic names required properties that do not appear in the schema the service itself published for that category, so the client has no way to repair the document. All downstream behavior of those categories (DescribeJob, ListJobs, StopJob, DeleteJob, name-reuse after delete) is unreachable.
Fix:      CreateJob's validation (`validate_request` in services/service-com-amazonaws-sagemaker-sagemaker/src/ops/create_job.rs) and the schema catalog it calls in services/service-com-amazonaws-sagemaker-sagemaker/src/state.rs: select the schema by the (JobCategory, JobConfigSchemaVersion) pair the request carries — the same catalog DescribeJobSchemaVersion/ListJobSchemaVersions read — and validate the document against THAT schema.
Traces:   sagemaker.create-job-duplicate-name-rejected-until-deleted, sagemaker.data-quality-job-runs-word-count-and-deletes (both fail on the FIRST CreateJob of the check, so neither reaches the behavior it was written to check).

Cause 2 of 3: DescribeJobSchemaVersion's not-found refusal drops the job category from the message.
AWS:      Smithy: DescribeJobSchemaVersion takes required JobCategory plus optional JobConfigSchemaVersion and models ResourceNotFound (HTTP 400); the sentence is recorded behavior only. Recorded: HTTP 400, code ResourceNotFound, Message = `Schema version <JobConfigSchemaVersion> not found for job category <JobCategory>`. Fixed text: `Schema version `, ` not found for job category `; the variable parts are the schema version and the job category taken from the request.
Emulator: the same status and the same error code, but Message = `Could not find job config schema version "<JobConfigSchemaVersion>".` — the job category, which is half of the resource's identity, is dropped and the version is double-quoted and followed by a period.
Why:      a caller that probes several categories for one version cannot tell from the message which (category, version) pair was missing, and a client matching AWS's sentence does not recognise the refusal at all.
Fix:      DescribeJobSchemaVersion's handler validation (services/service-com-amazonaws-sagemaker-sagemaker/src/ops/describe_job_schema_version.rs) — emit AWS's sentence naming both the requested version and the job category. NOTE: open issue 20261210T034307Z-sagemaker-describe-list-stop-and-delete-refusals-use.md describes this same wording divergence as its Cause 1, grounded in a WIRE fixture; this behavioral check is not carried by its replay keys, so it is filed here and should be closed together with it.
Traces:   sagemaker.job-schema-version-past-latest-not-found.

Cause 3 of 3: ListActions's "both filters given" refusal uses emulator wording.
AWS:      Smithy: ListActions accepts SourceUri (@length 1..2048) and ActionType (String256) as alternative filters and models only ResourceNotFound, so the mutually-exclusive-filter refusal is recorded behavior only. Recorded: HTTP 400, code ValidationException, Message = `Either SourceUri or ActionType can be given, but not both.` — the sentence is entirely fixed text with no variable part (the member names are the two modeled member names, not request values).
Emulator: the same status and the same error code, but Message = `Only one of SourceUri and ActionType may be specified.`
Why:      a client that string-matches AWS's sentence to distinguish "you asked for two filters" from any other validation failure cannot, so a lineage browser that retries with one filter instead treats the refusal as fatal; exact-match assertions and log-scraping alerts tuned on AWS's text fail.
Fix:      ListActions's handler validation (services/service-com-amazonaws-sagemaker-sagemaker/src/ops/list_actions.rs) — emit AWS's fixed sentence for the mutually-exclusive filter refusal. Related open issue: 20261210T034307Z-sagemaker-describe-list-stop-and-delete-refusals-use.md bundles the same class of wording defect for other list/describe operations, but does not name ListActions.
Traces:   sagemaker.list-actions-filters-by-source-uri-and-action-type (every other assertion in that check — the SourceUri filter, the ActionType filter, both sort orders, the statuses and the post-delete listings — passed).

## Evidence
Cause 1 — sagemaker.create-job-duplicate-name-rejected-until-deleted and sagemaker.data-quality-job-runs-word-count-and-deletes, CreateJob, expected HTTP 200 with a JobArn, got HTTP 400:
  botocore.exceptions.ClientError: An error occurred (ValidationException) when calling the CreateJob operation: Job config document failed schema validation: object instance has properties which are not allowed by the schema: ["EvaluationConfig"]; object has missing required properties (["AgentConfig","ModelPackageConfig","TrainingConfig"])
  Request: JobCategory='DataQualityEvaluation', JobConfigSchemaVersion='3.0.0', JobConfigDocument={"InputDataConfig":[{"DatasetArn":<hub-content ARN>}],"OutputDataConfig":{"S3OutputPath":"s3://<bucket>/results/"},"EvaluationConfig":{"Operations":[{"Operator":"word_count","Config":{"View":[{"Role":"Text","Column":"line"}]}}]}}.

Cause 2 — sagemaker.job-schema-version-past-latest-not-found, DescribeJobSchemaVersion, 400 vs 400, code ResourceNotFound both sides:
  AssertionError: refusal message 'Could not find job config schema version "1.0.1".', expected 'Schema version 1.0.1 not found for job category AgentRFT'
  (1.0.1 is one patch past the highest version ListJobSchemaVersions advertised for that category in this run; the version and the category are request values, not part of the required text.)

Cause 3 — sagemaker.list-actions-filters-by-source-uri-and-action-type, ListActions, 400 vs 400, code ValidationException both sides:
  AssertionError: SourceUri with ActionType gave code 'ValidationException' and message 'Only one of SourceUri and ActionType may be specified.'
  expected ('ValidationException', 'Either SourceUri or ActionType can be given, but not both.')

## Steps to Reproduce
Cause 1: ListJobSchemaVersions(JobCategory='DataQualityEvaluation') and DescribeJobSchemaVersion for one advertised version, then CreateJob(JobName=<unique>, RoleArn=<a role trusting sagemaker.amazonaws.com>, JobCategory='DataQualityEvaluation', JobConfigSchemaVersion='3.0.0', JobConfigDocument=<a document conforming to THAT category's published schema, e.g. InputDataConfig + OutputDataConfig + EvaluationConfig>). Expect HTTP 200 and a JobArn arn:<partition>:sagemaker:<region>:<account>:job/DataQualityEvaluation/<JobName>; the emulator answers 400 ValidationException naming AgentConfig/ModelPackageConfig/TrainingConfig as required.
Cause 2: DescribeJobSchemaVersion(JobCategory='AgentRFT', JobConfigSchemaVersion=<one patch past the highest version ListJobSchemaVersions advertises for that category>). Expect 400 ResourceNotFound with Message 'Schema version <version> not found for job category AgentRFT'.
Cause 3: CreateAction twice with distinct SourceUri values and a shared ActionType, then ListActions(SourceUri=<one of them>, ActionType=<the shared type>). Expect 400 ValidationException with Message exactly 'Either SourceUri or ActionType can be given, but not both.'

## Evidence
Cause 1 — sagemaker.create-job-duplicate-name-rejected-until-deleted / sagemaker.data-quality-job-runs-word-count-and-deletes, CreateJob: expected HTTP 200 + JobArn, got HTTP 400 ValidationException 'Job config document failed schema validation: object instance has properties which are not allowed by the schema: ["EvaluationConfig"]; object has missing required properties (["AgentConfig","ModelPackageConfig","TrainingConfig"])' for JobCategory='DataQualityEvaluation', JobConfigSchemaVersion='3.0.0'. create_job.rs:292 passes only the document to crate::state::job_config_document_refusal — the category and version are never used to select a schema.

Cause 2 — sagemaker.job-schema-version-past-latest-not-found, DescribeJobSchemaVersion, 400/ResourceNotFound both sides: message 'Could not find job config schema version "1.0.1".', expected 'Schema version 1.0.1 not found for job category AgentRFT'.

Cause 3 — sagemaker.list-actions-filters-by-source-uri-and-action-type, ListActions, 400/ValidationException both sides: message 'Only one of SourceUri and ActionType may be specified.', expected 'Either SourceUri or ActionType can be given, but not both.'

## Steps to Reproduce
Cause 1: ListJobSchemaVersions(JobCategory='DataQualityEvaluation'), DescribeJobSchemaVersion for an advertised version, then CreateJob(JobName=<unique>, RoleArn=<role trusting sagemaker.amazonaws.com>, JobCategory='DataQualityEvaluation', JobConfigSchemaVersion='3.0.0', JobConfigDocument=<document conforming to that category's published schema: InputDataConfig + OutputDataConfig + EvaluationConfig>) — expect 200 and a JobArn .../job/DataQualityEvaluation/<JobName>.
Cause 2: DescribeJobSchemaVersion(JobCategory='AgentRFT', JobConfigSchemaVersion=<one patch past the highest advertised version>) — expect 400 ResourceNotFound, Message 'Schema version <version> not found for job category AgentRFT'.
Cause 3: CreateAction twice with distinct SourceUri and a shared ActionType, then ListActions(SourceUri=<one>, ActionType=<shared>) — expect 400 ValidationException, Message 'Either SourceUri or ActionType can be given, but not both.'
