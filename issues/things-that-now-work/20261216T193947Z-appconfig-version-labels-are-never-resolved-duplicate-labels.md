Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig.deleting-the-deployed-hosted-version-after-completion appconfig.deployment-by-version-label-serves-the-labelled-version appconfig.deployment-by-unknown-version-label-rejected appconfig.duplicate-hosted-version-label-rejected appconfig.hosted-version-on-non-hosted-profile-rejected appconfig.list-configuration-profiles-unissued-next-token-rejected appconfig.start-experiment-run-before-any-deployment-rejected appconfig.start-experiment-run-deployed-only-to-sibling-environment-rejected appconfig.tag-resource-aws-prefixed-key-rejected appconfig.tag-resource-past-fifty-tags-on-one-application-rejected
Issue-Key: appconfigdata|GetLatestConfiguration|ResourceNotFoundException
Issue-Key: appconfig.deployment-by-version-label-serves-the-labelled-version|run#20|AssertionError|assert started["ConfigurationVersion"] == "1", (
Issue-Key: appconfig.deployment-by-unknown-version-label-rejected|run#20|AssertionError|assert got == expected, f"deploying an unknown label gave {got!r}"
Issue-Key: appconfig.duplicate-hosted-version-label-rejected|_refused#11|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: appconfig.hosted-version-on-non-hosted-profile-rejected|run#16|AssertionError|assert got == want, f"a hosted version on a CodePipeline-backed profile gave {got!r}"
Issue-Key: appconfig.list-configuration-profiles-unissued-next-token-rejected|run#19|AssertionError|assert message == "Bad 'NextToken'.", f"unissued NextToken message was {message!r}"
Issue-Key: appconfig.start-experiment-run-before-any-deployment-rejected|_rejection#14|AssertionError|raise AssertionError(f"expected a refusal, the call was accepted: {outcome!r}")
Issue-Key: appconfig.start-experiment-run-deployed-only-to-sibling-environment-rejected|_denial#20|AssertionError|raise AssertionError(f"the request should have been refused, it returned {reply!r}")
Issue-Key: appconfig.tag-resource-aws-prefixed-key-rejected|run#11|AssertionError|assert got == ("BadRequestException", "Internal error", 400), (
Issue-Key: appconfig.tag-resource-past-fifty-tags-on-one-application-rejected|run#17|AssertionError|assert got == ("BadRequestException", ceiling, 400), (
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.appconfigdata#AppConfigData
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# appconfig: version labels are never resolved, duplicate labels admitted, a delivered version's deletion breaks the data plane, and four refusal messages are emulator-authored (8 causes)

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Resolution note: causes 2 to 8 are fixed here. Cause 1's own recorded cause
> (`appconfigdata|GetLatestConfiguration|ResourceNotFoundException`) no longer fails, but the
> data-plane behaviour it describes is still carried by the open report
> `issues/things-that-do-not-work/20261217T190910Z-appconfig-startconfigurationsession-is-refused-404-after-the-deployed.md`:
> that report asks for the same change — a completed deployment holding its own copy of the
> delivered bytes — on `StartConfigurationSession`, which is where that unit now diverges._

## Operation
StartDeployment, CreateHostedConfigurationVersion, TagResource, ListConfigurationProfiles, StartExperimentRun

## Description
Eight net-new root causes under `### appconfig`, beyond the KMS cluster filed separately and beyond the two checks the report marks OWNED by 20261202T014924Z-appconfig-getdeployment-serves-deployment-state-as-complete-instead.md.

Cause 1 of 8: deleting the hosted version a COMPLETE deployment delivered breaks the data plane.
AWS: recorded behavior only — DeleteHostedConfigurationVersion removes the version from the hosted store (GetHostedConfigurationVersion then 404s and ListHostedConfigurationVersions is empty), yet the environment keeps serving the bytes the completed deployment delivered: a NEW StartConfigurationSession + GetLatestConfiguration still returns the deployed payload with its ContentType, and GetEnvironment stays 'ReadyForDeployment'.
Emulator: the next GetLatestConfiguration is refused 404 ResourceNotFoundException "Configuration version '<n>' of configuration profile '<profileId>' is not held in the AppConfig hosted configuration store." — fixed text "Configuration version '", "' of configuration profile '", "' is not held in the AppConfig hosted configuration store." with the version number and profile id taken from state.
Why: a routine cleanup of an old hosted version takes the live configuration offline for every client of that environment; AppConfig's contract is that a deployment is delivered, not referenced.
Fix: the data plane's configuration resolution/state — a completed deployment must hold its own copy of the delivered bytes rather than re-reading the hosted store at poll time.
Traces: appconfig.deleting-the-deployed-hosted-version-after-completion.

