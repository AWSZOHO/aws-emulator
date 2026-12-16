Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__quicksight.deploy-custom-permissions-capability-outside-allow-deny-rejected cloudformation__quicksight.deploy-custom-permissions-profile-read-back-then-update-and-stack-delete cloudformation__quicksight.deploy-quicksight-action-connector-s3-iam-round-trip-then-stack-delete cloudformation__quicksight.deploy-quicksight-approval-policy-read-back-then-update-and-stack-delete cloudformation__quicksight.deploy-quicksight-folder-and-subfolder-round-trip-then-child-and-stack-delete cloudformation__quicksight.deploy-quicksight-subfolder-under-unknown-parent-rejected cloudformation__quicksight.deploy-quicksight-limits-profile-round-trip-then-stack-delete cloudformation__quicksight.deploy-quicksight-limits-profile-storage-in-hours-rejected cloudformation__quicksight.deploy-quicksight-topicv2-read-back-then-update-and-stack-delete cloudformation__quicksight.deploy-quicksight-vpc-connection-places-enis-in-stack-subnets-then-stack-delete cloudformation__quicksight.deploy-dashboard-definition-update-publishes-new-version cloudformation__quicksight.deploy-dashboard-id-outside-pattern-rejected cloudformation__quicksight.deploy-quicksight-template-definition-round-trip-then-stack-delete cloudformation__quicksight.deploy-quicksight-refresh-schedule-round-trip-update-then-stack-delete cloudformation__quicksight.deploy-quicksight-theme-palette-below-eight-colors-rejected cloudformation__quicksight.deploy-quicksight-theme-round-trip-versions-on-update-then-stack-delete cloudformation__quicksight.deploy-quicksight-direct-query-dataset-round-trip-then-stack-delete
Issue-Key: cloudformation__quicksight|CreateStack|ValidationError
Issue-Key: cloudformation__quicksight|ListDashboards|NotImplemented
Issue-Key: cloudformation__quicksight|ListTemplates|NotImplemented
Issue-Key: cloudformation__quicksight|ListIngestions|NotImplemented
Issue-Key: quicksight|DescribeTheme|ResourceNotFoundException
Issue-Key: cloudformation__quicksight.deploy-quicksight-theme-round-trip-versions-on-update-then-stack-delete|stack_outputs#9|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Key: cloudformation__quicksight.deploy-quicksight-direct-query-dataset-round-trip-then-stack-delete|until#19|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.quicksight#QuickSight_20180401
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.quicksight#QuickSight_20180401
Issue-Commit: 3724f34bf9b53752bedffa9a38f8cf36322ca85e

# cloudformation__quicksight: 7 net-new causes — no AWS::QuickSight::* resource type is registered, three QuickSight list operations are 501 stubs, the Theme provider creates nothing, and stack Outputs carry no OutputValue

