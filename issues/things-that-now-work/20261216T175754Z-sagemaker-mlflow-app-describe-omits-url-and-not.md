Issue-Source: trace-sweep-divergence
Issue-Trace: mlflow-app-presigned-url-lifecycle
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mlflow-app-presigned-url-lifecycle sagemaker-mlflow-app-update-settings sagemaker-mlflow-app-error-paths sagemaker-mlflow-app-lifecycle
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeMlflowApp|2xx->2xx|$.Url
Issue-Key: sagemaker|DeleteMlflowApp|4xx->4xx|$.Message
Issue-Key: sagemaker|UpdateMlflowApp|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 9b96871596662865eaed576e10decae326292b35

# sagemaker MLflow App describe omits Url and not-found refusals use emulator wording

> _Note: this issue was identified against the code base at commit `9b96871596662865eaed576e10decae326292b35`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeMlflowApp

## Description
The emulator's MLflow App surface diverges from AWS in three places: the describe projection drops a member AWS always returns, and the two mutating operations refuse an unknown app ARN with emulator-authored prose instead of the fixed text AWS uses for that error class. Three causes, all on sagemaker, all status-correct except where noted.

Cause 1 of 3: DescribeMlflowApp omits Url.
AWS: recorded behavior only — com.amazonaws.sagemaker#DescribeMlflowAppResponse in this checkout's model lists Arn, Name, ArtifactStoreUri, MlflowVersion, RoleArn, KmsKeyId, AccessControlConfiguration, Status, ModelRegistrationMode, AccountDefaultStatus, DefaultDomainIdList, CreationTime, CreatedBy, LastModifiedTime, LastModifiedBy, WeeklyMaintenanceWindowStart and MaintenanceStatus, and does NOT model Url; the recording nevertheless shows real AWS returning a Url member on every successful DescribeMlflowApp of a created app (the recording asserts the member's presence and shape, not its value: '<shaped-not-asserted>'). Status 200, no error involved. The requirement is therefore presence: a successful DescribeMlflowApp carries a Url naming the app's MLflow tracking UI endpoint. The concrete host, port and path of any one recording are per-run values and are not the requirement.
Emulator: the replay reports "$.Url: missing (expected '<shaped-not-asserted>', got None)" on DescribeMlflowApp with status 200 on both sides — the rest of the response is right, the member is simply absent. 5 steps across 2 fixtures.
Why: the MLflow tracking UI endpoint is the whole point of describing an MLflow app — a client (and the SageMaker console/SDK helpers) reads Url to open or to programmatically reach the tracking server, and a presigned-URL workflow reads it to know which app endpoint the presigned URL is for. Against the emulator that read yields None and the client either crashes on a missing key or silently has no endpoint to talk to, even though the call succeeded.
Fix: the DescribeMlflowApp handler's response projection must emit Url for an app in a served state, built from the app's stored endpoint in the emulator's state rather than left unset.
Traces: mlflow-app-presigned-url-lifecycle#task#5 (representative), plus cluster members mlflow-app-presigned-url-lifecycle#task#9, sagemaker-mlflow-app-update-settings#task#5, sagemaker-mlflow-app-update-settings#task#7, sagemaker-mlflow-app-update-settings#task#10.

Cause 2 of 3: DeleteMlflowApp's not-found refusal message is emulator-authored.
AWS: Smithy com.amazonaws.sagemaker#DeleteMlflowApp takes required input Arn (MlflowAppArn, @length 1..128, pattern ^arn:aws[a-z\\-]*:sagemaker:[a-z0-9\\-]*:[0-9]{12}:mlflow-app/) and declares exactly one error, ResourceNotFound (client, httpError 400). For an ARN naming no existing MLflow app AWS answers HTTP 400 with __type ResourceNotFound and the Message 'MLflow app entity does not exist.' — that text is entirely fixed for this error class: it interpolates nothing from the request, no ARN, name or id.
Emulator: returns the right status (400) and the right __type, but Message is 'Could not find MLflow App "<mlflow-app-arn>".' — emulator-authored prose that additionally interpolates the requested ARN into a message whose AWS form has no variable part at all.
Why: AWS error messages are a matched, fixed string for this class; clients and test suites that assert on Message (or human operators grepping logs for 'MLflow app entity does not exist.') do not match, so not-found handling that works against AWS reports an unrecognised failure against the emulator.
Fix: the DeleteMlflowApp handler's not-found path must raise ResourceNotFound with the fixed Message 'MLflow app entity does not exist.' and interpolate nothing.
Traces: sagemaker-mlflow-app-error-paths#task#2 (cluster also covers sagemaker-mlflow-app-lifecycle#task#3).

