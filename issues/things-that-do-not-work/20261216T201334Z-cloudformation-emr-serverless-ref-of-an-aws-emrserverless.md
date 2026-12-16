Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__emr-serverless.deploy-cfn-emrserverless-application-invalid-type-update-rejected cloudformation__emr-serverless.deploy-cfn-emrserverless-application-name-change-replaces-application cloudformation__emr-serverless.deploy-cfn-emrserverless-application-type-change-replaces-application
Issue-Key: cloudformation__emr-serverless.deploy-cfn-emrserverless-application-invalid-type-update-rejected|run#11|AssertionError|assert re.fullmatch(r"[0-9a-z]{1,64}", kept_id), f"Ref {kept_id!r} off the applicationId pattern"
Issue-Key: cloudformation__emr-serverless.deploy-cfn-emrserverless-application-name-change-replaces-application|run#13|AssertionError|assert re.fullmatch(r"[0-9a-z]{1,64}", old_id), f"Ref {old_id!r} off the applicationId pattern"
Issue-Key: cloudformation__emr-serverless.deploy-cfn-emrserverless-application-type-change-replaces-application|run#11|AssertionError|assert re.fullmatch(r"[0-9a-z]{1,64}", spark_id), f"Ref {spark_id!r} off the applicationId pattern"
Issue-Finder-Service: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.emrserverless#AwsToledoWebService
Issue-Commit: cb1af06f728102bbfed03ae0d38c7c7d491922d5

# cloudformation__emr-serverless: Ref of an AWS::EMRServerless::Application resolves to the application Name instead of its applicationId

> _Note: this issue was identified against the code base at commit `cb1af06f728102bbfed03ae0d38c7c7d491922d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
One cause (Cause 1 of 1), grounded in three failing checks. Named for dedup only, not as coverage: 20261109T141917Z-cloudformation-emr-serverless-aws-emrserverless-application-is-stub.md is open for the same resource type and the replay report marks two OTHER checks of this service as OWNED by it; the three checks below are reported as live, unowned failures and are filed here. If that issue is still open when this is picked up, close the two together.

Cause 1 of 1 — the physical resource id the emulator assigns to AWS::EMRServerless::Application is the application's Name, so { "Ref": "<logical id>" } (and the stack Output built from it) yields a name-shaped string where AWS yields the applicationId. Failing checks: cloudformation__emr-serverless.deploy-cfn-emrserverless-application-invalid-type-update-rejected, cloudformation__emr-serverless.deploy-cfn-emrserverless-application-name-change-replaces-application, cloudformation__emr-serverless.deploy-cfn-emrserverless-application-type-change-replaces-application.

AWS: emr-serverless Smithy model services/service-com-amazonaws-emrserverless-awstoledowebservice/smithy-model/com-amazonaws-emrserverless-awstoledowebservice.json — ApplicationId is length 1-64 with pattern ^[0-9a-z]+$ and is the identifier every emr-serverless operation takes as the {applicationId} http label (GetApplication, UpdateApplication, DeleteApplication, StartJobRun, ...), while ApplicationName is length 1-64 with pattern ^[A-Za-z0-9._/#-]+$ — a different, non-interchangeable grammar. Recorded behavior: CloudFormation's Ref for AWS::EMRServerless::Application returns that applicationId, so a stack Output carrying the Ref is directly usable as the applicationId argument of GetApplication, and the checks assert it matches ^[0-9a-z]{1,64}$.

Emulator: the Ref/Output resolves to the application's Name — values such as 'sim2real-xsvc-emrsbad-app-d3785dcd7e77', 'sim2real-xsvc-emrsren-a-886bf3efbb68', 'sim2real-xsvc-emrstyp-app-e3908e85f06f' — which contain hyphens and therefore cannot be an ApplicationId at all. Every check fails at the first assertion that the Ref matches the applicationId grammar, before it can use the Ref to read the application back.

Why: the Ref is the documented hand-off from a stack to the emr-serverless API. A client that feeds it to GetApplication/StartJobRun/UpdateApplication — which is the whole point of exporting it — sends a value that fails the applicationId pattern, so the call is refused or resolves to nothing; cross-stack exports, IAM resource ARNs built from the Ref, and any wrapper that keys an application by its Ref are all wrong in the same way. It also makes replacement semantics unobservable: a name change that AWS makes visible as a NEW applicationId looks like a mere name change here.

Fix: the AWS::EMRServerless::Application resource provider in the cloudformation crate — the physical resource id it records at CREATE (and re-records on a replacement) must be the applicationId returned by emr-serverless CreateApplication, with the Name exposed only through its own attribute, not through Ref.

Traces: the three failing check ids listed above, as examples.

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout: 56/77 passed (72.7%). Per-service: cloudformation__emr-serverless 0/5 (0%) 5 failed (two of the five are OWNED by 20261109T141917Z-cloudformation-emr-serverless-aws-emrserverless-application-is-stub.md and are not part of this issue).

### cloudformation__emr-serverless
[mismatch] cloudformation__emr-serverless.deploy-cfn-emrserverless-application-invalid-type-update-rejected
  AssertionError: Ref 'sim2real-xsvc-emrsbad-app-d3785dcd7e77' off the applicationId pattern
  (check line: assert re.fullmatch(r"[0-9a-z]{1,64}", kept_id))

[mismatch] cloudformation__emr-serverless.deploy-cfn-emrserverless-application-name-change-replaces-application
  AssertionError: Ref 'sim2real-xsvc-emrsren-a-886bf3efbb68' off the applicationId pattern

[mismatch] cloudformation__emr-serverless.deploy-cfn-emrserverless-application-type-change-replaces-application
  AssertionError: Ref 'sim2real-xsvc-emrstyp-app-e3908e85f06f' off the applicationId pattern

Expected (AWS): the Ref of an AWS::EMRServerless::Application is its applicationId — 1-64 characters matching ^[0-9a-z]+$ — and emr-serverless GetApplication(applicationId=<that Ref>) reads the application back.
Actual (emulator): the Ref is the application's Name, which matches ApplicationName's grammar (hyphens allowed) and can never satisfy ApplicationId's.

The specific names above are per-run generated values; the requirement is the SHAPE and provenance of the Ref (the applicationId minted by CreateApplication), not any one string.

## Steps to Reproduce
1. Boot the emulator from this checkout and point botocore at it.
2. CreateStack with a template containing one AWS::EMRServerless::Application (Name=<a generated name>, ReleaseLabel=<a valid label>, Type=SPARK) and an Output { 'ApplicationRef': { 'Ref': '<logical id>' } }; wait for CREATE_COMPLETE.
3. Read the Output from DescribeStacks. Observe it is the application's Name (contains '-', e.g. 'sim2real-...-app-<hex>'). Expected: the applicationId — 1-64 characters matching ^[0-9a-z]+$.
4. Call emr-serverless GetApplication(applicationId=<that Output>). Expected (AWS): it reads back the application created by the stack. Observe the value cannot satisfy the applicationId label pattern.
5. Also confirm the same through ListApplications: the id listed for the stack's application differs from the stack's Ref.
6. Update the stack changing only Name (and separately only Type) so the resource is replaced, and confirm the Ref changes to the NEW applicationId; observe the emulator reports a name again.