Cause 2 of 8: StartDeployment never resolves a VersionLabel — it treats ConfigurationVersion as a version number only.
AWS: `StartDeploymentRequest$ConfigurationVersion` accepts either the hosted version NUMBER or that version's `VersionLabel`; when a label is given the Deployment records the resolved number in `ConfigurationVersion` and the label in the modeled `Deployment$VersionLabel` member. An unknown label is refused 404 ResourceNotFoundException with the message "Could not find configuration <configuration-profile Name> with version label <label>" — fixed text "Could not find configuration " / " with version label ", variables: the profile's Name from state and the label from the request.
Emulator: a deployment by label records `ConfigurationVersion` as the label string itself ('release-blue' instead of '1'), and an unknown label is refused with "Could not find configuration <name> with version number <label>" — the wrong clause ("version number" where AWS says "version label"), showing the handler only ever looks up numbers.
Why: a caller that deploys by label cannot tell which version was deployed; ListDeployments/GetDeployment report a non-numeric ConfigurationVersion, and the refusal misdirects debugging at the version number.
Fix: StartDeployment's handler and validation — resolve a VersionLabel to its hosted version number, populate Deployment$VersionLabel, and word the unknown-label refusal with "version label".
Traces: appconfig.deployment-by-version-label-serves-the-labelled-version, appconfig.deployment-by-unknown-version-label-rejected.

Cause 3 of 8: CreateHostedConfigurationVersion admits a VersionLabel already used by another version of the same profile.
AWS: recorded behavior only — a second CreateHostedConfigurationVersion carrying a VersionLabel another version of that profile already holds is refused (the profile keeps its original label mapping; the model offers ConflictException 409 / BadRequestException 400 for this class).
Emulator: answers 201 and stores version 2 with the duplicate label, so one label resolves to two versions.
Why: labels stop being a stable handle — a deploy-by-label call becomes ambiguous.
Fix: CreateHostedConfigurationVersion's validation — enforce VersionLabel uniqueness within a configuration profile.
Traces: appconfig.duplicate-hosted-version-label-rejected.

Cause 4 of 8: the non-hosted-profile refusal of CreateHostedConfigurationVersion is emulator-worded.
AWS: 400 BadRequestException "Invalid location URI (must be 'hosted'): <LocationUri>" — fixed text "Invalid location URI (must be 'hosted'): ", variable: the profile's LocationUri from state.
Emulator: same code and status, but the message "Configuration profile <profileId> has LocationUri <uri>, not hosted, so it does not use the AppConfig hosted configuration store."
Why: clients and log scrapers that match AWS's wording (or its 'Invalid location URI' prefix) do not recognise the refusal.
Fix: CreateHostedConfigurationVersion's validation message.
Traces: appconfig.hosted-version-on-non-hosted-profile-rejected.

Cause 5 of 8: the unissued-NextToken refusal of ListConfigurationProfiles is emulator-worded.
AWS: the message is the fixed sentence "Bad 'NextToken'." with NO variable part — the rejected token is not echoed.
Emulator: "Invalid nextToken parameter <the token>." — wrong wording and it echoes the token back.
Why: callers keyed on AWS's wording mis-handle an invalid page token; echoing an opaque token into the message is also not AWS behavior.
Fix: the pagination-token validation shared by the ListConfigurationProfiles handler.
Traces: appconfig.list-configuration-profiles-unissued-next-token-rejected.

Cause 6 of 8: StartExperimentRun starts a run for a profile that has no deployment in the experiment's environment.
AWS: recorded behavior only — StartExperimentRun is refused when the experiment definition's configuration profile has never been deployed to the definition's environment, including the case where it was deployed only to a SIBLING environment of the same application (modeled errors include BadRequestException 400 and ConflictException 409).
Emulator: answers 201 with Run 1, Status 'RUNNING', ExposurePercentage 0.0 and a full ExperimentDefinitionSnapshot in both cases.
Why: an experiment is reported RUNNING against a flag configuration no client in that environment can receive, so the caller believes traffic is being split when nothing is.
Fix: StartExperimentRun's validation — require a deployment of the definition's ConfigurationProfileId into the definition's EnvironmentId before admitting a run.
Traces: appconfig.start-experiment-run-before-any-deployment-rejected, appconfig.start-experiment-run-deployed-only-to-sibling-environment-rejected.

Cause 7 of 8: the reserved-'aws:'-tag-key refusal of TagResource is emulator-worded.
AWS: 400 BadRequestException whose message is the fixed text "Internal error" — no variable part, and in particular the offending key is NOT named. (A key that merely contains 'aws:' past its first character, e.g. "team-aws:owner", is accepted.)
Emulator: 400 BadRequestException with the message 'Tag key "aws:owner" starts with "aws:", which Amazon Web Services reserves for its own tags.'
Why: a client matching AWS's response text does not recognise the refusal class, and the emulator's message leaks a request value AWS does not echo.
Fix: TagResource's tag-key validation message.
Traces: appconfig.tag-resource-aws-prefixed-key-rejected.

