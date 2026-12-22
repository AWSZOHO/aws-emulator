Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig__appconfigdata__secretsmanager.secret-backed-profile-serves-the-deployed-secret-version appconfig__appconfigdata__secretsmanager.deployment-of-a-secret-version-id-never-minted-rejected appconfig__appconfigdata__secretsmanager.json-schema-validator-rejects-a-secret-version-outside-its-enum appconfig__appconfigdata__secretsmanager.secret-location-without-a-retrieval-role-rejected appconfig__appconfigdata__secretsmanager.feature-flags-profile-on-a-secret-location-rejected
Issue-Key: appconfig__appconfigdata__secretsmanager.feature-flags-profile-on-a-secret-location-rejected|_refusal#17|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result.get('Id')!r}")
Issue-Related: 20261216T193947Z-appconfig-version-labels-are-never-resolved-duplicate-labels.md
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.appconfigdata#AppConfigData com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# appconfig__appconfigdata__secretsmanager: GetLatestConfiguration cannot retrieve any secretsmanager://-backed configuration, and a feature-flags profile is admitted on a secret location (2 causes)

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetLatestConfiguration, CreateConfigurationProfile

## Description
Two net-new root causes under `### appconfig__appconfigdata__secretsmanager`. This service scored 0/5.

Cause 1 of 2: the data plane cannot retrieve a Secrets Manager-sourced configuration at all.
AWS: recorded behavior only — once a deployment of a `secretsmanager://` profile is COMPLETE, StartConfigurationSession + GetLatestConfiguration serve the secret's value for the deployed VersionId (the recordings then go on to grade schema validation, a never-minted version id, and a profile with no retrieval role, all of which first require the poll to succeed).
Emulator: every poll is refused 404 ResourceNotFoundException "Configuration version '<VersionId>' of configuration profile '<profileId>' could not be retrieved from secretsmanager://<secret name>: Configuration version '<VersionId>' could not be retrieved from secretsmanager://<secret name>." The fixed text is "Configuration version '", "' of configuration profile '", "' could not be retrieved from "; the version id, profile id and location come from the request and state — and the whole sentence is concatenated onto itself, which AWS never does.
Why: no client can read a secret-backed configuration; the entire external-source data path is dead, and four separate recorded scenarios cannot reach their graded assertions because the first poll already 404s.
Fix: the external-source retrieval the GetLatestConfiguration handler performs for `secretsmanager://` profiles (resolve the secret version through the profile's RetrievalRoleArn and serve its bytes), plus the duplicated message construction.
Traces: appconfig__appconfigdata__secretsmanager.secret-backed-profile-serves-the-deployed-secret-version, appconfig__appconfigdata__secretsmanager.deployment-of-a-secret-version-id-never-minted-rejected, appconfig__appconfigdata__secretsmanager.json-schema-validator-rejects-a-secret-version-outside-its-enum, appconfig__appconfigdata__secretsmanager.secret-location-without-a-retrieval-role-rejected.

Cause 2 of 2: CreateConfigurationProfile admits Type 'AWS.AppConfig.FeatureFlags' on a `secretsmanager://` LocationUri.
AWS: recorded behavior only — a feature-flags profile stores its flag document in the AppConfig hosted store, so declaring Type AWS.AppConfig.FeatureFlags with a non-hosted LocationUri is refused (CreateConfigurationProfile models BadRequestException, 400).
Emulator: returns a created profile instead of refusing.
Why: a caller gets a profile that claims to be a feature-flags profile but whose bytes live somewhere the flags machinery cannot author or validate, so the failure moves to an unrelated later call.
Fix: CreateConfigurationProfile's validation — require LocationUri='hosted' when Type is AWS.AppConfig.FeatureFlags.
Traces: appconfig__appconfigdata__secretsmanager.feature-flags-profile-on-a-secret-location-rejected.

Cause 1 is the same defect reported under `### appconfig__secretsmanager` (secret-backed-profile-serves-the-deployed-secret-version); the checks differ, so both lists must be re-replayed.

## Evidence
Cause 1 — four checks all die on the first poll:
  "botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the GetLatestConfiguration operation: Configuration version '<uuid>' of configuration profile '<profile id>' could not be retrieved from secretsmanager://<secret>: Configuration version '<uuid>' could not be retrieved from secretsmanager://<secret>."

Cause 2:
  "AssertionError: the call was expected to be refused but succeeded: '<profile id>'" from CreateConfigurationProfile(Type='AWS.AppConfig.FeatureFlags', LocationUri='secretsmanager://<secret>').

Smithy (services/service-com-amazonaws-appconfig-amazonappconfig): CreateConfigurationProfile input Type (ConfigurationProfileType, @pattern ^[a-zA-Z0-9\.\-]+$) and LocationUri (required), errors {BadRequestException 400, ResourceNotFoundException 404}.

## Steps to Reproduce
1. Create a secret, an application/environment, and a configuration profile with LocationUri='secretsmanager://<secret>' plus a retrieval role.
2. StartDeployment at the secret's VersionId and wait for COMPLETE.
3. StartConfigurationSession + GetLatestConfiguration — 404 ResourceNotFoundException instead of the secret's value (Cause 1).
4. CreateConfigurationProfile with Type='AWS.AppConfig.FeatureFlags' and LocationUri='secretsmanager://<secret>' — accepted instead of refused 400 BadRequestException (Cause 2).
