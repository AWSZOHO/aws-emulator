Issue-Source: trace-sweep-divergence
Issue-Trace: appconfig-delete-environment-id-length-edge
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appconfig-delete-environment-id-length-edge appconfig-get-deployment-path-id-length-edges appconfig-get-environment-id-length-edge appconfig-hosted-version-list-id-length-edges appconfig-list-deployments-path-id-length-edges appconfig-stop-deployment-identifier-length-edges appconfig-validate-configuration-length-edges update-environment-identifier-length-edges
Issue-Shape-Id: com.amazonaws.appconfig#AmazonAppConfig
Issue-Key: appconfig|GetDeployment|4xx->4xx|$.Message
Issue-Key: appconfig|GetEnvironment|4xx->4xx|$.Message
Issue-Key: appconfig|ListHostedConfigurationVersions|4xx->4xx|$.Message
Issue-Key: appconfig|ListDeployments|4xx->4xx|$.Message
Issue-Key: appconfig|StopDeployment|4xx->4xx|$.Message
Issue-Key: appconfig|ValidateConfiguration|4xx->4xx|$.Message
Issue-Key: appconfig|UpdateEnvironment|4xx->4xx|$.Message
Issue-Related: 20261217T004948Z-appconfig-validation-messages-list-enum-value-sets-in.md
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig
Issue-Commit: f95d25387c5d03292e6ac86f816213a36ca71235

# AppConfig nested-resource 404 names the parent application instead of the missing child

> _Note: this issue was identified against the code base at commit `f95d25387c5d03292e6ac86f816213a36ca71235`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteEnvironment

## Description
Eight net-new root causes, one per operation addressing a resource nested under an application. The HTTP status (404) and the error code (ResourceNotFoundException) agree with AWS; the Message names the wrong resource. AWS reports the MISSING LEAF resource, naming every id on the path, while the emulator short-circuits on the first lookup that fails and reports only the application. Message rule per resource kind (fixed text verbatim, bracketed parts taken from the request and the account under which the emulator is serving):
  Environment: "Environment with Application Id <applicationId> and Environment Id <environmentId> could not be found for account <accountId>."
  Configuration Profile: "Configuration Profile with Application Id <applicationId> and Configuration Profile Id <configurationProfileId> could not be found for account <accountId>."
  Deployment: "Deployment with Application Id <applicationId>, Environment Id <environmentId>, and deploymentNumber <n> could not be found for account <accountId>."
The emulator instead emits "Application with Id <applicationId> could not be found for account <accountId>." in all eight.

Cause 1 of 8: DeleteEnvironment.
AWS: Smithy DeleteEnvironment errors {BadRequestException 400, ResourceNotFoundException 404}; recorded Message follows the Environment rule above.
Emulator: the Application rule.
Why: a caller cannot tell a missing application from a missing environment, so retry/create-if-absent logic keyed on the refusal text creates or re-creates the wrong resource.
Fix: DeleteEnvironment's handler/state lookup — the not-found refusal must be raised for the leaf being addressed and formatted with all path ids, not raised at the first parent miss.
Traces: appconfig-delete-environment-id-length-edge#task#4.

Cause 2 of 8: GetEnvironment. AWS: Environment rule. Emulator: Application rule. Why: as Cause 1, on the read path. Fix: GetEnvironment's handler/state lookup. Traces: appconfig-get-environment-id-length-edge#task#4.

Cause 3 of 8: UpdateEnvironment. AWS: Environment rule. Emulator: Application rule. Why: as Cause 1, on the update path. Fix: UpdateEnvironment's handler/state lookup. Traces: update-environment-identifier-length-edges#task#3.

Cause 4 of 8: GetDeployment. AWS: Deployment rule (names applicationId, environmentId and deploymentNumber). Emulator: Application rule. Why: a poller cannot distinguish "this deployment number does not exist" from "the application is gone". Fix: GetDeployment's handler/state lookup. Traces: appconfig-get-deployment-path-id-length-edges#task#4.

Cause 5 of 8: StopDeployment. AWS: Deployment rule. Emulator: Application rule. Why: as Cause 4, on the stop path. Fix: StopDeployment's handler/state lookup. Traces: appconfig-stop-deployment-identifier-length-edges#task#2 (cluster also covers task#4).

Cause 6 of 8: ListDeployments. AWS: Environment rule (the leaf addressed by the list is the environment). Emulator: Application rule. Why: as Cause 1, on the deployment list. Fix: ListDeployments' handler/state lookup. Traces: appconfig-list-deployments-path-id-length-edges#task#4.

Cause 7 of 8: ListHostedConfigurationVersions. AWS: Configuration Profile rule. Emulator: Application rule. Why: a caller walking versions cannot tell a deleted profile from a deleted application. Fix: ListHostedConfigurationVersions' handler/state lookup. Traces: appconfig-hosted-version-list-id-length-edges#task#2 (cluster also covers task#4).

Cause 8 of 8: ValidateConfiguration. AWS: Configuration Profile rule. Emulator: Application rule. Why: as Cause 7, on the validation path. Fix: ValidateConfiguration's handler/state lookup. Traces: appconfig-validate-configuration-length-edges#task#5.

## Evidence
All eight: expected_status 404 == actual_status 404 and the error code matches; the only diverging key is $.Message.
Cause 1/2/3 (Environment): expected 'Environment with Application Id <appId> and Environment Id <envId> could not be found for account <account>.'; got 'Application with Id <appId> could not be found for account <account>.'
Cause 4/5 (Deployment): expected 'Deployment with Application Id <appId>, Environment Id <envId>, and deploymentNumber <n> could not be found for account <account>.'; got the Application form.
Cause 6 (Environment, via ListDeployments): expected 'Environment with Application Id <appId> and Environment Id <envId> could not be found for account <account>.'; got the Application form.
Cause 7/8 (Configuration Profile): expected 'Configuration Profile with Application Id <appId> and Configuration Profile Id <profileId> could not be found for account <account>.'; got the Application form.
The account id, application/environment/profile ids and deployment number in each recording are request- and state-derived values filling that template, not literal requirements.
Smithy (services/service-com-amazonaws-appconfig-amazonappconfig): every one of these operations models ResourceNotFoundException (httpError 404).

## Steps to Reproduce
1. Call GetEnvironment / DeleteEnvironment / UpdateEnvironment with an ApplicationId that does not exist plus a well-formed EnvironmentId -> the Message names 'Application with Id ...' instead of 'Environment with Application Id ... and Environment Id ...' (Causes 1-3).
2. Call GetDeployment / StopDeployment with a non-existent ApplicationId, an EnvironmentId and DeploymentNumber=1 (Causes 4-5).
3. Call ListDeployments with a non-existent ApplicationId and an EnvironmentId (Cause 6).
4. Call ListHostedConfigurationVersions / ValidateConfiguration with a non-existent ApplicationId and a ConfigurationProfileId (Causes 7-8).
5. Replay the fixtures named under Traces.
