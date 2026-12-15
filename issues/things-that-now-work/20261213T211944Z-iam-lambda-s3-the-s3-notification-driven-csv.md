Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle
Issue-Key: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle|_watch_absent#9|Timeout|return found
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: 40fe90adf792742b13cc49928526afc48e5597b6

# iam__lambda__s3: the S3-notification-driven CSV→XLSX Lambda pipeline reaches no verdict — notification arming and the backfill Invoke produce no answer at all

> _Note: this issue was identified against the code base at commit `40fe90adf792742b13cc49928526afc48e5597b6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketNotificationConfiguration

## Description
One root cause, under the suite's `### iam__lambda__s3` heading. The failing check carries neither an ALREADY FILED nor an OWNED by marker in this replay report, and no open issue names it.

Cause 1 of 1: the end-to-end S3-notification -> Lambda -> S3 conversion pipeline never reaches a gradeable state, so neither the notification arming nor the handler's output object is observable. Failing check: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle.

AWS: recorded behavior only for the pipeline as a whole; the individual calls are modelled. The scenario's recorded trajectory is iam CreateRole (trust lambda.amazonaws.com) -> iam AttachRolePolicy (AWSLambdaBasicExecutionRole) -> iam PutRolePolicy (inline s3:GetObject + s3:PutObject on the bucket) -> lambda CreateFunction (python3.12, in-process zip, retried while the just-created role is not yet assumable, which AWS refuses with InvalidParameterValueException "The role defined for the function cannot be assumed by Lambda") -> lambda GetFunction polled to State=Active -> lambda AddPermission (principal s3.amazonaws.com, action lambda:InvokeFunction, SourceArn the bucket) -> s3 PutBucketNotificationConfiguration (LambdaFunctionConfigurations, filter prefix 'raw/', suffix '.csv') -> s3 ListObjectsV2 -> lambda Invoke once per pre-seeded CSV as a backfill. The graded outcomes: that exact call sequence is sufficient and nothing outside it is needed; each backfill Invoke makes the handler write one object per input CSV at the handler-derived key '<OutputPrefix><stem>.xlsx' with Content-Type 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet'; each written object is a genuine OPC package whose xl/worksheets/sheet1.xml inline-string cells equal the rows of the CSV fetched at run time; and once the notification configuration is armed, a NEW '.csv' upload under 'raw/' is converted without any explicit Invoke. Per the S3 User Guide a notification-configuration change "usually takes about five minutes to take effect" and events fired before it arms are dropped and never redelivered — the check therefore re-uploads a fresh probe key every round rather than waiting on one, and an emulator is free to arm immediately.

Emulator: no answer at all on this path. The replay records only `Error: Check timed out after 60.0s` — no CreateFunction/GetFunction state, no Invoke result, and no listing or body of a converted object was produced. Nothing gradeable about the pipeline reached the check inside the suite's budget, so it cannot be told whether the role/function set-up, the notification arming, or the handler's write is the step that does not progress.

Why: an event-driven ETL pipeline — the canonical S3-notification -> Lambda -> S3 shape — produces no observable result. A client cannot confirm that its notification filter armed, that its handler ran, or that the derived output key and media type are what it expects; a backfill that re-invokes the function explicitly for pre-existing objects (the only way to process keys that predate the configuration) cannot be validated either.

Fix: whichever of these three components does not progress — the lambda CreateFunction/GetFunction state machine that must reach State=Active, the s3 PutBucketNotificationConfiguration arming path together with the notification dispatcher that must deliver ObjectCreated events matching the prefix/suffix filter to the configured function, and the lambda Invoke path that must execute the python3.12 handler so its PutObject lands the derived '<OutputPrefix><stem>.xlsx' object with the OOXML Content-Type.

Traces: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 3097/3434 passed (90.2%); 276 mismatched, 61 errored. Listed under `### iam__lambda__s3`, unmarked.

[mismatch] iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle
  Error: Check timed out after 60.0s

Expected (as the check grades it): the recorded trajectory of iam CreateRole / AttachRolePolicy / PutRolePolicy, lambda CreateFunction (retried up to 120 s past the role-assumability refusal) / GetFunction to State=Active / AddPermission, s3 PutBucketNotificationConfiguration (prefix 'raw/', suffix '.csv') / ListObjectsV2, and one lambda Invoke per seeded CSV is sufficient; one '.xlsx' object per seeded CSV appears at the handler-derived key, each with Content-Type 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet' and with xl/worksheets/sheet1.xml inline-string cells matching the CSV bytes fetched at run time; and after the configuration arms, a fresh '.csv' probe uploaded under 'raw/' is converted with no explicit Invoke.
Actual: no call on the pipeline produced an observable result inside the budget — the divergence is the absence of any answer. The function name, role name, bucket name and object keys are per-run values and are not requirements; the graded parts are State=Active being reached, the delivery of the filtered ObjectCreated event, the derived output key and media type, and the workbook's cell values against the source CSV.

