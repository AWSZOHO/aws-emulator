Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig.deploying-a-customer-key-sealed-version-without-a-key-rejected appconfig.deployment-reports-a-customer-key-only-when-it-names-one appconfig.deployment-with-customer-kms-key-completes-naming-that-key appconfig.hosted-version-keeps-the-key-its-profile-named-at-creation appconfig.hosted-version-list-item-agrees-with-get-under-profile-kms-key appconfig.hosted-version-under-a-missing-kms-alias-rejected-until-the-alias-exists appconfig.hosted-versions-keep-the-kms-key-they-were-stored-under appconfig.deployment-naming-a-key-alias-that-does-not-exist-rejected appconfig.start-deployment-naming-an-asymmetric-key-rejected appconfig.deployment-under-a-key-that-denies-generate-data-key-rejected appconfig.kms-key-on-a-non-hosted-profile-rejected
Issue-Key: appconfig.deploying-a-customer-key-sealed-version-without-a-key-rejected|run#26|AssertionError|assert stored.get("KmsKeyArn") == key_arn, (
Issue-Key: appconfig.deployment-reports-a-customer-key-only-when-it-names-one|run#43|AssertionError|assert sealed.get("KmsKeyArn") == alias_arn, (
Issue-Key: appconfig.deployment-with-customer-kms-key-completes-naming-that-key|run#34|AssertionError|assert keyed.get("KmsKeyArn") == key_arn, (
Issue-Key: appconfig.hosted-version-keeps-the-key-its-profile-named-at-creation|run#18|AssertionError|assert prof.get("KmsKeyArn") == first_arn, (
Issue-Key: appconfig.hosted-version-list-item-agrees-with-get-under-profile-kms-key|run#17|AssertionError|assert read_profile.get("KmsKeyArn") == key_arn, (
Issue-Key: appconfig.hosted-version-under-a-missing-kms-alias-rejected-until-the-alias-exists|run#26|AssertionError|assert (created.get("KmsKeyIdentifier"), created.get("KmsKeyArn")) == (pending_alias, pending_arn), (
Issue-Key: appconfig.hosted-versions-keep-the-kms-key-they-were-stored-under|run#19|AssertionError|assert profile_key() == (alias, alias_arn), f"the alias-keyed profile reads {profile_key()!r}"
Issue-Key: appconfig.deployment-naming-a-key-alias-that-does-not-exist-rejected|_refusal#26|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Key: appconfig.start-deployment-naming-an-asymmetric-key-rejected|_refused#23|AssertionError|raise AssertionError(f"the request should have been refused, it returned {out!r}")
Issue-Key: appconfig.deployment-under-a-key-that-denies-generate-data-key-rejected|_refusal#25|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Key: appconfig.kms-key-on-a-non-hosted-profile-rejected|_rejection#8|AssertionError|raise AssertionError(f"the request was accepted: profile {out.get('Id')!r}")
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.appconfigdata#AppConfigData
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# appconfig: customer-managed KMS keys are neither reported nor validated — KmsKeyArn is never served and StartDeployment/CreateConfigurationProfile accept any key (5 causes)

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDeployment, CreateConfigurationProfile, CreateHostedConfigurationVersion

## Description
Five net-new root causes, all in AppConfig's handling of a customer-managed KMS key (KmsKeyIdentifier/KmsKeyArn). Every one is grounded in a failing behavioral check listed under `### appconfig`.

