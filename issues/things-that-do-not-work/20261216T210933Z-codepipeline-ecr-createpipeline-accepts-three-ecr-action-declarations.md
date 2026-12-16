Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codepipeline__ecr.ecr-source-action-with-poll-for-source-changes-rejected codepipeline__ecr.ecr-source-action-without-repository-name-rejected codepipeline__ecr.v1-pipeline-with-ecr-build-and-publish-action-rejected
Issue-Key: codepipeline__ecr.ecr-source-action-with-poll-for-source-changes-rejected|_refusal#26|AssertionError|raise AssertionError(f"CreatePipeline accepted the declaration: {created['pipeline']!r}")
Issue-Key: codepipeline__ecr.ecr-source-action-without-repository-name-rejected|_refusal#25|AssertionError|raise AssertionError(f"CreatePipeline accepted the declaration: {created['pipeline']!r}")
Issue-Key: codepipeline__ecr.v1-pipeline-with-ecr-build-and-publish-action-rejected|_refusal#25|AssertionError|raise AssertionError(f"CreatePipeline accepted the declaration: {created['pipeline']!r}")
Issue-Finder-Service: com.amazonaws.codepipeline#CodePipeline_20150709
Issue-Trace-Services: com.amazonaws.codepipeline#CodePipeline_20150709 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 4994a2068d92ca0f75317aaf1a75d01b67bbb2b3

# codepipeline__ecr: CreatePipeline accepts three ECR action declarations AWS refuses with InvalidActionDeclarationException (unknown PollForSourceChanges, missing RepositoryName, ECRBuildAndPublish in a V1 pipeline)

> _Note: this issue was identified against the code base at commit `4994a2068d92ca0f75317aaf1a75d01b67bbb2b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipeline

## Description
Three declaration rules for the ECR action providers are not applied by CreatePipeline — each malformed declaration is created with HTTP 200 instead of being refused, and the pipeline is then readable through GetPipeline.

Cause 1 of 3 — an ECR source action carrying PollForSourceChanges is accepted.
AWS: the Source/AWS/ECR provider has no PollForSourceChanges configuration key (unlike Source/AWS/S3, which does). Declaring it is refused HTTP 400, code InvalidActionDeclarationException, message "Action configuration for action '<actionName>' contains unknown configuration '<key>'" — fixed text with the action name and the offending configuration key taken from the declaration. Nothing is created: GetPipeline on the name answers PipelineNotFoundException "Account '<accountId>' does not have a pipeline with name '<name>'".
Emulator: CreatePipeline returns HTTP 200 and the declaration is stored with the unknown key intact, even though the S3 source action beside it legitimately carries the same key.
Why: a client gets a pipeline whose ECR source silently ignores a key it believes governs polling.
Fix: the CreatePipeline/UpdatePipeline action-declaration validator — per-provider known-configuration-key check.
Traces: codepipeline__ecr.ecr-source-action-with-poll-for-source-changes-rejected

Cause 2 of 3 — an ECR source action without RepositoryName is accepted.
AWS: RepositoryName is a required configuration property of Source/AWS/ECR. Omitting it is refused HTTP 400 InvalidActionDeclarationException "Action configuration for action '<actionName>' is missing required configuration '<property>'" — fixed text with the action name from the declaration and the property name from the action type's configuration properties. Nothing is created.
Emulator: CreatePipeline returns HTTP 200 and stores an ECR source action with only ImageTag.
Why: the pipeline cannot name a repository to watch, and the client learns this only at run time (if ever).
Fix: the same declaration validator — required-configuration-property check against the action type catalog.
Traces: codepipeline__ecr.ecr-source-action-without-repository-name-rejected

Cause 3 of 3 — ECRBuildAndPublish is accepted in a V1 pipeline.
AWS: the Build/AWS/ECRBuildAndPublish action exists only for V2 pipelines. Declaring it with pipelineType V1 is refused HTTP 400 InvalidActionDeclarationException "ECRBuildAndPublish Action can only be used with V2 pipelines." — entirely fixed text. Nothing is created.
Emulator: CreatePipeline returns HTTP 200 for a pipelineType 'V1' declaration carrying that action.
Why: the client ends up with a V1 pipeline declaring an action the service cannot run.
Fix: the declaration validator's pipelineType-vs-action-type compatibility rule.
Traces: codepipeline__ecr.v1-pipeline-with-ecr-build-and-publish-action-rejected

## Evidence
All three: AssertionError: CreatePipeline accepted the declaration: {...} where the check expected a refusal.
Expected (code, message) pairs:
- ("InvalidActionDeclarationException", "Action configuration for action 'Image' contains unknown configuration 'PollForSourceChanges'") — got HTTP 200 with configuration {'PollForSourceChanges': 'false', 'RepositoryName': ..., 'ImageTag': 'latest'}.
- ("InvalidActionDeclarationException", "Action configuration for action 'Image' is missing required configuration 'RepositoryName'") — got HTTP 200 with configuration {'ImageTag': 'latest'}.
- ("InvalidActionDeclarationException", "ECRBuildAndPublish Action can only be used with V2 pipelines.") — got HTTP 200 for pipelineType 'V1' with a Build/AWS/ECRBuildAndPublish action.
In each case the check then expects GetPipeline to answer PipelineNotFoundException "Account '<accountId>' does not have a pipeline with name '<name>'".

## Steps to Reproduce
1. CreatePipeline with a Source/AWS/ECR action whose configuration is {RepositoryName, ImageTag, PollForSourceChanges: 'false'} — accepted instead of refused.
2. CreatePipeline with a Source/AWS/ECR action whose configuration is {ImageTag: 'latest'} only — accepted instead of refused.
3. CreatePipeline with pipelineType 'V1' and a Build/AWS/ECRBuildAndPublish action — accepted instead of refused.
