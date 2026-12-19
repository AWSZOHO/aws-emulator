Issue-Source: trace-sweep-divergence
Issue-Trace: appconfig-delete-deployment-strategy-id-pattern-edges
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appconfig-delete-deployment-strategy-id-pattern-edges appconfig-update-deployment-strategy-id-pattern
Issue-Shape-Id: com.amazonaws.appconfig#AmazonAppConfig
Issue-Key: appconfig|DeleteDeploymentStrategy|4xx->4xx|$.Message
Issue-Key: appconfig|DeleteDeploymentStrategy|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: appconfig|DeleteDeploymentStrategy|4xx->4xx|status
Issue-Key: appconfig|UpdateDeploymentStrategy|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: appconfig|UpdateDeploymentStrategy|4xx->4xx|status
Issue-Related: 20261217T004948Z-appconfig-validation-messages-list-enum-value-sets-in.md
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig
Issue-Commit: f95d25387c5d03292e6ac86f816213a36ca71235

# AppConfig predefined AppConfig-dot deployment strategies are unknown to delete and update

> _Note: this issue was identified against the code base at commit `f95d25387c5d03292e6ac86f816213a36ca71235`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteDeploymentStrategy

## Description
Two net-new root causes: the emulator does not recognize the predefined deployment-strategy id namespace, so a mutation aimed at one is answered 404 ResourceNotFoundException instead of the 400 BadRequestException AWS raises to say the strategy is predefined and therefore immutable.

Cause 1 of 2: DeleteDeploymentStrategy on a predefined strategy id.
AWS: Smithy appconfig#DeploymentStrategyId has @pattern "^(^[a-z0-9]{4,7}$|^AppConfig\\.[A-Za-z0-9]{9,40}$)$" — the second alternative is the predefined namespace (AppConfig.AllAtOnce, AppConfig.Linear50PercentEvery30Seconds, etc.). DeleteDeploymentStrategy errors {BadRequestException 400, ResourceNotFoundException 404}; the recording refuses a well-formed AppConfig.* id with 400 and Message 'Cannot delete predefined Deployment Strategy <deploymentStrategyId>.' (fixed text 'Cannot delete predefined Deployment Strategy ' + the id from the request + '.').
Emulator: answers 404 ResourceNotFoundException with 'DeploymentStrategy with Id <deploymentStrategyId> could not be found.'
Why: the caller is told the strategy does not exist when AWS's answer is that it exists and is immutable. A client that treats 404 as "safe to create" will try to create a strategy in a namespace it cannot own, and a cleanup routine that deletes-if-present will report a spurious absence instead of a refusal.
Fix: DeleteDeploymentStrategy's handler/state — recognize the AppConfig.* predefined namespace and refuse it with BadRequestException before the lookup falls through to not-found.
Traces: appconfig-delete-deployment-strategy-id-pattern-edges#task#4.

Cause 2 of 2: UpdateDeploymentStrategy on a predefined strategy id.
AWS: as Cause 1; the recording refuses with 400 and Message 'Cannot update predefined Deployment Strategy <deploymentStrategyId>' (note: no trailing period on the update wording, unlike delete).
Emulator: 404 ResourceNotFoundException 'DeploymentStrategy with Id <deploymentStrategyId> could not be found.'
Why: as Cause 1, on the update path — a caller attempting to tune a predefined strategy is told it is missing rather than immutable.
Fix: UpdateDeploymentStrategy's handler/state, same predefined-namespace check.
Traces: appconfig-update-deployment-strategy-id-pattern#task#5.

## Evidence
Cause 1: expected status 400, got 404; $.Message expected 'Cannot delete predefined Deployment Strategy AppConfig.<id>.', got 'DeploymentStrategy with Id AppConfig.<id> could not be found.'; $headers.x-amzn-errortype got 'ResourceNotFoundException' where a shaped 400 error type was expected.
Cause 2: expected status 400, got 404; $.Message expected 'Cannot update predefined Deployment Strategy AppConfig.<id>', got 'DeploymentStrategy with Id AppConfig.<id> could not be found.'; x-amzn-errortype got 'ResourceNotFoundException'.
The AppConfig.* suffixes in the recordings are arbitrary ids satisfying the predefined alternative of the pattern, not literal requirements.
Smithy (services/service-com-amazonaws-appconfig-amazonappconfig): DeploymentStrategyId @pattern ^(^[a-z0-9]{4,7}$|^AppConfig\\.[A-Za-z0-9]{9,40}$)$; DeleteDeploymentStrategy http DELETE /deployementstrategies/{DeploymentStrategyId} code 204, errors {BadRequestException 400, InternalServerException 500, ResourceNotFoundException 404}.

## Steps to Reproduce
1. DeleteDeploymentStrategy with DeploymentStrategyId='AppConfig.<9-40 alphanumerics>' -> 404 'could not be found' instead of 400 'Cannot delete predefined Deployment Strategy ...' (Cause 1).
2. UpdateDeploymentStrategy with the same class of id -> 404 instead of 400 'Cannot update predefined Deployment Strategy ...' (Cause 2).
3. Replay the fixtures named under Traces.