Cause 1 of 5: KmsKeyArn is never populated anywhere a customer key was named.
AWS: the Smithy model binds `KmsKeyArn` on three output shapes — `ConfigurationProfile$KmsKeyArn` (target Arn, @length 20..2048, @pattern ^arn:...), returned by CreateConfigurationProfile/GetConfigurationProfile; `HostedConfigurationVersion$KmsKeyArn` (bound to the `KmsKeyArn` HTTP response header) returned by CreateHostedConfigurationVersion/GetHostedConfigurationVersion; and `Deployment$KmsKeyArn` returned by StartDeployment/GetDeployment. When the request named a key by id, ARN or `alias/<name>`, AWS echoes back the resolved key ARN in `KmsKeyArn` alongside the request's `KmsKeyIdentifier`.
Emulator: `KmsKeyArn` is absent from all three projections. The checks read `KmsKeyArn` as `None`/missing on the profile ("profile KmsKeyArn reads None, not the first key's ARN"; "GetConfigurationProfile KmsKeyArn does not name the key the profile was created with: present=False"), on hosted versions ("the hosted version reads KmsKeyArn None, not the profile's key"), and on deployments ("GetDeployment KmsKeyArn does not name the key: present=False"; "deployment KmsKeyArn is None, expected the alias ARN"). Where an alias was named, the profile records `KmsKeyIdentifier` as the alias string but `KmsKeyArn` as None.
Why: a client that reads `KmsKeyArn` to discover which CMK a profile/version/deployment is sealed under — audit tooling, key-rotation checks, cross-account policy verification — sees an unencrypted resource and cannot resolve an alias to the key it points at.
Fix: the KmsKeyArn projection in the CreateConfigurationProfile / GetConfigurationProfile / CreateHostedConfigurationVersion / GetHostedConfigurationVersion / ListHostedConfigurationVersions / StartDeployment / GetDeployment serializers, plus the state that resolves a KmsKeyIdentifier (key id, key ARN or alias) to its key ARN at write time.
Traces: appconfig.deploying-a-customer-key-sealed-version-without-a-key-rejected, appconfig.deployment-reports-a-customer-key-only-when-it-names-one, appconfig.deployment-with-customer-kms-key-completes-naming-that-key, appconfig.hosted-version-keeps-the-key-its-profile-named-at-creation, appconfig.hosted-version-list-item-agrees-with-get-under-profile-kms-key, appconfig.hosted-version-under-a-missing-kms-alias-rejected-until-the-alias-exists, appconfig.hosted-versions-keep-the-kms-key-they-were-stored-under.

Cause 2 of 5: StartDeployment accepts a KmsKeyIdentifier naming a KMS alias that does not exist.
AWS: recorded behavior only — the recording shows the call refused when `KmsKeyIdentifier` is `alias/<name>` for an alias that was never created; StartDeployment models BadRequestException (400) and ResourceNotFoundException (404) for exactly this class.
Emulator: returns 201 with a full Deployment (State COMPLETE) and echoes the bogus `KmsKeyIdentifier` back.
Why: a caller that mistypes an alias gets a deployment that appears healthy and encrypted, instead of the refusal that would have it fix the alias.
Fix: StartDeployment's validation — resolve KmsKeyIdentifier against KMS before admitting the deployment.
Traces: appconfig.deployment-naming-a-key-alias-that-does-not-exist-rejected.

Cause 3 of 5: StartDeployment accepts an asymmetric KMS key.
AWS: recorded behavior only — a deployment naming an RSA (asymmetric) key ARN is refused; AppConfig can only use a symmetric encryption key to generate a data key.
Emulator: returns 201 with State COMPLETE and the RSA key ARN as `KmsKeyIdentifier`.
Why: a caller is told their data is sealed under a key that cannot actually seal it; the error AWS raises at deploy time never arrives.
Fix: StartDeployment's validation — reject a key whose spec is not a symmetric encryption key.
Traces: appconfig.start-deployment-naming-an-asymmetric-key-rejected.

Cause 4 of 5: StartDeployment accepts a key whose policy denies kms:GenerateDataKey to AppConfig.
AWS: recorded behavior only — when the named key's policy denies GenerateDataKey the deployment is refused, and only succeeds once the denial is lifted.
Emulator: returns 201, State COMPLETE, naming the denied key.
Why: a key-policy mistake is invisible: the caller believes AppConfig is encrypting under a key it has no grant on.
Fix: StartDeployment's handler must actually call KMS GenerateDataKey (or evaluate the key policy) and surface the refusal.
Traces: appconfig.deployment-under-a-key-that-denies-generate-data-key-rejected.

