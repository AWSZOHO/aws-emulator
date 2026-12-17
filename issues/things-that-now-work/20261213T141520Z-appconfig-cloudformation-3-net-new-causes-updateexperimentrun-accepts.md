Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig__cloudformation.deploy-cfn-appconfig-experiment-run-description-and-exposure-in-one-update-rolled-back appconfig__cloudformation.deploy-cfn-appconfig-experiment-run-round-trip-update-then-stop-on-removal appconfig__cloudformation.deploy-cfn-appconfig-hosted-feature-flags-version-with-non-boolean-enabled-rejected
Issue-Key: appconfig__cloudformation.deploy-cfn-appconfig-experiment-run-description-and-exposure-in-one-update-rolled-back|run#15|AssertionError|assert status == "UPDATE_ROLLBACK_COMPLETE", f"two-attribute update ended {status!r}"
Issue-Key: appconfig__cloudformation.deploy-cfn-appconfig-experiment-run-round-trip-update-then-stop-on-removal|run#24|AssertionError|assert run_tags.get("sim2real-run") == names["app"], f"run tags {run_tags!r}"
Issue-Key: appconfig__cloudformation.deploy-cfn-appconfig-hosted-feature-flags-version-with-non-boolean-enabled-rejected|run#17|AssertionError|assert got == want, f"handler reason {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 6531a4c44f16aeeb4df756e3d65b25ad626a6b4d

# appconfig__cloudformation: 3 net-new causes — UpdateExperimentRun accepts a metadata+exposure change AWS refuses, CFN ExperimentRun Tags values are replaced by the application Id, and the AppConfig handler reason drops the SDK Attempt Count suffix

> _Note: this issue was identified against the code base at commit `6531a4c44f16aeeb4df756e3d65b25ad626a6b4d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateExperimentRun

## Description
Three distinct root causes, each grounded in one replayed behavioral check listed by the suite under the `appconfig__cloudformation` heading. None is marked ALREADY FILED or OWNED in the replay report. They are numbered; close ALL THREE before submitting.

=== Cause 1 of 3: UpdateExperimentRun accepts a request that changes metadata and deployment attributes together ===
AWS: UpdateExperimentRun (Smithy: PATCH /applications/{ApplicationIdentifier}/experimentdefinitions/{ExperimentDefinitionIdentifier}/experimentruns/{Run}/update; input members Description @length 0..1024 and ExposurePercentage @range 0.0..100.0; errors BadRequestException httpError 400, ConflictException 409, ResourceNotFoundException 404, InternalServerException 500) refuses one request that changes a run's metadata (Description) and its deployment attributes (ExposurePercentage) at the same time. The refusal is HTTP 400, error code BadRequestException, and its message has the fixed text `1 validation error detected: Value <description> at 'description' failed to satisfy constraint: Cannot update metadata and deployment attributes in the same request` — the fixed parts are `1 validation error detected: Value `, ` at 'description' failed to satisfy constraint: Cannot update metadata and deployment attributes in the same request`, and the only variable part is the Description value submitted in the request (the member name `description` is fixed for this member). Nothing changes on the run. Driven through CloudFormation, the AWS::AppConfig::ExperimentRun resource then goes UPDATE_FAILED with a ResourceStatusReason of the fixed form `Resource handler returned message: "<that message> (Service: AppConfig, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)` and the stack ends UPDATE_ROLLBACK_COMPLETE with the run keeping both of its old values; a later update that changes ExposurePercentage alone succeeds on the same run (recorded behavior for the CloudFormation side).
Emulator: the combined change is accepted. The stack update ends `UPDATE_COMPLETE` instead of `UPDATE_ROLLBACK_COMPLETE`, there is no UPDATE_FAILED row for the run resource at all, and the run takes both the new description and the new exposure.
Why: a client that relies on AWS refusing this request gets the opposite outcome — an IaC update that AWS rolls back lands here, so the emulator's run state (description + exposure) diverges from what the same template produces on AWS, and no negative path can be exercised. Being more permissive than AWS also hides the application bug the refusal exists to surface.
Fix: the UpdateExperimentRun handler's input validation in the appconfig service (reject the request before mutating state when a metadata member and a deployment-attribute member are both present in one call, with BadRequestException/400 and the message above).
Traces: appconfig__cloudformation.deploy-cfn-appconfig-experiment-run-description-and-exposure-in-one-update-rolled-back.

