Issue-Source: trace-sweep-divergence
Issue-Trace: appconfig-get-deployment-path-id-length-edges
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appconfig-get-deployment-path-id-length-edges appconfig-list-deployments-path-id-length-edges appconfig-start-deployment-path-id-length-edges start-deployment-dynamic-extension-parameter-value-length appconfig-update-configuration-profile-path-id-length-edges
Issue-Shape-Id: com.amazonaws.appconfig#AmazonAppConfig
Issue-Key: appconfig|StartDeployment|4xx->4xx|$.Message
Issue-Key: appconfig|UpdateConfigurationProfile|4xx->4xx|$.Message
Issue-Related: 20261217T004948Z-appconfig-nested-resource-404-names-the-parent-application.md
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig
Issue-Commit: f95d25387c5d03292e6ac86f816213a36ca71235

# AppConfig emits multiple validation errors in the wrong order

> _Note: this issue was identified against the code base at commit `f95d25387c5d03292e6ac86f816213a36ca71235`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDeployment

## Description
Four net-new root causes, one per operation whose request violates TWO path-label constraints at once. Status (400), error code and the per-error clauses are all correct; the ORDER in which the clauses are concatenated is not. AWS emits "<n> validation errors detected: <clause>; <clause>" with the clauses in a fixed service-side order that is NOT the order the members appear in the URI or in the model — in every recording the deeper/child path member is reported BEFORE the applicationId. The emulator emits them in path/model order, applicationId first. Each clause's fixed text is "Value '<supplied>' at '<memberName>' failed to satisfy constraint: Member must have length less than or equal to <max>", with the value and member name from the request and the max from the model.

Cause 1 of 4: GetDeployment (environmentId before applicationId).
AWS: Smithy GetDeployment binds ApplicationId and EnvironmentId as httpLabels targeting appconfig#Name (@length 1..64); errors {BadRequestException 400, ResourceNotFoundException 404}. Recorded Message orders the environmentId clause first.
Emulator: applicationId clause first.
Why: the refusal body differs from AWS byte-for-byte, so a client asserting on the message (or diffing recorded responses) fails even though the emulator found the same two violations.
Fix: the multi-error assembly in the shared input validator — the clause ordering for the operation's members, not the per-clause text.
Traces: appconfig-get-deployment-path-id-length-edges#task#7.

Cause 2 of 4: ListDeployments (environmentId before applicationId). AWS: as Cause 1. Emulator: applicationId first. Why: as Cause 1, on the deployment list. Fix: same assembly, reached from ListDeployments' validation. Traces: appconfig-list-deployments-path-id-length-edges#task#7.

Cause 3 of 4: StartDeployment (environmentId before applicationId). AWS: as Cause 1. Emulator: applicationId first. Why: as Cause 1, on the deployment write path. Fix: same assembly, reached from StartDeployment's validation. Traces: appconfig-start-deployment-path-id-length-edges#task#7 (cluster also covers start-deployment-dynamic-extension-parameter-value-length task#8 and task#9).

Cause 4 of 4: UpdateConfigurationProfile (configurationProfileId before applicationId). AWS: ApplicationId targets Name (@length 1..64) and ConfigurationProfileId targets a 1..128 member; the recording reports the configurationProfileId clause (max 128) first. Emulator: applicationId (max 64) first. Why: as Cause 1, on the profile update path. Fix: same assembly, reached from UpdateConfigurationProfile's validation. Traces: appconfig-update-configuration-profile-path-id-length-edges#task#7.

## Evidence
All four: expected_status 400 == actual_status 400 and both clauses are present and individually correct; only $.Message diverges, by clause order.
Causes 1-3: expected "2 validation errors detected: Value '<65-char env id>' at 'environmentId' failed to satisfy constraint: Member must have length less than or equal to 64; Value '<65-char app id>' at 'applicationId' failed to satisfy constraint: Member must have length less than or equal to 64"; got the same two clauses with applicationId first.
Cause 4: expected "2 validation errors detected: Value '<129-char profile id>' at 'configurationProfileId' failed to satisfy constraint: Member must have length less than or equal to 128; Value '<65-char app id>' at 'applicationId' failed to satisfy constraint: Member must have length less than or equal to 64"; got the same two clauses with applicationId first.
The repeated-character ids in the recordings are just over-length fillers, not requirements.
Smithy (services/service-com-amazonaws-appconfig-amazonappconfig): GetDeployment/ListDeployments/StartDeployment ApplicationId+EnvironmentId are httpLabel members targeting Name @length 1..64; UpdateConfigurationProfile ConfigurationProfileId is @length 1..128.

## Steps to Reproduce
1. GetDeployment with a 65-character ApplicationId AND a 65-character EnvironmentId -> the Message lists applicationId first; AWS lists environmentId first (Cause 1).
2. Repeat for ListDeployments (Cause 2) and StartDeployment (Cause 3).
3. UpdateConfigurationProfile with a 65-character ApplicationId and a 129-character ConfigurationProfileId (Cause 4).
4. Replay the fixtures named under Traces.
