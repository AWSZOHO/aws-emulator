Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__emr-serverless.deploy-cfn-emrserverless-application-type-change-replaces-application cloudformation__emr-serverless.deploy-cfn-emrserverless-application-invalid-type-update-rejected
Issue-Key: cloudformation__emr-serverless.deploy-cfn-emrserverless-application-type-change-replaces-application|run#21|AssertionError|assert status == "UPDATE_COMPLETE", (
Issue-Key: cloudformation__emr-serverless.deploy-cfn-emrserverless-application-invalid-type-update-rejected|run#18|AssertionError|assert rows == want_rows, f"the application's decisive rows are {rows!r}, expected {want_rows!r}"
Issue-Finder-Service: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.emrserverless#AwsToledoWebService
Issue-Commit: 60fd4ccfe79d3f9a15ccd143ffbf20184aaf9585

# cloudformation__emr-serverless: 2 net-new causes — an AWS::EMRServerless::Application Type change is planned as a replacement but never executed (stack rolls back), and the rollback of a refused replacement records no DELETE_COMPLETE cleanup row

> _Note: this issue was identified against the code base at commit `60fd4ccfe79d3f9a15ccd143ffbf20184aaf9585`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
2 net-new root causes in the AWS::EMRServerless::Application CloudFormation resource provider, grounded in the two failing behavioral checks under the replay report's heading '### cloudformation__emr-serverless'. Neither check is marked ALREADY FILED or OWNED in this replay report, so no open issue carries their replay key. Two open issues describe the same SHAPE of defect in other resource providers and do NOT cover these: 20261222T012117Z-cloudformation-route53-a-stack-update-that-changes-a.md (create-only-property replacement failing for AWS::Route53::HealthCheck) and 20261221T234750Z-cloudformation-efs-a-refused-aws-efs-filesystem-replacement.md (the rollback event sequence of a refused AWS::EFS::FileSystem replacement). Both are scoped to their own resource type; the causes below are the AWS::EMRServerless::Application provider.

=== Cause 1 of 2: a Type change (SPARK -> HIVE) is planned as a replacement but the execution fails the resource and rolls the stack back. Failing check: cloudformation__emr-serverless.deploy-cfn-emrserverless-application-type-change-replaces-application ===