Cause 3 of 3: UpdateMlflowApp's not-found refusal message is emulator-authored, the same way.
AWS: Smithy com.amazonaws.sagemaker#UpdateMlflowApp takes required input Arn (same MlflowAppArn constraints) and declares ConflictException and ResourceNotFound (both client, httpError 400). For an ARN naming no existing app AWS answers 400 / __type ResourceNotFound with the same fixed Message 'MLflow app entity does not exist.' — again no variable parts.
Emulator: 400 with Message 'Could not find MLflow App "<mlflow-app-arn>".', the same emulator wording as Cause 2, with the requested ARN interpolated.
Why: same as Cause 2 — a client that distinguishes 'app gone' from other 400s by message text mis-classifies the refusal.
Fix: the UpdateMlflowApp handler's not-found path must emit the same fixed ResourceNotFound Message; both paths should share one not-found constructor for the MLflow app resource so the two cannot drift again.
Traces: sagemaker-mlflow-app-update-settings#task#8.

No open issue carries these: the replay marks all three clusters unowned, and the only existing MLflow-app issue is 20261215T133710Z-sagemaker-listmlflowapps-stub.md, which is the unimplemented ListMlflowApps scaffold and covers neither these operations nor these replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200). Three unowned mismatch clusters, service sagemaker:

Cause 1 — divergence_key service=sagemaker|DescribeMlflowApp|status=200->200|keys=$.Url, fixture mlflow-app-presigned-url-lifecycle, step task#5, expected_status 200, actual_status 200, affected_count 5.
  $.Url: missing (expected '<shaped-not-asserted>', got None)
  Affected: mlflow-app-presigned-url-lifecycle#task#5, #task#9, sagemaker-mlflow-app-update-settings#task#5, #task#7, #task#10.
  Requirement: presence of Url on a 200 DescribeMlflowApp. Variable (not a requirement): the URL's host, port, path and any token.

Cause 2 — divergence_key service=sagemaker|DeleteMlflowApp|status=400->400|keys=$.Message, fixture sagemaker-mlflow-app-error-paths, step task#2, expected_status 400, actual_status 400, affected_count 2.
  $.Message: value_mismatch
    expected: 'MLflow app entity does not exist.'
    actual:   'Could not find MLflow App "arn:aws:sagemaker:us-west-2:000000000000:mlflow-app/sim2real-probe-sagemaker-sm-mlflow-app-c2e5aaec".'
  Fixed vs variable: AWS's text 'MLflow app entity does not exist.' is wholly fixed — no member of it comes from the request. The ARN in the emulator's text (account 000000000000, region us-west-2, app name sim2real-probe-sagemaker-sm-mlflow-app-c2e5aaec) is a per-run request value and is not part of any requirement; the defect is that the message is not AWS's fixed string.
  Affected: sagemaker-mlflow-app-error-paths#task#2, sagemaker-mlflow-app-lifecycle#task#3.

Cause 3 — divergence_key service=sagemaker|UpdateMlflowApp|status=400->400|keys=$.Message, fixture sagemaker-mlflow-app-update-settings, step task#8, expected_status 400, actual_status 400, affected_count 1.
  $.Message: value_mismatch
    expected: 'MLflow app entity does not exist.'
    actual:   'Could not find MLflow App "arn:aws:sagemaker:us-west-2:000000000000:mlflow-app/sim2real-probe-sagemaker-noapp-a35de94a".'

Smithy citations (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json): DescribeMlflowApp input Arn required (MlflowAppArn @length 1..128, mlflow-app ARN pattern), error ResourceNotFound (400); DescribeMlflowAppResponse members as listed above (no Url modeled — Url is recorded behavior only). DeleteMlflowApp error ResourceNotFound (400). UpdateMlflowApp errors ConflictException (400), ResourceNotFound (400).

## Steps to Reproduce
1. Boot the emulator and point a sagemaker client at it (region us-west-2).
2. CreateMlflowApp with a name, an ArtifactStoreUri (s3://<bucket>/<prefix>) and a RoleArn; wait until DescribeMlflowApp reports Status Created/Available.
3. Cause 1: call DescribeMlflowApp(Arn=<app arn>) and read the Url member. Observe it is absent (None) although the call returned 200; AWS returns a Url naming the app's MLflow tracking endpoint. Equivalent assertion: 'Url' in response.
4. Cause 2: call DeleteMlflowApp(Arn=arn:aws:sagemaker:us-west-2:<account>:mlflow-app/<name-that-does-not-exist>). Observe HTTP 400 __type ResourceNotFound with Message 'Could not find MLflow App "<arn>".' instead of AWS's fixed 'MLflow app entity does not exist.'.
5. Cause 3: call UpdateMlflowApp(Arn=<same nonexistent arn>, Name=<anything>). Observe the same emulator-authored Message instead of 'MLflow app entity does not exist.'.
6. Or replay fixtures mlflow-app-presigned-url-lifecycle (step task#5), sagemaker-mlflow-app-error-paths (step task#2) and sagemaker-mlflow-app-update-settings (step task#8).
