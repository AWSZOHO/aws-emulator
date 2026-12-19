Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild.project-environment-without-compute-type-defaults-to-small
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild|CreateProject|InvalidInputException
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: ebf7eb769b29483587fbc5c881961ef8144e24b9

# CreateProject refuses a project environment that omits computeType instead of defaulting it to BUILD_GENERAL1_SMALL

> _Note: this issue was identified against the code base at commit `ebf7eb769b29483587fbc5c881961ef8144e24b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProject

## Description
REOPENS 20261209T141626Z-codebuild-input-validation-stops-at-smithy-constraints-and.md: its fix left the call refused. That issue asked for AWS's semantic checks to be added on top of the Smithy constraints; the resulting validator now enforces the modeled @required on ProjectEnvironment.computeType, and a CreateProject that AWS accepts is answered with InvalidInputException instead.

1 cause.

Cause 1 of 1: CreateProject whose environment carries type and image but no computeType.
AWS: Smithy models ProjectEnvironment.computeType as @required (enum ComputeType), but the recorded behavior shows AWS ACCEPTING the request — recorded behavior only: the call answers 200 and the created project reads back environment.computeType = BUILD_GENERAL1_SMALL, the documented default for an on-demand environment, and a build started on that project inherits it. No error is returned, so there is no AWS status, code or message for this request at all.
Emulator: HTTP 400 / InvalidInputException / "1 validation error detected: Value null at 'environment.computeType' failed to satisfy constraint: Member must not be null" — the generic Smithy constraint sentence, raised before the service's defaulting step. The project is not created.
Why: every client and IaC renderer that omits computeType and relies on CodeBuild's default (the console and CDK both emit environments without it in minimal configurations) cannot create a project at all; the failure is a hard 400 at create time, not a later behavioral difference.
Fix: CreateProject input validation / the ProjectEnvironment defaulting step — apply the BUILD_GENERAL1_SMALL default for an omitted computeType before the required-member check, and keep the refusal only for values outside the enum.
Traces: codebuild.project-environment-without-compute-type-defaults-to-small.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1), service codebuild, check codebuild.project-environment-without-compute-type-defaults-to-small ended [error]:
  botocore.errorfactory.InvalidInputException: An error occurred (InvalidInputException) when calling the CreateProject operation: 1 validation error detected: Value null at 'environment.computeType' failed to satisfy constraint: Member must not be null
The check creates a project with environment={'type': 'LINUX_CONTAINER', 'image': 'aws/codebuild/amazonlinux2-x86_64-standard:5.0'} and asserts the read-back computeType is BUILD_GENERAL1_SMALL (its _DEFAULT_COMPUTE), then that a second project with BUILD_GENERAL1_MEDIUM keeps that value and that BUILD_GENERAL1_TINY is refused — i.e. the recording has the omission accepted and only out-of-enum values refused. The emulator never reaches the first assertion.
Model evidence: smithy_query shape ProjectEnvironment — computeType {target: ComputeType, required: true, type: enum}; the @required marking is what the emulator is enforcing, and the recording shows AWS does not enforce it on the wire for this operation.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. codebuild.create_project(name=<n>, source={'type':'NO_SOURCE','buildspec':<spec>}, artifacts={'type':'NO_ARTIFACTS'}, environment={'type':'LINUX_CONTAINER','image':'aws/codebuild/amazonlinux2-x86_64-standard:5.0'}, serviceRole=<role arn>) using a client with parameter_validation=False.
3. Observe HTTP 400 InvalidInputException naming 'environment.computeType'; AWS answers 200 and BatchGetProjects reports environment.computeType = BUILD_GENERAL1_SMALL.
4. Re-replay codebuild.project-environment-without-compute-type-defaults-to-small to confirm.