=== Cause 2 of 3: Tags declared on an AWS::AppConfig::ExperimentRun are stored with the value replaced by the application's generated Id ===
AWS: StartExperimentRun carries Tags (Smithy: StartExperimentRun input member Tags, target TagMap @length 0..50), and the AWS::AppConfig::ExperimentRun resource passes the template's Tags property through verbatim, so ListTagsForResource on the run's ARN (arn:<partition>:appconfig:<region>:<account>:application/<appId>/experimentdefinition/<defId>/experimentrun/<run>) answers with exactly the literal key/value pairs the template declared, alongside the stack-level propagated tags (recorded behavior).
Emulator: the tag KEY is right and the stack-level tag is right, but the declared tag's VALUE is not the literal string from the template — it is a 7-character AppConfig resource Id (the shape ^[a-z0-9]{4,7}$, matching the application's generated Id). In the replay the template declared Tags [{Key: 'sim2real-run', Value: <the application's Name>}] and ListTagsForResource answered {'sim2real-run': '<7-char app id>', 'sim2real': '<stack name>'} — the literal value was substituted away.
Why: any client that tags a run with a literal from its template (ownership, cost allocation, a tag-based lookup or an IAM condition on a tag value) reads back a value the template never set, so tag-filtered queries miss the resource and tag-conditioned authorization decides on the wrong value.
Hypothesis: the CloudFormation AWS::AppConfig::ExperimentRun resource handler resolves property string values against the stack's resource names (or substitutes the application's physical id) instead of passing the Tags map through literally — this is the only transformation that explains the Name->Id substitution; the model and the recording state only that the value must be passed through unchanged.
Fix: the CloudFormation AWS::AppConfig::ExperimentRun resource handler's property handling — pass the Tags map to StartExperimentRun/the tag store verbatim and apply name->physical-id resolution only to intrinsic functions (Ref/Fn::GetAtt), never to literal strings.
Traces: appconfig__cloudformation.deploy-cfn-appconfig-experiment-run-round-trip-update-then-stop-on-removal.

=== Cause 3 of 3: the ResourceStatusReason for a refused AppConfig resource drops the `(SDK Attempt Count: <n>)` suffix ===
AWS: when an AWS::AppConfig::HostedConfigurationVersion on a hosted AWS.AppConfig.FeatureFlags profile carries a flag document whose `enabled` value is a string rather than a boolean, CreateHostedConfigurationVersion is refused with BadRequestException, HTTP 400 (Smithy: CreateHostedConfigurationVersion POST /applications/{ApplicationId}/configurationprofiles/{ConfigurationProfileId}/hostedconfigurationversions; errors BadRequestException httpError 400, ...), and CloudFormation records the failure as a ResourceStatusReason of the fixed form `Resource handler returned message: "<sdk exception string>" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)`. The `<sdk exception string>` is the service message followed by the SDK-appended suffix: fixed text `Error invoking extension AppConfig Feature Flags Helper: Invalid 'Content' data` then ` (Service: AppConfig, Status Code: 400, Request ID: <request id>) (SDK Attempt Count: <n>)`, where the service name `AppConfig`, the status `400` and both parenthesised segments are fixed text and only the request id and attempt count are per-call values (recorded behavior; the harness masks those two values, so only the presence of the segment is asserted).
Emulator: the reason parses to message `Error invoking extension AppConfig Feature Flags Helper: Invalid 'Content' data (Service: AppConfig, Status Code: 400, Request ID: <id>)` with HandlerErrorCode `InvalidRequest` — the service message, the service/status/request-id segment and the handler error code are all right, but the trailing ` (SDK Attempt Count: <n>)` segment is absent entirely. The stack does roll back as expected, so only the reason text diverges.
Why: a client, operator or IaC tool that parses ResourceStatusReason as a full AWS SDK exception string does not match the emulator's form, so a reason AWS always renders the same way becomes unparseable and the retry/attempt information AWS reports is lost.
Fix: the CloudFormation resource-handler error-to-ResourceStatusReason rendering (the component that wraps a downstream service refusal into `Resource handler returned message: ...`) — render the downstream error as the complete SDK exception string, including the `(SDK Attempt Count: <n>)` segment, for AppConfig resource handlers. The open issue 20261109T155854Z-cloudformation-fis-2-net-new-causes-the-create.md reports the same suffix loss for AWS::FIS::ExperimentTemplate and 20261109T141116Z-cloudformation-scheduler-... for AWS::Scheduler::Schedule; neither is grounded in this check or covers the AppConfig handler, so this cause is filed separately and may share a fix.
Traces: appconfig__cloudformation.deploy-cfn-appconfig-hosted-feature-flags-version-with-non-boolean-enabled-rejected.

## Evidence
Replay report (simparity-behavioral-aws-v1), 266/272 passed; the four other failures are marked OWNED by open issues and were skipped.

Cause 1 — [mismatch] appconfig__cloudformation.deploy-cfn-appconfig-experiment-run-description-and-exposure-in-one-update-rolled-back:
  assert status == "UPDATE_ROLLBACK_COMPLETE", f"two-attribute update ended {status!r}"
  AssertionError: two-attribute update ended 'UPDATE_COMPLETE'
  The check creates a stack holding an AWS::AppConfig::ExperimentRun (Description 'pilot cohort', ExposurePercentage 5), confirms GetExperimentRun reads {Run, Description: 'pilot cohort', ExposurePercentage: 5.0, Status: 'RUNNING'}, then updates the stack with BOTH Description ('wider cohort') and ExposurePercentage (25) changed.
  Expected: stack UPDATE_ROLLBACK_COMPLETE; the 'Trial' resource's UPDATE_FAILED ResourceStatusReason parsing to message "1 validation error detected: Value wider cohort at 'description' failed to satisfy constraint: Cannot update metadata and deployment attributes in the same request (Service: AppConfig, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" with HandlerErrorCode 'InvalidRequest'; the run still reading its old description and exposure.
  Actual: UPDATE_COMPLETE — no refusal, no UPDATE_FAILED row.

Cause 2 — [mismatch] appconfig__cloudformation.deploy-cfn-appconfig-experiment-run-round-trip-update-then-stop-on-removal:
  assert run_tags.get("sim2real-run") == names["app"], f"run tags {run_tags!r}"
  AssertionError: run tags {'sim2real-run': 'ho65pb1', 'sim2real': 'sim2real-cfnacx-run-3aa6c2ec188b'}
  The template declares on the ExperimentRun resource: "Tags": [{"Key": "sim2real-run", "Value": <the literal application Name string, e.g. 'sim2real-cfnacx-app-...'>}]. appconfig.list_tags_for_resource(ResourceArn=<run arn>) returned that key with a 7-char AppConfig Id as the value ('ho65pb1' in this run — a per-run generated id; the divergence is that the value is an Id at all rather than the literal from the template). The stack-propagated tag 'sim2real' carried its correct value.

Cause 3 — [mismatch] appconfig__cloudformation.deploy-cfn-appconfig-hosted-feature-flags-version-with-non-boolean-enabled-rejected:
  assert got == want, f"handler reason {got!r}, expected {want!r}"
  AssertionError: handler reason ("Error invoking extension AppConfig Feature Flags Helper: Invalid 'Content' data (Service: AppConfig, Status Code: 400, Request ID: <id>)", 'InvalidRequest'),
    expected ("Error invoking extension AppConfig Feature Flags Helper: Invalid 'Content' data (Service: AppConfig, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)", 'InvalidRequest')
  The check parses ResourceStatusReason with ^Resource handler returned message: "(?P<message>.*)" \(RequestToken: [0-9a-f-]+, HandlerErrorCode: (?P<code>[A-Za-z]+)\)$ and masks Request ID and SDK Attempt Count, so the divergence is the ABSENCE of the ` (SDK Attempt Count: <n>)` segment, not its value.

## Steps to Reproduce
Cause 1:
1. create_stack with a template declaring AWS::AppConfig::Application, ::Environment, ::ConfigurationProfile (LocationUri 'hosted', Type 'AWS.AppConfig.FeatureFlags'), ::HostedConfigurationVersion with one flag, ::DeploymentStrategy (duration 0, growth 100, bake 0), ::Deployment, ::ExperimentDefinition on that flag, and ::ExperimentRun with Description 'pilot cohort' and ExposurePercentage 5. Wait for CREATE_COMPLETE.
2. appconfig.get_experiment_run(ApplicationIdentifier=<app id>, ExperimentDefinitionIdentifier=<def id>, Run=<run>) reads Description 'pilot cohort', ExposurePercentage 5.0, Status RUNNING.
3. update_stack with the SAME template except Description 'wider cohort' AND ExposurePercentage 25. Poll DescribeStacks to a terminal status.
4. Observe UPDATE_COMPLETE (AWS: UPDATE_ROLLBACK_COMPLETE with an UPDATE_FAILED row on the run resource whose reason carries the BadRequestException 'Cannot update metadata and deployment attributes in the same request'). Equivalently, call appconfig.update_experiment_run with Description and ExposurePercentage together and observe it is accepted instead of refused with 400 BadRequestException.

Cause 2:
1. create_stack with the same AppConfig estate plus an AWS::AppConfig::ExperimentRun whose Properties include Tags: [{Key: 'sim2real-run', Value: '<a literal string>'}]. Wait for CREATE_COMPLETE.
2. Build the run ARN arn:<partition>:appconfig:<region>:<account>:application/<appId>/experimentdefinition/<defId>/experimentrun/<run> and call appconfig.list_tags_for_resource(ResourceArn=<that arn>).
3. Observe the value under 'sim2real-run' is a 7-char AppConfig Id, not the literal string the template declared.

Cause 3:
1. create_stack with an AWS::AppConfig::Application and a hosted AWS.AppConfig.FeatureFlags ConfigurationProfile holding one valid version; wait for CREATE_COMPLETE.
2. create_stack a second stack with one AWS::AppConfig::HostedConfigurationVersion on that profile whose Content is the flag document with a STRING 'enabled' value (e.g. "yes"). Wait for the terminal status (ROLLBACK_COMPLETE, as expected).
3. Read the CREATE_FAILED event's ResourceStatusReason for that logical resource and parse it as Resource handler returned message: "<message>" (RequestToken: ..., HandlerErrorCode: ...).
4. Observe <message> ends at '... Request ID: <id>)' with no ' (SDK Attempt Count: <n>)' segment.
