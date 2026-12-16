Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig__kms.hosted-version-by-a-caller-without-generate-data-key-rejected appconfig__kms.hosted-version-read-by-a-caller-without-decrypt-rejected appconfig__kms.deployment-key-without-generate-data-key-rejected appconfig__kms.hosted-version-key-scoped-to-one-version-arn-rejects-the-next-version appconfig__kms.deployment-key-scoped-to-one-deployment-arn-rejects-the-next-deployment appconfig__kms.hosted-versions-decrypt-under-the-key-each-was-written-with appconfig__kms.deployment-encrypts-under-a-key-other-than-the-profile-key appconfig__kms.hosted-versions-keep-the-key-their-profile-named-when-written
Issue-Key: appconfig__kms.hosted-version-by-a-caller-without-generate-data-key-rejected|_refusal#33|AssertionError|raise AssertionError(f"the write was expected to be refused but returned {got!r}")
Issue-Key: appconfig__kms.hosted-version-read-by-a-caller-without-decrypt-rejected|_refusal#31|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Key: appconfig__kms.deployment-key-without-generate-data-key-rejected|_rejected#33|AssertionError|raise AssertionError(f"StartDeployment was accepted as number {answer.get('DeploymentNumber')!r}")
Issue-Key: appconfig__kms.hosted-version-key-scoped-to-one-version-arn-rejects-the-next-version|_refused#26|AssertionError|raise AssertionError(f"the version was stored as number {made.get('VersionNumber')!r}")
Issue-Key: appconfig__kms.deployment-key-scoped-to-one-deployment-arn-rejects-the-next-deployment|_refusal#32|AssertionError|raise AssertionError(f"the deployment was accepted: number {result.get('DeploymentNumber')!r}")
Issue-Key: appconfig__kms.hosted-versions-decrypt-under-the-key-each-was-written-with|run#29|AssertionError|assert one.get("KmsKeyArn") == key_one, (
Issue-Key: appconfig__kms.deployment-encrypts-under-a-key-other-than-the-profile-key|run#30|AssertionError|assert ver.get("KmsKeyArn") == profile_key, (
Issue-Key: appconfig__kms.hosted-versions-keep-the-key-their-profile-named-when-written|run#19|KeyError|assert (created["KmsKeyIdentifier"], created["KmsKeyArn"]) == (alias, alias_arn), (
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.kms#TrentService
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# appconfig__kms: AppConfig never calls KMS — no key grant is enforced on hosted-version writes, reads or deployments, and KmsKeyArn is never served (2 causes)

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHostedConfigurationVersion, GetHostedConfigurationVersion, StartDeployment

## Description
Two net-new root causes under `### appconfig__kms`.

Cause 1 of 2: no KMS authorization is ever evaluated on the hosted store or on a deployment, so every key-policy denial and every ARN-scoped grant condition is ignored.
AWS: recorded behavior only — AppConfig encrypts a hosted configuration version with a data key it obtains from the named CMK and decrypts it on read, so the caller's/service's KMS authorization decides the call. The recordings show: a CreateHostedConfigurationVersion whose caller has no kms:GenerateDataKey on the profile's key is refused; a GetHostedConfigurationVersion whose caller has no kms:Decrypt is refused; a StartDeployment under a key that denies GenerateDataKey is refused; and a key policy whose condition scopes the grant to ONE hosted-version ARN (or ONE deployment ARN) refuses the NEXT version/deployment under that key.
Emulator: every one of those calls succeeds. The hosted-version write returns 201 with VersionNumber 1/2, the read returns the plaintext bytes (b'{"feature": "enabled"}'), and StartDeployment returns a deployment number. Nothing in the path consults KMS, so neither a policy denial nor an ARN-scoped condition can take effect.
Why: a customer who relies on a CMK key policy (or on grant constraints) to fence off a configuration gets no enforcement at all — unauthorized principals read and write encrypted configuration, and the least-privilege rehearsal a client performs before going to production passes against the emulator and fails against AWS.
Fix: the CreateHostedConfigurationVersion / GetHostedConfigurationVersion / StartDeployment handlers must perform the GenerateDataKey/Decrypt calls (and surface the KMS refusal) rather than treating the key as metadata.
Traces: appconfig__kms.hosted-version-by-a-caller-without-generate-data-key-rejected, appconfig__kms.hosted-version-read-by-a-caller-without-decrypt-rejected, appconfig__kms.deployment-key-without-generate-data-key-rejected, appconfig__kms.hosted-version-key-scoped-to-one-version-arn-rejects-the-next-version, appconfig__kms.deployment-key-scoped-to-one-deployment-arn-rejects-the-next-deployment.

