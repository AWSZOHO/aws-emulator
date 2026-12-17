Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild.create-project-artifacts-without-type-rejected codebuild.update-project-environment-without-type-rejected codebuild.update-project-environment-without-type-rejected-and-omitted-compute-type-reset-to-small codebuild.start-build-s3-logs-bucket-owner-access-outside-enum-rejected codebuild.start-build-unknown-cache-override-type-rejected codebuild.start-build-unknown-compute-type-override-rejected codebuild.start-build-batch-build-timeout-override-bounds-rejected
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild.create-project-artifacts-without-type-rejected|run#15|AssertionError|assert got == ("InvalidInputException", "Artifacts type is required"), (
Issue-Key: codebuild.update-project-environment-without-type-rejected|run#14|AssertionError|assert got == ("InvalidInputException", "Type is required for environment"), (
Issue-Key: codebuild.update-project-environment-without-type-rejected-and-omitted-compute-type-reset-to-small|run#15|AssertionError|assert got == ("InvalidInputException", _NO_TYPE), (
Issue-Key: codebuild.start-build-s3-logs-bucket-owner-access-outside-enum-rejected|run#20|AssertionError|assert got == (
Issue-Key: codebuild.start-build-unknown-cache-override-type-rejected|run#11|AssertionError|assert (code, message) == ("InvalidInputException", "Invalid cache: unknown cache type"), (
Issue-Key: codebuild.start-build-unknown-compute-type-override-rejected|run#7|AssertionError|assert got == ("InvalidInputException", "Invalid compute type provided"), (
Issue-Key: codebuild.start-build-batch-build-timeout-override-bounds-rejected|run#10|AssertionError|assert got == expected, f"a {minutes}-minute build timeout override was refused with {got!r}"
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: ebf7eb769b29483587fbc5c881961ef8144e24b9

# CodeBuild refusal messages diverge from AWS wording on six validation paths (artifacts.type, environment.type, S3-logs bucketOwnerAccess, cacheOverride.type, computeTypeOverride, buildTimeoutInMinutesOverride)

