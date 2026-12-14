Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: securityagent.create-threat-model-without-inputs-rejected
Issue-Shape-Id: com.amazonaws.securityagent#SecurityAgent
Issue-Key: securityagent.create-threat-model-without-inputs-rejected|run#20|AssertionError|assert got == ("ValidationException", _REFUSAL), f"a model with no inputs was refused with {got!r}"
Issue-Finder-Service: com.amazonaws.securityagent#SecurityAgent
Issue-Trace-Services: com.amazonaws.securityagent#SecurityAgent
Issue-Commit: 370f1f4fa5876032dd691312e3970cab1b5898df

# CreateThreatModel input-less refusal states the wrong rule: message names "assets" instead of assets.sourceCode / assets.integratedRepositories

> _Note: this issue was identified against the code base at commit `370f1f4fa5876032dd691312e3970cab1b5898df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateThreatModel

## Description
Cause 1 of 1: CreateThreatModel refuses a request that configures nothing to analyse with the right error code and status but the wrong message, and the message states a different rule than the service's.

AWS: CreateThreatModel (Smithy: services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json; input members agentSpaceId/title/serviceRole @required, plus optional `scopeDocs` (DocumentList) and `assets` (Assets)). The `Assets` structure has seven members — endpoints, actors, documents, sourceCode, integratedRepositories, trustedCaCertificates, clientCertificates — so "assets" is not one input, it is a bag of several. A request that names none of the inputs the threat-model analysis can actually read is refused with HTTP 400 `ValidationException` whose message is the fixed sentence `At least one of scopeDocs, assets.sourceCode, or assets.integratedRepositories must be provided`. The whole sentence is fixed text: it names the three accepted input paths literally and interpolates nothing from the request or from state (no agentSpaceId, title, count or id appears in it). Recorded behavior confirms that exact code/message pair for this class; the model itself declares no per-operation errors, so the code and status come from the service-wide ValidationException shape.

Emulator: the handler reaches the same refusal branch and answers `ValidationException`, but with the message `At least one of scopeDocs or assets must be provided`. The error code and HTTP status match; only the sentence diverges. It collapses the three distinct accepted input paths into the single word "assets", so it states a rule the service does not have.

Why: a client parsing or matching this refusal gets the wrong guidance about what to retry with. AWS's sentence tells the caller precisely which three request paths satisfy the rule (scopeDocs, assets.sourceCode, assets.integratedRepositories); the emulator's sentence implies any `assets` member — e.g. `assets.endpoints`, `assets.actors`, `assets.documents`, `assets.clientCertificates` — would satisfy it, which is false. SDK callers, retry wrappers and tests that assert on this message text (as this check does) fail against the emulator even though the operation is otherwise correct, and a developer following the emulator's message will send an `assets` payload that AWS still refuses.

Fix: the message constant behind the input-less refusal — `crate::state::threat_model_inputs_violation`, whose returned sentence is passed to `invalid()` in the CreateThreatModel handler. The predicate that decides WHICH inputs count should also be checked against the sentence: the rule the corrected message states (scopeDocs, assets.sourceCode, assets.integratedRepositories) must be the rule the predicate enforces, so a request carrying only `assets.endpoints` or only `assets.documents` must still be refused with that same sentence. UpdateThreatModel, if it shares the same helper, inherits the same text.

Traces: securityagent.create-threat-model-without-inputs-rejected. Handler call site: services/service-com-amazonaws-securityagent-securityagent/src/ops/create_threat_model.rs lines 208-213 (the `threat_model_inputs_violation` branch) and lines 315-321 (`invalid`, which emits the message with no fieldList).

## Evidence
Check securityagent.create-threat-model-without-inputs-rejected, assertion at check_securityagent_create_threat_model_without_inputs_rejected.py:124.

Setup (all succeeded): CreateAgentSpace with an IAM role in awsResources.iamRoles; AddArtifact(artifactType=MD); positive control CreateThreatModel(scopeDocs=[{artifactId}], title, description, serviceRole) returned a threatModelId with scopeDocs echoed back. Then the SAME request with scopeDocs and assets both omitted.

Expected (AWS): error code `ValidationException`, message `At least one of scopeDocs, assets.sourceCode, or assets.integratedRepositories must be provided` (HTTP 400).

Actual (emulator): error code `ValidationException` (correct), message `At least one of scopeDocs or assets must be provided`.

Raw assertion:
  AssertionError: a model with no inputs was refused with ('ValidationException', 'At least one of scopeDocs or assets must be provided')

Diff is message text only: AWS lists three accepted input paths (`scopeDocs`, `assets.sourceCode`, `assets.integratedRepositories`); the emulator lists two tokens (`scopeDocs`, `assets`). No part of either sentence is a per-run value, so this is not a timestamp/id/request-id difference.

## Steps to Reproduce
1. Boot the emulator and point a botocore securityagent client at it.
2. iam.create_role(RoleName=<name>, AssumeRolePolicyDocument=<trust policy for securityagent.amazonaws.com>) -> role_arn.
3. securityagent.create_agent_space(name=<name>, awsResources={"iamRoles": [role_arn]}) -> agentSpaceId.
4. securityagent.add_artifact(agentSpaceId=..., artifactContent=b"# notes", artifactType="MD", fileName="ledger.md") -> artifactId.
5. Positive control: securityagent.create_threat_model(agentSpaceId=..., title=..., description=..., serviceRole=role_arn, scopeDocs=[{"artifactId": artifactId}]) -> succeeds.
6. Now call securityagent.create_threat_model(agentSpaceId=..., title=..., description=..., serviceRole=role_arn) with NO scopeDocs and NO assets.
7. Observe the ClientError: Error.Code is ValidationException (correct) but Error.Message is "At least one of scopeDocs or assets must be provided" instead of "At least one of scopeDocs, assets.sourceCode, or assets.integratedRepositories must be provided".
8. Also check the companion rule: call create_threat_model with assets={"endpoints": [...]} (or assets={"documents": [...]}) and no scopeDocs/sourceCode/integratedRepositories — it must still be refused with the same sentence.