Cause 8 of 8: the 50-tag ceiling refusal of TagResource is emulator-worded.
AWS: 400 BadRequestException "The resultant tag set must not have more than 50 user tags." — fixed text, the only variable being the limit itself (50, matching `TagMap` @length max 50 in the model); the resource ARN and the resulting count are NOT named.
Emulator: 400 BadRequestException "A resource keeps at most 50 tags; tagging <resource ARN> with these keys would give it 51."
Why: same as cause 7 — the wording does not match, and the message carries request/state values AWS never puts in it.
Fix: TagResource's tag-count validation message.
Traces: appconfig.tag-resource-past-fifty-tags-on-one-application-rejected.

## Evidence
Cause 1: "botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the GetLatestConfiguration operation: Configuration version '1' of configuration profile '<profile id>' is not held in the AppConfig hosted configuration store." — expected the deployed bytes and ContentType 'application/json' to still be served to a NEW session.

Cause 2: "AssertionError: a deployment by label 'release-blue' recorded ConfigurationVersion 'release-blue', expected the labelled version '1'"; and "AssertionError: deploying an unknown label gave ('ResourceNotFoundException', 'Could not find configuration <profile name> with version number timetable-autumn', 404)" where the expectation was ('ResourceNotFoundException', "Could not find configuration <profile name> with version label timetable-autumn", 404).

Cause 3: "AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 201, ...'versionlabel': 'release-north'...}, 'VersionNumber': 2, 'VersionLabel': 'release-north', ...}".

Cause 4: "AssertionError: a hosted version on a CodePipeline-backed profile gave ('BadRequestException', 'Configuration profile <id> has LocationUri codepipeline://<name>, not hosted, so it does not use the AppConfig hosted configuration store.', 400)" — expected ('BadRequestException', "Invalid location URI (must be 'hosted'): <LocationUri>", 400).

Cause 5: "AssertionError: unissued NextToken message was 'Invalid nextToken parameter <token>.'" — expected "Bad 'NextToken'.".

Cause 6: "AssertionError: expected a refusal, the call was accepted: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'Run': 1, 'Status': 'RUNNING', 'ExposurePercentage': 0.0, ...}" (no deployment at all), and "AssertionError: the request should have been refused, it returned {... 'Status': 'RUNNING' ...}" (deployed only to a sibling environment).

Cause 7: "AssertionError: a key starting 'aws:' gave ('BadRequestException', 'Tag key \"aws:owner\" starts with \"aws:\", which Amazon Web Services reserves for its own tags.', 400)" — expected ('BadRequestException', 'Internal error', 400).

Cause 8: "AssertionError: a 51st tag key gave ('BadRequestException', 'A resource keeps at most 50 tags; tagging arn:aws:appconfig:<region>:<account>:application/<id> with these keys would give it 51.', 400)" — expected ('BadRequestException', 'The resultant tag set must not have more than 50 user tags.', 400).

Smithy: StartDeployment input ConfigurationVersion (Version, @length 1..1024) and output Deployment$VersionLabel (@pattern [^0-9]); CreateHostedConfigurationVersion input/output VersionLabel; TagResource Tags TagMap @length 0..50, errors {BadRequestException 400, ResourceNotFoundException 404}; ListConfigurationProfiles NextToken @length 1..2048.

## Steps to Reproduce
Cause 1: create application/environment/hosted profile, CreateHostedConfigurationVersion, StartDeployment with an instant strategy, wait for COMPLETE, DeleteHostedConfigurationVersion(version 1), then StartConfigurationSession + GetLatestConfiguration — 404 instead of the deployed bytes.
Cause 2: CreateHostedConfigurationVersion with VersionLabel='release-blue'; StartDeployment ConfigurationVersion='release-blue' — ConfigurationVersion comes back as 'release-blue'. Then StartDeployment ConfigurationVersion='<unknown label>' — message says 'with version number'.
Cause 3: CreateHostedConfigurationVersion twice on one profile with the same VersionLabel — the second is accepted as version 2.
Cause 4: CreateConfigurationProfile with LocationUri='codepipeline://<name>', then CreateHostedConfigurationVersion on it — refusal message diverges.
Cause 5: ListConfigurationProfiles with a NextToken the service never issued — message diverges.
Cause 6: CreateExperimentDefinition for a profile/environment pair with no deployment (or deployed only to a sibling environment) and call StartExperimentRun — accepted 201.
Cause 7: TagResource on an application ARN with Tags={'aws:owner': 'platform'} — message diverges.
Cause 8: tag an application up to 50 tags, then TagResource with a 51st — message diverges.