AWS: Smithy (com.amazonaws.emrserverless#AWSToledoWebService) makes the engine type create-only — CreateApplication.type (target EngineType, length 1-64) is `required: true`, and UpdateApplication's input has NO `type` member at all (it carries applicationId, clientToken, initialCapacity, maximumCapacity, autoStart/autoStopConfiguration, networkConfiguration, architecture, imageConfiguration, workerTypeSpecifications, interactiveConfiguration, releaseLabel, runtimeConfiguration, monitoringConfiguration, diskEncryptionConfiguration, schedulerConfiguration, identityCenterConfiguration, jobLevelCostAllocationConfiguration). Because the API cannot mutate the engine type, `Type` is a create-only property of the CloudFormation resource and an UpdateStack that changes it REPLACES the resource: CloudFormation calls CreateApplication for the new engine, re-points the logical id at the new physical id, reaches StackStatus UPDATE_COMPLETE, and deletes the superseded application (which then reads state TERMINATED through GetApplication). After the replacement, Ref/Fn::GetAtt resolve to the NEW application: the Ref is a fresh applicationId matching the modeled pattern ^[0-9a-z]+$ (ApplicationId, length 1-64), the GetAtt Arn is the new application's arn, GetApplication on it reports (name, type, state, releaseLabel) = (the template's Name, 'Hive', 'CREATED', the template's ReleaseLabel), and ListApplications under the shared name reports only the new id. The emulator already PLANS this correctly: the check's change-set assertions pass, i.e. DescribeChangeSet reports Changes[0].ResourceChange Action 'Modify' with Replacement 'True' and Details {Target.Attribute 'Properties', Target.Name 'Type', RequiresRecreation 'Always'}.
Emulator: ExecuteChangeSet is accepted but the resource's update fails — DescribeStacks settles at 'UPDATE_ROLLBACK_COMPLETE' instead of 'UPDATE_COMPLETE', and the resource's decisive (non-*_IN_PROGRESS) DescribeStackEvents rows read, oldest first, [(<logical id>, 'CREATE_COMPLETE'), (<logical id>, 'UPDATE_FAILED'), (<logical id>, 'UPDATE_COMPLETE')]. No Hive application is ever created, the stack's Ref/Arn outputs still name the original Spark application, and that Spark application stays CREATED rather than TERMINATED. Hypothesis: the provider has no create-new-then-delete-old plan for a create-only property change and fails the resource update instead — the change-set planner knows RequiresRecreation 'Always' but the execution path does not act on it.
Why: a client can never evolve a deployed EMR Serverless application's engine type through CloudFormation. Every such deploy reports failure and rolls back, so the application is pinned to the engine it was first created with, and the replacement semantics a template author depends on (a new applicationId in Ref, a new Arn in GetAtt, the superseded application TERMINATED, one id listed under the shared name) are unobservable.
Fix: the replacement path of the AWS::EMRServerless::Application resource provider in the CloudFormation provisioning engine — a change to a create-only property (at minimum Type, since UpdateApplication cannot carry it) must be executed as a replacement (CreateApplication for the new configuration, re-point the logical id and the stack outputs at the new physical id, delete the superseded application so it reads TERMINATED), not failed; the in-place path must stay for the members UpdateApplication does accept.
Traces: cloudformation__emr-serverless.deploy-cfn-emrserverless-application-type-change-replaces-application.

=== Cause 2 of 2: the rollback of a REFUSED replacement records no DELETE_COMPLETE cleanup row for the replacement resource. Failing check: cloudformation__emr-serverless.deploy-cfn-emrserverless-application-invalid-type-update-rejected ===

AWS: recorded behavior only — the Smithy model constrains the ResourceStatus values DescribeStackEvents may report but not which ones a rollback records. The recording shows that when an UpdateStack replaces an AWS::EMRServerless::Application with an unsupported Type, the stack correctly ends UPDATE_ROLLBACK_COMPLETE and the resource's decisive (non-*_IN_PROGRESS) event rows are, oldest first, exactly four: CREATE_COMPLETE (the original create), UPDATE_FAILED (the refused replacement), UPDATE_COMPLETE (the rollback's update back to the original) and DELETE_COMPLETE (the rollback cleanup removing the replacement that never came up). Throughout, the original application is retained: the stack's Ref output is unchanged and GetApplication reports (name, type, state, releaseLabel, createdAt) unchanged from before the update, with type 'Spark', state 'CREATED' and the original createdAt.
Emulator: the stack status is right (UPDATE_ROLLBACK_COMPLETE) and the first three rows are recorded, but the trailing DELETE_COMPLETE row is never recorded — the resource's decisive rows read [(<logical id>, 'CREATE_COMPLETE'), (<logical id>, 'UPDATE_FAILED'), (<logical id>, 'UPDATE_COMPLETE')], three rows where AWS records four. (Consistent with Cause 1: because the provider never attempts the replacement, the rollback has no cleanup phase to record.)
Why: deployment tooling reads DescribeStackEvents to reconstruct what a rollback did. Without the cleanup DELETE_COMPLETE the sequence reads as if the stack rolled back without ever cleaning up a replacement, so a client cannot distinguish 'the replacement was attempted and its remains were removed' from 'the update was refused before anything was created', and automation that waits for the cleanup row before declaring the stack clean never sees it.
Fix: the resource-event recording of the CloudFormation stack-update rollback path for this provider — the UPDATE_ROLLBACK_COMPLETE_CLEANUP phase must record a DELETE_COMPLETE event for the replacement resource after the rollback's UPDATE_COMPLETE.
Traces: cloudformation__emr-serverless.deploy-cfn-emrserverless-application-invalid-type-update-rejected.

## Evidence
Replay report, service heading '### cloudformation__emr-serverless' (2 of 5 checks failed):