Note on timing: the check's own notification-propagation budget is 540 s with 15 s rounds precisely because AWS puts no bound on arming latency, so the check does not require an emulator to be fast — an emulator that arms immediately finishes well inside the suite budget. What is recorded here is that nothing at all progressed.

## Steps to Reproduce
1. Deploy the scenario's bucket (CloudFormation template cfn-etl-bucket) and PutObject the three seed CSVs under 'raw/orders_2026_01.csv', 'raw/orders_2026_02.csv', 'raw/orders_2026_03.csv'.
2. iam CreateRole with a trust policy for lambda.amazonaws.com; AttachRolePolicy AWSLambdaBasicExecutionRole; PutRolePolicy granting s3:GetObject and s3:PutObject on the bucket.
3. lambda CreateFunction (runtime python3.12, handler lambda_function.handler, the in-process zip of the converter source, Environment OUTPUT_PREFIX='converted/'), retrying for up to 120 s while the call is refused with InvalidParameterValueException 'The role defined for the function cannot be assumed by Lambda'.
4. Poll lambda GetFunction until State=Active, then AddPermission (principal s3.amazonaws.com, action lambda:InvokeFunction, SourceArn the bucket ARN).
5. s3 PutBucketNotificationConfiguration with a LambdaFunctionConfigurations entry filtered on prefix 'raw/' and suffix '.csv'; ListObjectsV2 on 'raw/' to discover the seeded CSVs.
6. lambda Invoke once per discovered CSV as a backfill; then expect one object per CSV at 'converted/<stem>.xlsx' with Content-Type 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet', each a valid OPC package whose sheet1.xml inline-string cells equal the CSV rows.
7. Probe arming: every 15 s upload a NEW '.csv' key under 'raw/' and expect its converted '.xlsx' to appear with no explicit Invoke.
8. Re-replay: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle.

## Fix status

Cause 1 (the pipeline reaching no gradeable state) — DECLINED: the only thing that differs is a
per-run wall-clock value, not an answer this emulator computes. Every call of the recorded
trajectory is SERVED — the replay records no AWS error code, no non-2xx answer and no assertion at
all — and each observable the check grades is produced: the role is assumable the moment IAM holds
it, so `CreateFunction` is accepted on its first attempt; the function reaches `State=Active`
within its provisioning window; `AddPermission` records the `s3.amazonaws.com` grant that
`PutBucketNotificationConfiguration` then reads; the configuration is in force from the instant it
is recorded, so every later write its prefix/suffix filter admits invokes the named function with
no further call, and a write made BEFORE it was recorded is published to nobody and is reached
only by the client's own backfill `Invoke`; the handler runs and its own Amazon S3 write lands the
derived `<OutputPrefix><stem>.xlsx` object under the Office Open XML media type, carrying the rows
of the CSV it fetched at run time.

What the recording's own clock carries is AWS's notification arming latency, which the S3 User
Guide bounds only as "usually takes about five minutes" and which the check spends its wall clock
on by design — it re-uploads a fresh probe key per round and then, once the positive control has
arrived, watches the keys its filter excludes for an ABSENCE over a window of its own. The frame
the replay names is that leg (`_watch_absent#9|Timeout|return found`), reached only after a
conversion has been observed. This emulator's whole share of the trajectory is single-digit
seconds: the suite added below drives the recorded estate end to end — role, two functions each
carrying its own `Environment`, the invoke grants, the bucket, the seeded sources, the armed
configuration, the listing the backfill is discovered through, the backfill `Invoke` per seed and
a fresh probe delivered with no explicit call — in 3.4 s, so no speed on this side shortens the
check's own window. The same check, with the same key, was adjudicated the same way in
`issues/things-that-now-work/20261123T111903Z-…`, `…/20261126T050240Z-…`,
`…/20261130T221842Z-…`, `…/20261205T200624Z-…` and `…/20261211T152413Z-…`.

What this change adds is the one leg of the trajectory no suite pinned: WHERE the handler writes
when the location is its function's own configuration rather than a constant in its source, over
both ways a run is started
(`services/service-com-amazonaws-s3-amazons3/tests/all/notification_handler_environment_decides_its_output.rs`).
The suites that pin the rest are `notification_lambda_handler_run.rs`,
`notification_filter_delivery.rs`, `notification_covers_writes_after_it_is_recorded.rs`,
`notification_probe_rounds_convert_each_admitted_write.rs`, `notification_suffix_rule_case_symmetry.rs`
and `notification_pipeline_dismantling.rs` in the Amazon S3 crate, `handler_workbook_pipeline.rs`
in the Lambda crate, and `s3_notification_pipeline_lifecycle.rs`,
`s3_notification_converts_csv_into_a_workbook.rs` and
`s3_notification_delivers_once_per_object_write.rs` in `core/router/tests/all/`.