> _Note: this issue was identified against the code base at commit `ebf7eb769b29483587fbc5c881961ef8144e24b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProject

## Description
The HTTP status (400) and the error code (InvalidInputException) are correct on every path below; only the message text diverges, and the message is a requirement. Five causes are the emulator rendering the generic Smithy constraint sentence ("N validation error detected: Value '<v>' at '<member>' failed to satisfy constraint: Member must ...") where AWS words a service-specific sentence; one cause is the inverse — the emulator invents service-specific text where AWS emits the framework rendering. The open issue 20261209T141626Z-codebuild-serves-the-generic-smithy-constraint-message-instead.md owns this family for BatchDeleteBuilds/BatchGetReportGroups/BatchGetReports/DeleteResourcePolicy/ListProjects/ListSharedReportGroups and the open 20261216T233226Z-codebuild-validation-errors-carry-the-wrong-invalidinputexception-message.md owns nine further operations; NEITHER carries the replay keys of the six causes here, so they are net-new and must each be closed.

6 causes.

Cause 1 of 6: CreateProject with an artifacts block that names no type.
AWS: Smithy: CreateProject.artifacts -> ProjectArtifacts, ProjectArtifacts.type @required (enum ArtifactsType); error InvalidInputException httpError 400. Recorded behavior: 400 / InvalidInputException / fixed message "Artifacts type is required" (no variable parts).
Emulator: 400 / InvalidInputException / "1 validation error detected: Value null at 'artifacts.type' failed to satisfy constraint: Member must not be null".
Why: a client matching CodeBuild's documented message, or surfacing it to an operator, gets framework text naming a Smithy member path AWS never emits for this operation.
Fix: CreateProject input validation (artifacts block) — emit the service message rather than letting the generic constraint renderer produce it.
Traces: codebuild.create-project-artifacts-without-type-rejected.

Cause 2 of 6: UpdateProject with an environment that names no type.
AWS: Smithy: ProjectEnvironment.type @required (enum EnvironmentType); error InvalidInputException 400. Recorded behavior: 400 / InvalidInputException / fixed message "Type is required for environment". The same message is AWS's answer whether the environment carries only image, or computeType plus image.
Emulator: 400 / "1 validation error detected: Value null at 'environment.type' failed to satisfy constraint: Member must not be null".
Why: the refusal cannot be recognised by text, and the member path it names is not AWS's.
Fix: UpdateProject input validation (environment block).
Traces: codebuild.update-project-environment-without-type-rejected, codebuild.update-project-environment-without-type-rejected-and-omitted-compute-type-reset-to-small.

Cause 3 of 6: StartBuild with logsConfigOverride.s3Logs.bucketOwnerAccess outside the enum.
AWS: Smithy: S3LogsConfig.bucketOwnerAccess -> BucketOwnerAccess enum (NONE, READ_ONLY, FULL); error InvalidInputException 400. Recorded behavior: 400 / InvalidInputException / fixed message "Invalid logsConfig: BucketOwnerAccess must be NONE, READ_ONLY, or FULL" — identical for every rejected value, including a wrong-case one such as "full" (the rejected value is NOT echoed).
Emulator: 400 / "1 validation error detected: Value 'WRITE' at 'logsConfigOverride.s3Logs.bucketOwnerAccess' failed to satisfy constraint: Member must satisfy enum value set: [FULL, READ_ONLY, NONE]" — framework text, echoing the value and listing the enum in model order.
Fix: StartBuild override validation (logsConfigOverride).
Traces: codebuild.start-build-s3-logs-bucket-owner-access-outside-enum-rejected.

Cause 4 of 6: StartBuild with a cacheOverride whose type is not a cache type.
AWS: Smithy: ProjectCache.type -> CacheType enum (NO_CACHE, S3, LOCAL); error InvalidInputException 400. Recorded behavior: 400 / InvalidInputException / fixed message "Invalid cache: unknown cache type" (the rejected value is not echoed).
Emulator: 400 / "1 validation error detected: Value 'NOCACHE' at 'cacheOverride.type' failed to satisfy constraint: Member must satisfy enum value set: [S3, NO_CACHE, LOCAL]".
Fix: StartBuild override validation (cacheOverride).
Traces: codebuild.start-build-unknown-cache-override-type-rejected.

Cause 5 of 6: StartBuild with a computeTypeOverride outside the enum.
AWS: Smithy: StartBuild.computeTypeOverride -> ComputeType enum; error InvalidInputException 400. Recorded behavior: 400 / InvalidInputException / fixed message "Invalid compute type provided" (no variable parts — the submitted value is not echoed).
Emulator: 400 / "1 validation error detected: Value 'BUILD_GENERAL1_TINY' at 'computeTypeOverride' failed to satisfy constraint: Member must satisfy enum value set: [BUILD_LAMBDA_10GB, BUILD_GENERAL1_SMALL, ...]".
Fix: StartBuild override validation (computeTypeOverride).
Traces: codebuild.start-build-unknown-compute-type-override-rejected.

Cause 6 of 6: StartBuildBatch with a buildTimeoutInMinutesOverride outside the modeled range — the inverse spelling of the same defect.
AWS: Smithy: StartBuildBatch.buildTimeoutInMinutesOverride -> BuildTimeOut @range min 5 max 2160. Here the recording shows AWS answering with the framework constraint rendering: fixed text "1 validation error detected: Value '<n>' at 'buildTimeoutInMinutesOverride' failed to satisfy constraint: Member must have value greater than or equal to 5" for a value under the floor and "... less than or equal to 480" for a value over the batch ceiling, where <n> is the submitted value from the request and 5/480 are the enforced bounds.
Emulator: 400 / InvalidInputException / "Invalid timeout. Should be between 5 minutes and 36 hours" — a service-style sentence AWS does not use here, and one that reports a 36-hour ceiling where the batch override is bounded at 480 minutes.
Why: taken with causes 1-5, the message generator is simply not CodeBuild's: it invents framework text where AWS is service-specific and invents service text where AWS is framework-shaped, so clients and runbooks pinned to either form break.
Fix: StartBuildBatch override validation / the shared CodeBuild error-message renderer.
Traces: codebuild.start-build-batch-build-timeout-override-bounds-rejected.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), service codebuild, 6 mismatched checks. Expected -> actual:
- CreateProject artifacts without type: ('InvalidInputException', 'Artifacts type is required') -> ('InvalidInputException', "1 validation error detected: Value null at 'artifacts.type' failed to satisfy constraint: Member must not be null")
- UpdateProject environment without type: ('InvalidInputException', 'Type is required for environment') -> ('InvalidInputException', "1 validation error detected: Value null at 'environment.type' failed to satisfy constraint: Member must not be null")
- StartBuild s3Logs bucketOwnerAccess 'WRITE': ('InvalidInputException', 'Invalid logsConfig: BucketOwnerAccess must be NONE, READ_ONLY, or FULL') -> "1 validation error detected: Value 'WRITE' at 'logsConfigOverride.s3Logs.bucketOwnerAccess' failed to satisfy constraint: Member must satisfy enum value set: [FULL, READ_ONLY, NONE]"
- StartBuild cacheOverride 'NOCACHE': ('InvalidInputException', 'Invalid cache: unknown cache type') -> "1 validation error detected: Value 'NOCACHE' at 'cacheOverride.type' failed to satisfy constraint: Member must satisfy enum value set: [S3, NO_CACHE, LOCAL]"
- StartBuild computeTypeOverride 'BUILD_GENERAL1_TINY': ('InvalidInputException', 'Invalid compute type provided') -> "1 validation error detected: Value 'BUILD_GENERAL1_TINY' at 'computeTypeOverride' failed to satisfy constraint: Member must satisfy enum value set: [...17 values...]"
- StartBuildBatch buildTimeoutInMinutesOverride 4 / 481 / 2160: "1 validation error detected: Value '4' at 'buildTimeoutInMinutesOverride' failed to satisfy constraint: Member must have value greater than or equal to 5" -> ('InvalidInputException', 'Invalid timeout. Should be between 5 minutes and 36 hours')
Model evidence (smithy_query on services/service-com-amazonaws-codebuild-codebuild-20161006/smithy-model/com-amazonaws-codebuild-codebuild-20161006.json): ProjectArtifacts.type @required, ProjectEnvironment.type @required, StartBuild.computeTypeOverride -> ComputeType enum, StartBuildBatch.buildTimeoutInMinutesOverride -> BuildTimeOut @range 5..2160; every one of these operations models InvalidInputException with httpError 400.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite.
2. CreateProject with source NO_SOURCE, environment complete, and artifacts={} (botocore client with parameter_validation=False); read Error.Message — it is the Smithy sentence, not 'Artifacts type is required'.
3. UpdateProject on an existing project with environment={'image': '<image>'}; the message is the Smithy sentence, not 'Type is required for environment'.
4. StartBuild on a project with logsConfigOverride s3Logs bucketOwnerAccess='WRITE', then cacheOverride={'type':'NOCACHE'}, then computeTypeOverride='BUILD_GENERAL1_TINY'; compare each Error.Message with the AWS text above.
5. StartBuildBatch with buildTimeoutInMinutesOverride=4; the message is service-styled where AWS renders the framework constraint sentence.
