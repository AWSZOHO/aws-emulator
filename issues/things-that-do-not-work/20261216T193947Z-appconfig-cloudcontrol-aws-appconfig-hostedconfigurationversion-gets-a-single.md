Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig__cloudcontrol.cloud-control-deployment-of-version-failing-json-schema-rejected appconfig__cloudcontrol.cloud-control-hosted-version-on-pipeline-profile-rejected appconfig__cloudcontrol.cloud-control-update-of-hosted-configuration-version-rejected appconfig__cloudcontrol.cloud-control-delete-removes-hosted-version-from-appconfig
Issue-Key: appconfig__cloudcontrol.cloud-control-deployment-of-version-failing-json-schema-rejected|run#17|AssertionError|assert parts[:2] == [app_id, profile_id] and len(parts) == 3, (
Issue-Key: appconfig__cloudcontrol.cloud-control-hosted-version-on-pipeline-profile-rejected|run#12|IndexError|number = int(control["Identifier"].split("|")[2])
Issue-Key: appconfig__cloudcontrol|UpdateResource|ResourceNotFoundException
Issue-Key: appconfig__cloudcontrol.cloud-control-delete-removes-hosted-version-from-appconfig|_until_listed#16|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.cloudcontrol#CloudApiService
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# appconfig__cloudcontrol: AWS::AppConfig::HostedConfigurationVersion gets a single-part Identifier instead of the app|profile|number composite, the ConfigurationProfile composite id is unresolvable, and a hosted-version delete never settles (3 causes)

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResource, UpdateResource

## Description
Three net-new root causes under `### appconfig__cloudcontrol` (0/4 passing).

Cause 1 of 3: the primary identifier Cloud Control hands back for AWS::AppConfig::HostedConfigurationVersion is not the resource's composite id.
AWS: recorded behavior only — the hosted configuration version's primary identifier is the three-part composite "<ApplicationId>|<ConfigurationProfileId>|<VersionNumber>", which is why the recordings split ProgressEvent.Identifier on '|' and read the version number from element 2.
Emulator: the identifier has one part. One check asserts "the good version identifier has 1 parts, not app|profile|number"; another raises IndexError on `control["Identifier"].split("|")[2]` for the same reason.
Why: a Cloud Control client cannot address the created resource at all — GetResource/DeleteResource for a hosted configuration version take that composite identifier, so the resource is created and then unreachable, and the version number it was given is undiscoverable.
Fix: the AWS::AppConfig::HostedConfigurationVersion resource handler's primary-identifier construction in the Cloud Control resource registry.
Traces: appconfig__cloudcontrol.cloud-control-deployment-of-version-failing-json-schema-rejected, appconfig__cloudcontrol.cloud-control-hosted-version-on-pipeline-profile-rejected.

Cause 2 of 3: UpdateResource for AWS::AppConfig::ConfigurationProfile cannot resolve its own composite identifier.
AWS: recorded behavior only — the configuration profile's primary identifier is "<ApplicationId>|<ConfigurationProfileId>" and an UpdateResource against it resolves the profile (the recording grades the handler's REFUSAL of the update, which presupposes the resource was found).
Emulator: the call fails with ResourceNotFoundException "AWS::AppConfig::ConfigurationProfile Handler returned status FAILED: Resource of type 'AWS::AppConfig::ConfigurationProfile' with identifier '<app>|<profile>' was not found. (HandlerErrorCode: NotFound, RequestToken: <uuid>)" — the handler does not parse the two-part identifier back to an existing profile.
Why: no Cloud Control client can update (or read) an AppConfig configuration profile; every call on an existing profile reports NotFound.
Fix: the AWS::AppConfig::ConfigurationProfile handler's identifier parsing/lookup in the Cloud Control resource registry.
Traces: appconfig__cloudcontrol.cloud-control-update-of-hosted-configuration-version-rejected.

Cause 3 of 3: the Cloud Control delete of a hosted configuration version never reaches a terminal ProgressEvent.
AWS: recorded behavior only — DeleteResource on a hosted configuration version reaches a terminal ProgressEvent, after which AppConfig's own GetHostedConfigurationVersion 404s and a second delete through AppConfig reports the resource gone.
Emulator: the check is killed at the harness's 60 s budget with nothing graded, so no terminal status is ever observed.
Why: a Cloud Control client waiting on the request token hangs forever on an AppConfig hosted-version delete.
Fix: the AWS::AppConfig::HostedConfigurationVersion delete handler / the request-token progress machinery that must drive the ProgressEvent to a terminal status.
Traces: appconfig__cloudcontrol.cloud-control-delete-removes-hosted-version-from-appconfig.

## Evidence
Cause 1:
  "AssertionError: the good version identifier has 1 parts, not app|profile|number" (assert parts[:2] == [app_id, profile_id] and len(parts) == 3)
  "IndexError: list index out of range" at `number = int(control["Identifier"].split("|")[2])`

Cause 2:
  "botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the UpdateResource operation: AWS::AppConfig::ConfigurationProfile Handler returned status FAILED: Resource of type 'AWS::AppConfig::ConfigurationProfile' with identifier '<applicationId>|<profileId>' was not found. (HandlerErrorCode: NotFound, RequestToken: <uuid>)"

Cause 3:
  "Error: Check timed out after 60.0s" with no terminal ProgressEvent observed.

Fixed text vs variables in the Cause 2 message: the handler-failure envelope and "Resource of type '<type>' with identifier '<id>' was not found." are AWS's fixed wording with the type and identifier taken from the request; the RequestToken is a per-run value and is not part of the requirement. The defect is that the resource is reported NotFound at all.

## Steps to Reproduce
1. Through Cloud Control, CreateResource AWS::AppConfig::Application, ::ConfigurationProfile (LocationUri 'hosted') and ::HostedConfigurationVersion.
2. Read the hosted version's ProgressEvent.Identifier — it is a single token, not '<app>|<profile>|<number>' (Cause 1).
3. UpdateResource AWS::AppConfig::ConfigurationProfile with Identifier='<app>|<profile>' — ResourceNotFoundException / HandlerErrorCode NotFound (Cause 2).
4. DeleteResource the hosted configuration version and poll the request token — no terminal ProgressEvent within 60 s (Cause 3).
