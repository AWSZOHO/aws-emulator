Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild.create-project-short-sha256-digest-image-rejected codebuild.on-demand-project-attribute-based-compute-rejected codebuild.secondary-artifact-without-artifact-identifier-rejected-on-create-and-update codebuild.describe-test-cases-filter-naming-two-statuses-rejected codebuild.start-build-idempotency-token-over-64-characters-rejected
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild.create-project-short-sha256-digest-image-rejected|_refusal#18|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: codebuild.on-demand-project-attribute-based-compute-rejected|_error#11|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: codebuild.secondary-artifact-without-artifact-identifier-rejected-on-create-and-update|_refused#21|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {answer!r}")
Issue-Key: codebuild.describe-test-cases-filter-naming-two-statuses-rejected|_refusal#17|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Key: codebuild.start-build-idempotency-token-over-64-characters-rejected|_refusal#13|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {got!r}")
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: ebf7eb769b29483587fbc5c881961ef8144e24b9

# CodeBuild accepts five requests AWS refuses: short sha256 image digest, ATTRIBUTE_BASED_COMPUTE on an on-demand project, secondary artifacts with no artifactIdentifier, a two-status test-case filter, and an over-length idempotency token

> _Note: this issue was identified against the code base at commit `ebf7eb769b29483587fbc5c881961ef8144e24b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProject

## Description
Each cause below is a semantic precondition AWS checks and the emulator does not: the call is answered 200 and the invalid state is persisted (or an invalid read is served) instead of being refused with InvalidInputException 400. The fixed issue 20261209T141626Z-codebuild-input-validation-stops-at-smithy-constraints-and.md claimed this family for other members, and the open 20261216T233226Z-codebuild-accepts-invalid-input-and-misreports-resulting-state.md names it generally; neither carries the replay keys of these five causes, so they are net-new.

5 causes.

Cause 1 of 5: CreateProject with an environment image whose sha256 digest is short.
AWS: Smithy: ProjectEnvironment.image -> NonEmptyString @required (the model states no digest rule), errors InvalidInputException 400. Recorded behavior: 400 / InvalidInputException / fixed message "Invalid characters found in the image name. Only alphanumeric characters, hyphens, underscores, colons, periods, forward slashes, the at symbols and number signs are supported" — the whole text is fixed; no part of the request is echoed. The request that triggers it is <repo>@sha256:<63 hex digits> (one digit short of the 64 a digest must have).
Emulator: 200 with a project whose environment.image is the malformed digest reference, and BatchGetProjects then returns it.
Why: a client that relies on CodeBuild rejecting an unpullable image reference at create time instead gets a project that only fails later, at build time, with a different diagnosis.
Fix: CreateProject environment validation (image reference check).
Traces: codebuild.create-project-short-sha256-digest-image-rejected.

Cause 2 of 5: CreateProject/UpdateProject with computeType ATTRIBUTE_BASED_COMPUTE on an on-demand (non-fleet) project environment.
AWS: Smithy: ProjectEnvironment.computeType -> ComputeType enum (ATTRIBUTE_BASED_COMPUTE is a member) and computeConfiguration is documented as required only with it; the restriction to reserved-capacity fleets is recorded behavior. Recorded behavior: 400 / InvalidInputException / fixed message "ATTRIBUTE_BASED_COMPUTE compute type is not available for on-demand project environment"; with a computeConfiguration present, "Compute configuration is not available for on-demand project environment". Both texts are fixed, with no variable parts, and AWS answers them on CreateProject and on UpdateProject alike.
Emulator: 200, creating a project whose environment.computeType reads back ATTRIBUTE_BASED_COMPUTE with no fleet.
Fix: CreateProject/UpdateProject environment validation (compute-type/fleet consistency).
Traces: codebuild.on-demand-project-attribute-based-compute-rejected.

Cause 3 of 5: CreateProject/UpdateProject with a secondaryArtifacts entry that carries no artifactIdentifier.
AWS: Smithy: CreateProject.secondaryArtifacts -> ProjectArtifactsList (@length 0..12) of ProjectArtifacts, whose artifactIdentifier member is optional in the model; its necessity for SECONDARY artifacts is recorded behavior. Recorded: 400 / InvalidInputException / fixed message "Invalid input: artifactIdentifier is required for secondary artifacts", on create and on update, and the refused create leaves no project (BatchGetProjects reports the name in projectsNotFound).
Emulator: 200; the project is created with secondaryArtifacts=[{type: S3, ...}] and no artifactIdentifier, so a build can never address that artifact.
Fix: CreateProject/UpdateProject secondary-artifact validation.
Traces: codebuild.secondary-artifact-without-artifact-identifier-rejected-on-create-and-update.

Cause 4 of 5: DescribeTestCases with a filter.status naming two statuses.
AWS: Smithy: DescribeTestCases.filter -> TestCaseFilter; TestCaseFilter.status is documented as holding ONE status (SUCCEEDED, FAILED, ERROR, SKIPPED, UNKNOWN), error InvalidInputException 400. Recorded: 400 / InvalidInputException / message "Invalid test case filter status type: <value>" — fixed text "Invalid test case filter status type: " plus the rejected status string taken verbatim from the request (e.g. a comma-joined pair).
Emulator: 200 with {'testCases': []}, so the caller reads an empty result set as "no matching cases" rather than a rejected filter.
Fix: DescribeTestCases filter validation.
Traces: codebuild.describe-test-cases-filter-naming-two-statuses-rejected.

Cause 5 of 5: StartBuild with an idempotencyToken longer than 64 characters.
AWS: Smithy: StartBuild.idempotencyToken -> String (the model states no length bound); the 64-character ceiling is recorded behavior. Recorded: 400 / InvalidInputException / fixed message "Max idempotency token length is 64" (the limit 64 is the enforced bound, not a per-run value), and no build is started — ListBuildsForProject stays empty.
Emulator: 200, a build is started and listed on the project, so the refusal and the "no build started" invariant are both lost.
Fix: StartBuild input validation (idempotencyToken length).
Traces: codebuild.start-build-idempotency-token-over-64-characters-rejected (the same defect is observed under the codebuild__s3 heading as codebuild__s3.codebuild-start-build-idempotency-token-over-64-characters-rejected, filed with that service's issue).

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), service codebuild, 5 mismatched checks, each reporting a 200 where a 400 was recorded:
- create-project-short-sha256-digest-image-rejected: "expected a refusal, but the call succeeded" with project.environment.image = 'sim2real/cbimg@sha256:<63 hex>' and HTTPStatusCode 200.
- on-demand-project-attribute-based-compute-rejected: "expected a refusal, but the call succeeded" with environment.computeType 'ATTRIBUTE_BASED_COMPUTE' and no fleet; expected ('InvalidInputException', 'ATTRIBUTE_BASED_COMPUTE compute type is not available for on-demand project environment').
- secondary-artifact-without-artifact-identifier-rejected-on-create-and-update: "expected a refusal, the call succeeded" with secondaryArtifacts [{'type': 'S3', 'location': ..., 'namespaceType': 'NONE', 'name': 'side-output', 'packaging': 'ZIP', 'encryptionDisabled': True}] and no artifactIdentifier; expected ('InvalidInputException', 'Invalid input: artifactIdentifier is required for secondary artifacts').
- describe-test-cases-filter-naming-two-statuses-rejected: "the call was expected to be refused but returned {'testCases': [], ... 'HTTPStatusCode': 200}"; expected ('InvalidInputException', 'Invalid test case filter status type: FAILED,SKIPPED').
- start-build-idempotency-token-over-64-characters-rejected: "the call was expected to be refused but succeeded" with a started build (currentPhase QUEUED); expected ('InvalidInputException', 'Max idempotency token length is 64').
Model evidence: ProjectEnvironment.image is @required NonEmptyString; ProjectEnvironment.computeType -> ComputeType enum including ATTRIBUTE_BASED_COMPUTE with computeConfiguration documented as only required for it; CreateProject.secondaryArtifacts -> ProjectArtifactsList @length 0..12; TestCaseFilter.status documented as a single status; StartBuild.idempotencyToken is an unconstrained String, so the 64-character bound is service behavior the emulator must carry.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateProject with environment.image '<repo>@sha256:' + 63 hex digits — it is accepted; AWS answers InvalidInputException with the image-charset message.
3. CreateProject with environment.computeType='ATTRIBUTE_BASED_COMPUTE' and no fleet, then UpdateProject an existing project the same way — both are accepted.
4. CreateProject with secondaryArtifacts=[{'type':'S3','location':<bucket>,'name':'side-output','packaging':'ZIP'}] (no artifactIdentifier) — accepted; repeat on UpdateProject.
5. Run a build that produces a test report, then DescribeTestCases(reportArn=<arn>, filter={'status':'FAILED,SKIPPED'}) — answered 200 with testCases [].
6. StartBuild with a 65-character idempotencyToken — accepted and a build is listed for the project.
