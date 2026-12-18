Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig.deploying-a-customer-key-sealed-version-without-a-key-rejected
Issue-Key: appconfig.deploying-a-customer-key-sealed-version-without-a-key-rejected|_refusal#36|AssertionError|raise AssertionError(f"the call was expected to be refused but answered {answer!r}")
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.appconfigdata#AppConfigData
Issue-Commit: 975dd9ae589cf498a4b7a64d13d722301a5d833e

# appconfig: StartDeployment admits a CMK-sealed hosted configuration version with no KmsKeyIdentifier instead of refusing it with BadRequestException (1 cause)

> _Note: this issue was identified against the code base at commit `975dd9ae589cf498a4b7a64d13d722301a5d833e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDeployment

## Description
One net-new root cause under `### appconfig`. Related but NOT covered by the open issue 20261216T193947Z-appconfig-customer-managed-kms-keys-are-neither-reported.md: that issue's five causes are the missing KmsKeyArn projection and StartDeployment/CreateConfigurationProfile admitting a bogus alias, an asymmetric key, a key denying GenerateDataKey and a key on a non-hosted profile. The KmsKeyArn projection now answers (the check gets past `stored.get('KmsKeyArn') == key_arn`), and the failure has moved to a gate none of those five causes name: a deployment of a sealed version that names NO key at all.

Cause 1 of 1: StartDeployment of a hosted configuration version that is encrypted with a customer managed key is accepted when the request carries no KmsKeyIdentifier.
AWS: Smithy (services/service-com-amazonaws-appconfig-amazonappconfig) — StartDeployment input member `KmsKeyIdentifier` (target KmsKeyIdentifier, @length 1..2048) is optional in the model, and StartDeployment models BadRequestException (400) alongside ConflictException (409), ResourceNotFoundException (404) and InternalServerException (500). Recorded behavior: when the configuration profile carries a KmsKeyIdentifier, so that its hosted versions are sealed under that CMK, a StartDeployment that omits KmsKeyIdentifier is refused 400 BadRequestException with message "KmsKeyIdentifier required when deploying a hosted configuration version that is encrypted with a customer managed key (CMK)" — that whole sentence is AWS's fixed text for this error class, with no variable parts substituted from the request or from state. Nothing is deployed: the environment lists no deployments afterwards. The identical request that DOES name the profile's key is accepted (201) and completes, and a version of a keyless profile deploys with no KmsKeyIdentifier at all.
Emulator: the call is accepted. It answers HTTP 201 with a full Deployment body (DeploymentNumber 1, State COMPLETE, PercentageComplete 100.0, an EventLog of DEPLOYMENT_STARTED/DEPLOYMENT_COMPLETED) for a profile created with KmsKeyIdentifier=<customer key ARN> and a hosted version stored under it, while the request named no key. No BadRequestException is raised and the deployment is left in the environment's deployment list.
Why: a caller that forgot the key identifier believes its sealed configuration deployed successfully. The refusal that would make it supply the CMK never arrives, the deployment is recorded as COMPLETE, and downstream parity (the environment list, the deployment number sequence) diverges from AWS, where the first ACCEPTED deployment is number 1 because the refused one never existed. Encryption intent is silently dropped rather than enforced.
Fix: StartDeployment's validation in the AppConfig control-plane handler — before admitting the deployment, resolve the named configuration version in the hosted store, and when that version/profile is sealed under a customer managed key, refuse the request with 400 BadRequestException unless KmsKeyIdentifier is present. The refused call must leave no deployment in state.
Traces: appconfig.deploying-a-customer-key-sealed-version-without-a-key-rejected.

## Evidence
Expected (AWS): StartDeployment refused with ("BadRequestException", "KmsKeyIdentifier required when deploying a hosted configuration version that is encrypted with a customer managed key (CMK)"), HTTP 400, and ListDeployments for the environment still empty.

Actual (emulator), from the replay:
  AssertionError: the call was expected to be refused but answered {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'ApplicationId': '<app id>', 'EnvironmentId': '<env id>', 'DeploymentStrategyId': '<strategy id>', 'ConfigurationProfileId': '<profile id>', 'DeploymentNumber': 1, 'ConfigurationLocationUri': 'hosted', 'ConfigurationVersion': '1', 'State': 'COMPLETE', 'PercentageComplete': 100.0, 'EventLog': [{'EventType': 'DEPLOYMENT_COMPLETED', ...}, {'EventType': 'DEPLOYMENT_STARTED', ...}], ...}

The ids, names and timestamps in that body are per-run values and are not part of the requirement; the requirement is the 400 status, the BadRequestException code, and the message text quoted above, which is fixed text with no substituted values.

Smithy: StartDeployment POST /applications/{ApplicationId}/environments/{EnvironmentId}/deployments, success code 201, errors {BadRequestException 400, ConflictException 409, ResourceNotFoundException 404, InternalServerException 500}; input KmsKeyIdentifier @length 1..2048; output Deployment$KmsKeyArn / Deployment$KmsKeyIdentifier.

## Steps to Reproduce
1. CreateKey in KMS (symmetric) and note its ARN.
2. CreateApplication, CreateEnvironment, and CreateDeploymentStrategy (DeploymentDurationInMinutes=0, GrowthFactor=100, FinalBakeTimeInMinutes=0, ReplicateTo=NONE).
3. CreateConfigurationProfile with LocationUri='hosted', Type='AWS.Freeform' and KmsKeyIdentifier=<the key ARN>.
4. CreateHostedConfigurationVersion on that profile with Content=b'{"limit":25}'.
5. StartDeployment for that application/environment/profile with ConfigurationVersion='1' and NO KmsKeyIdentifier — the emulator answers 201 with State COMPLETE; AWS refuses 400 BadRequestException "KmsKeyIdentifier required when deploying a hosted configuration version that is encrypted with a customer managed key (CMK)".
6. ListDeployments for the environment — the emulator lists the deployment that should never have been created.