Cause 2 of 2: KmsKeyArn is absent from hosted-version and deployment projections (the same defect the appconfig-service issue reports, reproduced on this service's checks).
AWS: the model binds `HostedConfigurationVersion$KmsKeyArn` (HTTP response header `KmsKeyArn`) and `Deployment$KmsKeyArn`; when the profile or deployment named a key (by id, ARN, or `alias/<name>`) AWS returns the resolved key ARN.
Emulator: the member is absent — one check reads it as None ("version 1 reported key None, not the profile's first key"; "the hosted version reported key None, not the profile's key") and one raises KeyError 'KmsKeyArn' on the created profile projection.
Why: a client cannot discover which key a version or deployment is sealed under, and code that indexes the modeled member crashes.
Fix: the KmsKeyArn projection of the hosted-version and deployment serializers plus the state that resolves a KmsKeyIdentifier to its key ARN.
Traces: appconfig__kms.hosted-versions-decrypt-under-the-key-each-was-written-with, appconfig__kms.deployment-encrypts-under-a-key-other-than-the-profile-key, appconfig__kms.hosted-versions-keep-the-key-their-profile-named-when-written.

## Evidence
Cause 1 — every call AWS refuses was accepted:
  hosted-version-by-a-caller-without-generate-data-key-rejected: "AssertionError: the write was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'VersionNumber': 1, 'ContentType': 'application/json', ...}"
  hosted-version-read-by-a-caller-without-decrypt-rejected: "AssertionError: the call was expected to be refused but returned b'{\"feature\": \"enabled\"}'"
  deployment-key-without-generate-data-key-rejected: "AssertionError: StartDeployment was accepted as number 1"
  hosted-version-key-scoped-to-one-version-arn-rejects-the-next-version: "AssertionError: the version was stored as number 2"
  deployment-key-scoped-to-one-deployment-arn-rejects-the-next-deployment: "AssertionError: the deployment was accepted: number 2"

Cause 2 — the modeled KmsKeyArn is missing:
  "AssertionError: version 1 reported key None, not the profile's first key"
  "AssertionError: the hosted version reported key None, not the profile's key"
  "KeyError: 'KmsKeyArn'" raised on `created["KmsKeyArn"]`

Smithy (services/service-com-amazonaws-appconfig-amazonappconfig): HostedConfigurationVersion$KmsKeyArn is bound to the KmsKeyArn response header; Deployment$KmsKeyArn is a modeled output member; CreateHostedConfigurationVersion errors {BadRequestException 400, ConflictException 409, PayloadTooLargeException 413, ResourceNotFoundException 404, ServiceQuotaExceededException 402}; StartDeployment errors {BadRequestException 400, ConflictException 409, ResourceNotFoundException 404}.

## Steps to Reproduce
1. Create a symmetric CMK whose key policy grants AppConfig/the caller nothing (or denies kms:GenerateDataKey), and a hosted configuration profile naming it.
2. CreateHostedConfigurationVersion on that profile — accepted 201 instead of refused.
3. Grant GenerateDataKey, write a version, then remove kms:Decrypt and GetHostedConfigurationVersion — the plaintext is returned instead of a refusal.
4. Put a key policy condition scoping the grant to one hosted-version ARN (resp. one deployment ARN), then write the NEXT version (resp. start the NEXT deployment) — accepted instead of refused.
5. Read the created profile / hosted version / deployment — KmsKeyArn is absent.