Cause 1:
  #### [mismatch] cloudformation__emr-serverless.deploy-cfn-emrserverless-application-type-change-replaces-application
  File "check_cloudformation__emr_serverless_deploy_cfn_emrserverless_application_type_change_replaces_application.py", line 226, in run
  assert status == "UPDATE_COMPLETE", (
  AssertionError: engine update ended 'UPDATE_ROLLBACK_COMPLETE': [('Runtime', 'CREATE_COMPLETE'), ('Runtime', 'UPDATE_FAILED'), ('Runtime', 'UPDATE_COMPLETE')]

  Expected (AWS): after ExecuteChangeSet on the SPARK->HIVE change set, DescribeStacks reports StackStatus 'UPDATE_COMPLETE'; the Ref output is a NEW applicationId (pattern ^[0-9a-z]{1,64}$) different from the Spark one; GetApplication(new id) reports (name, type, state, releaseLabel, arn) = (the template's Name, 'Hive', 'CREATED', the template's ReleaseLabel, the stack's Fn::GetAtt Arn output); GetApplication(old id) eventually reports state 'TERMINATED'; ListApplications under the shared name reports exactly the new id.
  Actual (emulator): StackStatus settles at 'UPDATE_ROLLBACK_COMPLETE', so none of the post-update reads are reached. The preceding change-set assertions PASS, i.e. the emulator already reports Changes == [(logical id, 'Modify', 'True')] and Details == {('Properties', 'Type', 'Always')} — the replacement is planned, only its execution diverges.

Cause 2:
  #### [mismatch] cloudformation__emr-serverless.deploy-cfn-emrserverless-application-invalid-type-update-rejected
  File "check_cloudformation__emr_serverless_deploy_cfn_emrserverless_application_invalid_type_update_rejected.py", line 207, in run
  assert rows == want_rows, f"the application's decisive rows are {rows!r}, expected {want_rows!r}"
  AssertionError: the application's decisive rows are [('Pool', 'CREATE_COMPLETE'), ('Pool', 'UPDATE_FAILED'), ('Pool', 'UPDATE_COMPLETE')], expected [('Pool', 'CREATE_COMPLETE'), ('Pool', 'UPDATE_FAILED'), ('Pool', 'UPDATE_COMPLETE'), ('Pool', 'DELETE_COMPLETE')]

  Expected (AWS): four decisive rows for the resource, ending with DELETE_COMPLETE for the rollback cleanup.
  Actual (emulator): three rows, the cleanup DELETE_COMPLETE absent. The stack status itself (UPDATE_ROLLBACK_COMPLETE) is correct — that assertion passes — so only the per-resource event sequence diverges here.

Model evidence (services/service-com-amazonaws-emrserverless-awstoledowebservice/smithy-model/com-amazonaws-emrserverless-awstoledowebservice.json): CreateApplication input `type` -> EngineType, required: true, length 1-64; UpdateApplication input has no `type` member (PATCH /applications/{applicationId}); ApplicationId pattern ^[0-9a-z]+$, length 1-64; CreateApplication/UpdateApplication both model ValidationException (client, httpError 400).

The logical ids 'Runtime' and 'Pool' are these templates' names for the resource, and the stack names, application names and generated applicationIds are per-run values from the request/environment — none of them are requirements.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1), checks cloudformation__emr-serverless.deploy-cfn-emrserverless-application-type-change-replaces-application and cloudformation__emr-serverless.deploy-cfn-emrserverless-application-invalid-type-update-rejected.

Cause 1:
2. CreateStack with a single AWS::EMRServerless::Application whose Properties are {Name: <app name>, ReleaseLabel: 'emr-7.9.0', Type: 'SPARK', AutoStartConfiguration: {Enabled: false}} and Outputs {Ref of the resource, Fn::GetAtt <resource>.Arn}; poll DescribeStacks to CREATE_COMPLETE and note the Ref (the Spark applicationId).
3. CreateChangeSet (ChangeSetType UPDATE) with the identical template but Type: 'HIVE'; wait for Status CREATE_COMPLETE and observe the plan is correct (Action 'Modify', Replacement 'True', Details Target {Attribute 'Properties', Name 'Type', RequiresRecreation 'Always'}).
4. ExecuteChangeSet and poll DescribeStacks: it settles at UPDATE_ROLLBACK_COMPLETE instead of UPDATE_COMPLETE; DescribeStackEvents shows the resource going CREATE_COMPLETE -> UPDATE_FAILED -> UPDATE_COMPLETE. Read that UPDATE_FAILED row's ResourceStatusReason for the provider's own failure reason.
5. Expected after a fix: UPDATE_COMPLETE, a new applicationId in the Ref output, GetApplication(new id) reporting type 'Hive' / state 'CREATED' / the template's ReleaseLabel / the stack's Arn output, GetApplication(old Spark id) reporting state 'TERMINATED', and ListApplications under the shared name reporting only the new id.

Cause 2:
6. CreateStack with the same single-application template at Type: 'SPARK'; wait CREATE_COMPLETE and note the Ref.
7. UpdateStack with the identical template but an unsupported Type (the check uses 'SPARKLE'); poll DescribeStacks to UPDATE_ROLLBACK_COMPLETE.
8. Read DescribeStackEvents (all pages, oldest first) and keep the non-*_IN_PROGRESS rows for that logical resource: only three rows are present (CREATE_COMPLETE, UPDATE_FAILED, UPDATE_COMPLETE); the trailing DELETE_COMPLETE cleanup row AWS records is missing.
9. Expected after a fix: a fourth decisive row DELETE_COMPLETE for that resource, with the original application still intact (unchanged Ref output; GetApplication reporting the original name, type 'Spark', state 'CREATED', the original releaseLabel and the original createdAt).