Cause 5 of 5: CreateConfigurationProfile accepts a KmsKeyIdentifier on a profile whose LocationUri is not `hosted`.
AWS: recorded behavior only — a customer key applies to the AppConfig hosted configuration store, so naming `KmsKeyIdentifier` together with a non-hosted LocationUri is refused (CreateConfigurationProfile models BadRequestException, 400).
Emulator: creates the profile and returns 201 with an Id.
Why: the caller is left believing an externally sourced configuration is encrypted with their CMK when no AppConfig-side encryption can apply to it.
Fix: CreateConfigurationProfile's validation — refuse KmsKeyIdentifier unless LocationUri is `hosted`.
Traces: appconfig.kms-key-on-a-non-hosted-profile-rejected.

## Evidence
Cause 1 — expected `KmsKeyArn` to equal the resolved key ARN; emulator served it as absent/None in every projection:
  "AssertionError: the hosted version reads KmsKeyArn None, not the profile's key"
  "AssertionError: deployment KmsKeyArn is None, expected the alias ARN 'arn:aws:kms:<region>:<account>:alias/<name>'"
  "AssertionError: GetDeployment KmsKeyArn does not name the key: present=False"
  "AssertionError: profile KmsKeyArn reads None, not the first key's ARN"
  "AssertionError: GetConfigurationProfile KmsKeyArn does not name the key the profile was created with: present=False"
  "AssertionError: the profile naming a missing alias recorded identifier/ARN ('alias/<name>', None)"
  "AssertionError: the alias-keyed profile reads ('alias/<name>', None)"

Cause 2 — expected a refusal; emulator answered HTTP 201:
  "AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'DeploymentNumber': 1, ..., 'State': 'COMPLETE', ..., 'KmsKeyIdentifier': 'alias/<alias that does not exist>'}"

Cause 3 — expected a refusal; emulator answered HTTP 201:
  "AssertionError: the request should have been refused, it returned {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'State': 'COMPLETE', ..., 'KmsKeyIdentifier': 'arn:aws:kms:<region>:<account>:key/<rsa key id>'}"

Cause 4 — expected a refusal; emulator answered HTTP 201:
  "AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'State': 'COMPLETE', ..., 'KmsKeyIdentifier': 'arn:aws:kms:<region>:<account>:key/<denied key id>'}"

Cause 5 — expected a refusal; emulator created the profile:
  "AssertionError: the request was accepted: profile '<profile id>'"

Smithy (services/service-com-amazonaws-appconfig-amazonappconfig): ConfigurationProfile$KmsKeyArn, HostedConfigurationVersion$KmsKeyArn (httpHeader KmsKeyArn), Deployment$KmsKeyArn are all modeled outputs; CreateConfigurationProfile errors {BadRequestException 400, ResourceNotFoundException 404}; StartDeployment errors {BadRequestException 400, ConflictException 409, ResourceNotFoundException 404}.

## Steps to Reproduce
1. Create a symmetric KMS key and an alias for it.
2. CreateConfigurationProfile with LocationUri='hosted' and KmsKeyIdentifier=<alias or key ARN>; GetConfigurationProfile — KmsKeyArn is absent (Cause 1).
3. CreateHostedConfigurationVersion on that profile, then GetHostedConfigurationVersion — the KmsKeyArn header is absent (Cause 1).
4. StartDeployment with KmsKeyIdentifier=<key ARN>; GetDeployment — KmsKeyArn is absent (Cause 1).
5. StartDeployment with KmsKeyIdentifier='alias/<never-created alias>' — accepted 201 instead of refused (Cause 2).
6. StartDeployment with KmsKeyIdentifier=<ARN of an RSA/asymmetric key> — accepted 201 (Cause 3).
7. Put a key policy on a symmetric key that denies kms:GenerateDataKey, then StartDeployment naming it — accepted 201 (Cause 4).
8. CreateConfigurationProfile with LocationUri='codepipeline://<name>' (or any non-hosted URI) plus KmsKeyIdentifier — accepted 201 (Cause 5).