> _Note: this issue was identified against the code base at commit `3724f34bf9b53752bedffa9a38f8cf36322ca85e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Seven distinct root causes keep the CloudFormation/QuickSight deploy suite from passing: 0 of 17 checks pass. Each cause is numbered below with the failing check ids it is grounded in; all seven must be closed before this issue is submitted.

=== Cause 1 of 7: CloudFormation registers none of the AWS::QuickSight::* resource types, so CreateStack refuses every QuickSight stack up front ===
AWS: CloudFormation supports the QuickSight resource types AWS::QuickSight::CustomPermissions, AWS::QuickSight::ActionConnector, AWS::QuickSight::ApprovalPolicy, AWS::QuickSight::Folder, AWS::QuickSight::LimitsProfile, AWS::QuickSight::TopicV2 and AWS::QuickSight::VPCConnection. A CreateStack whose template declares one of them is accepted (HTTP 200, a StackId is returned) and the resource is provisioned through QuickSight's handler; validation errors, when any, come from the resource handler during the create and surface as a resource-level ResourceStatusReason with the stack ending ROLLBACK_COMPLETE — never as a template-format error. Recorded behavior: every one of these checks records CreateStack succeeding and the stack going terminal. Smithy (cloudformation): CreateStack returns CreateStackOutput{StackId}; ValidationError is reserved for templates CloudFormation cannot parse or types it does not know.
Emulator: CreateStack is refused 400 ValidationError with message `Template format error: Unrecognized resource types: [<type>]`, where the fixed text is `Template format error: Unrecognized resource types: ` and the bracketed list is the set of types taken from the submitted template. Observed for [AWS::QuickSight::CustomPermissions], [AWS::QuickSight::ActionConnector], [AWS::QuickSight::ApprovalPolicy], [AWS::QuickSight::Folder], [AWS::QuickSight::LimitsProfile], [AWS::QuickSight::TopicV2] and [AWS::QuickSight::VPCConnection].
Why: no client can deploy any QuickSight resource through CloudFormation. Both the happy-path estates (folders and subfolders, action connectors, approval policies, limits profiles, TopicV2, VPC connections, custom-permission profiles) and the rejection estates (a capability outside allow/deny, a storage-in-hours limits profile, a subfolder under an unknown parent) are stopped at the very first call, so neither the provisioning nor the handler-level refusal path can be exercised at all.
Fix: the CloudFormation emulator's template resource-type registry plus a resource provider per type (create/read/update/delete mapped onto the QuickSight operations), in the cloudformation service crate's template validation/provisioning layer.
Traces: cloudformation__quicksight.deploy-custom-permissions-capability-outside-allow-deny-rejected, cloudformation__quicksight.deploy-custom-permissions-profile-read-back-then-update-and-stack-delete, cloudformation__quicksight.deploy-quicksight-action-connector-s3-iam-round-trip-then-stack-delete, cloudformation__quicksight.deploy-quicksight-approval-policy-read-back-then-update-and-stack-delete, cloudformation__quicksight.deploy-quicksight-folder-and-subfolder-round-trip-then-child-and-stack-delete, cloudformation__quicksight.deploy-quicksight-subfolder-under-unknown-parent-rejected, cloudformation__quicksight.deploy-quicksight-limits-profile-round-trip-then-stack-delete, cloudformation__quicksight.deploy-quicksight-limits-profile-storage-in-hours-rejected, cloudformation__quicksight.deploy-quicksight-topicv2-read-back-then-update-and-stack-delete, cloudformation__quicksight.deploy-quicksight-vpc-connection-places-enis-in-stack-subnets-then-stack-delete

=== Cause 2 of 7: QuickSight ListDashboards is an unimplemented scaffold stub ===
AWS: Smithy (quicksight): ListDashboards GET /accounts/{AwsAccountId}/dashboards, 200, output ListDashboardsResponse{DashboardSummaryList, NextToken, Status, RequestId}; modeled errors are InternalFailureException(500), InvalidNextTokenException(400), ThrottlingException(429), UnsupportedUserEditionException(403). An account with no dashboards answers 200 with an empty DashboardSummaryList; there is no NotImplemented error in the model.
Emulator: the call is refused with error code `NotImplemented` and message `operation ListDashboards is scaffolded but not implemented in this emulator` (fixed text with the operation name interpolated).
Why: any client listing dashboards — including every paginated readback of a CloudFormation-deployed dashboard — gets an unmodeled error its SDK cannot classify, instead of a page of summaries.
Fix: implement the operation's handler over the QuickSight dashboard state (services/service-com-amazonaws-quicksight-quicksight-20180401/src/ops/list_dashboards.rs).
Traces: cloudformation__quicksight.deploy-dashboard-definition-update-publishes-new-version, cloudformation__quicksight.deploy-dashboard-id-outside-pattern-rejected

=== Cause 3 of 7: QuickSight ListTemplates is an unimplemented scaffold stub ===
AWS: Smithy (quicksight): ListTemplates GET /accounts/{AwsAccountId}/templates, 200, output ListTemplatesResponse{TemplateSummaryList, NextToken, Status, RequestId}; modeled errors InternalFailureException(500), InvalidNextTokenException(400), InvalidParameterValueException(400), ResourceNotFoundException(404), ThrottlingException(429), UnsupportedUserEditionException(403). No NotImplemented is modeled.
Emulator: refused with code `NotImplemented`, message `operation ListTemplates is scaffolded but not implemented in this emulator`.
Why: a client cannot enumerate templates at all, so the presence (and, after a stack delete, the absence) of a stack-deployed template is unobservable.
Fix: implement the operation's handler over QuickSight template state (services/service-com-amazonaws-quicksight-quicksight-20180401/src/ops/list_templates.rs).
Traces: cloudformation__quicksight.deploy-quicksight-template-definition-round-trip-then-stack-delete

=== Cause 4 of 7: QuickSight ListIngestions is an unimplemented scaffold stub ===
AWS: Smithy (quicksight): ListIngestions GET /accounts/{AwsAccountId}/data-sets/{DataSetId}/ingestions, 200, output ListIngestionsResponse{Ingestions, NextToken, RequestId, Status}; modeled errors AccessDeniedException(401), InternalFailureException(500), InvalidNextTokenException(400), InvalidParameterValueException(400), ResourceExistsException(409), ResourceNotFoundException(404), ThrottlingException(429). No NotImplemented is modeled.
Emulator: refused with code `NotImplemented`, message `operation ListIngestions is scaffolded but not implemented in this emulator`.
Why: a client cannot observe a dataset's ingestions, so refresh-schedule behavior (the ingestion a schedule triggers) cannot be followed at all.
Fix: implement the operation's handler over QuickSight ingestion state (services/service-com-amazonaws-quicksight-quicksight-20180401/src/ops/list_ingestions.rs).
Traces: cloudformation__quicksight.deploy-quicksight-refresh-schedule-round-trip-update-then-stack-delete

=== Cause 5 of 7: an AWS::QuickSight::Theme resource reaches CREATE_COMPLETE but no theme exists in QuickSight ===
AWS: a stack declaring AWS::QuickSight::Theme with a valid 8-colour DataColorPalette reaches CREATE_COMPLETE only after QuickSight's handler has created the theme; DescribeTheme(AwsAccountId, ThemeId) then answers 200 with Theme{ThemeId, Arn, Name, Type: CUSTOM, Version{VersionNumber:1, Status: CREATION_SUCCESSFUL, Configuration.DataColorPalette}} (Smithy: DescribeTheme GET /accounts/{AwsAccountId}/themes/{ThemeId}, 200, ResourceNotFoundException is 404 and means the theme is absent).
Emulator: the stack reports CREATE_COMPLETE, but the immediately following DescribeTheme for the ThemeId the template declared is refused 404 ResourceNotFoundException `Theme <theme-arn> is not found` (fixed text `Theme ` ... ` is not found` with the theme ARN built from the request's account, region and ThemeId). The provider therefore reports success while creating nothing in QuickSight state.
Why: a client that deploys a theme by stack and then reads it back — or shares/attaches it by ARN — is told the resource does not exist although CloudFormation says it was created; the rejection half of the same check (a 7-colour palette must fail with QuickSight's `Invalid request provided: Configuration.DataColorPalette: [Colors size needs to be in the range between 8 and 20]` handler reason) can never be reached either.
Fix: the AWS::QuickSight::Theme resource provider's create path must call QuickSight's CreateTheme and persist the theme in QuickSight state (and propagate the handler's refusal as the resource's ResourceStatusReason).
Traces: cloudformation__quicksight.deploy-quicksight-theme-palette-below-eight-colors-rejected

=== Cause 6 of 7: DescribeStacks returns stack Outputs rows that carry no OutputValue ===
AWS: Smithy (cloudformation): Stacks[].Outputs[] is an Output{OutputKey, OutputValue, Description, ExportName}; a stack that reached CREATE_COMPLETE has every declared output resolved, so each row always carries both OutputKey and OutputValue (an output whose Ref/Fn::GetAtt cannot be resolved fails the stack instead of being reported valueless). For an AWS::QuickSight::Theme the resolved values are Ref = `<ThemeId>|<AwsAccountId>` and Fn::GetAtt Arn/Type = the theme ARN and `CUSTOM`.
Emulator: after the stack reaches CREATE_COMPLETE, DescribeStacks reports Outputs rows with no OutputValue member at all (the replay fails with KeyError: 'OutputValue' while reading Stacks[0].Outputs), i.e. Ref and Fn::GetAtt over the QuickSight resource resolve to nothing yet the stack is reported complete.
Why: every client that consumes a stack output — directly, or via a cross-stack export — reads a row the SDK models as having a value and finds none; downstream resources wired to `!GetAtt Theme.Arn` get nothing.
Fix: output resolution in the CloudFormation provisioning path: resolve Ref/Fn::GetAtt against the created resource (and fail the stack when an attribute is unresolvable) before DescribeStacks serializes Outputs.
Traces: cloudformation__quicksight.deploy-quicksight-theme-round-trip-versions-on-update-then-stack-delete

=== Cause 7 of 7: the direct-query dataset stack lifecycle never settles, so the check reaches no verdict ===
AWS: the stack in this check (S3 bucket, Athena workgroup, IAM role, AWS::QuickSight::DataSource and AWS::QuickSight::DataSet) is created, every resource goes terminal, DescribeStacks reports CREATE_COMPLETE, and the dataset reads back through DescribeDataSet/ListDataSets (recorded behavior: the recording completes the create, the rename update and the stack delete).
Emulator: nothing settles inside the check's budget — the replay is killed with `Check timed out after 60.0s`, so not one assertion of the dataset round trip is graded. Hypothesis: a resource of this stack (the Athena-backed QuickSight data source or the dataset) never reaches a terminal resource status, so DescribeStacks keeps reporting an *_IN_PROGRESS status forever.
Why: a client polling the stack it just created never sees it finish and cannot tell a slow create from a stuck one; the whole direct-query dataset surface is unobservable.
Fix: the provisioning state machine for the QuickSight DataSource/DataSet resources in the CloudFormation provider — every resource must advance to a terminal status so the stack does.
Traces: cloudformation__quicksight.deploy-quicksight-direct-query-dataset-round-trip-then-stack-delete

## Evidence
Suite: 25/49 passed; cloudformation__quicksight 0/17 (0%), 17 failed.

Cause 1 — CreateStack refused up front (10 checks), e.g.:
  botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::QuickSight::CustomPermissions]
  ... [AWS::QuickSight::ActionConnector] / [AWS::QuickSight::ApprovalPolicy] / [AWS::QuickSight::Folder] / [AWS::QuickSight::LimitsProfile] / [AWS::QuickSight::TopicV2] / [AWS::QuickSight::VPCConnection]
Expected: 200 with a StackId, resources provisioned through QuickSight; handler-level refusals surface as a resource ResourceStatusReason with the stack ending ROLLBACK_COMPLETE.

Cause 2 — ListDashboards:
  botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListDashboards operation: operation ListDashboards is scaffolded but not implemented in this emulator
Expected: 200 ListDashboardsResponse{DashboardSummaryList,...}.

Cause 3 — ListTemplates:
  botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListTemplates operation: operation ListTemplates is scaffolded but not implemented in this emulator
Expected: 200 ListTemplatesResponse{TemplateSummaryList,...}.

Cause 4 — ListIngestions:
  botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListIngestions operation: operation ListIngestions is scaffolded but not implemented in this emulator
Expected: 200 ListIngestionsResponse{Ingestions,...}.

Cause 5 — theme deployed by a CREATE_COMPLETE stack is absent:
  botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the DescribeTheme operation: Theme arn:aws:quicksight:<region>:<account>:theme/<theme-id> is not found
  (recorded run showed .../theme/sim2real-xsvc-theme-ok-<suffix>; the ARN is per-run, the message template is the requirement)
Expected: 200 Theme{Type: CUSTOM, Version.Status: CREATION_SUCCESSFUL, DataColorPalette.Colors = the 8 colours declared}.

Cause 6 — Outputs row with no value:
  File "...deploy_quicksight_theme_round_trip_versions_on_update_then_stack_delete.py", line 141, in stack_outputs
    return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
  KeyError: 'OutputValue'
Expected: every Outputs row of a CREATE_COMPLETE stack carries OutputValue (ThemeRef = `<ThemeId>|<AwsAccountId>`, ThemeArn = the theme ARN, ThemeType = `CUSTOM`).

Cause 7 — nothing graded:
  [mismatch] Error: Check timed out after 60.0s
Expected: the stack reaches CREATE_COMPLETE and the dataset round trip is graded.

## Steps to Reproduce
1. Boot the emulator and replay the cloudformation__quicksight behavioral checks.
2. Cause 1: CreateStack with a template whose Resources declare any of AWS::QuickSight::CustomPermissions, ActionConnector, ApprovalPolicy, Folder, LimitsProfile, TopicV2, VPCConnection — observe 400 ValidationError "Template format error: Unrecognized resource types: [<type>]" instead of a StackId.
3. Causes 2-4: call quicksight ListDashboards(AwsAccountId), ListTemplates(AwsAccountId) and ListIngestions(AwsAccountId, DataSetId) — observe NotImplemented instead of a (possibly empty) page.
4. Cause 5: CreateStack with one AWS::QuickSight::Theme (BaseThemeId MIDNIGHT, Configuration.DataColorPalette.Colors = 8 colours), wait for CREATE_COMPLETE, then DescribeTheme(AwsAccountId, ThemeId) — observe 404 ResourceNotFoundException "Theme <arn> is not found".
5. Cause 6: CreateStack with an AWS::QuickSight::Theme and Outputs {Ref Theme, Fn::GetAtt Theme.Arn, Fn::GetAtt Theme.Type}, wait for CREATE_COMPLETE, then DescribeStacks(StackName=StackId) — observe Outputs rows without OutputValue.
6. Cause 7: deploy the direct-query dataset stack (S3 bucket + Athena workgroup + IAM role + QuickSight DataSource/DataSet) and poll DescribeStacks — observe it never reaches a terminal status within the check budget.
