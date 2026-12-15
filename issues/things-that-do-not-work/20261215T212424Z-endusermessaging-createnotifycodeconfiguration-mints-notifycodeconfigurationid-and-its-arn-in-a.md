Issue-Source: trace-sweep-divergence
Issue-Trace: endusermessaging-notify-code-configuration-channels-and-tags
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: endusermessaging-notify-code-configuration-channels-and-tags endusermessaging-notify-code-configuration-validation-and-idempotency endusermessaging-notify-code-configuration-lifecycle
Issue-Shape-Id: com.amazonaws.endusermessaging#EndUserMessaging
Issue-Key: endusermessaging|CreateNotifyCodeConfiguration|2xx->2xx|$.notifyCodeConfiguration.notifyCodeConfigurationArn
Issue-Key: endusermessaging|CreateNotifyCodeConfiguration|2xx->2xx|$.notifyCodeConfiguration.notifyCodeConfigurationId
Issue-Finder-Service: com.amazonaws.endusermessaging#EndUserMessaging
Issue-Trace-Services: com.amazonaws.endusermessaging#EndUserMessaging
Issue-Commit: 7d3e57be621a3a587a284c0c79a761f29e619b57

# CreateNotifyCodeConfiguration mints notifyCodeConfigurationId and its ARN in a form the recorded create response does not carry

> _Note: this issue was identified against the code base at commit `7d3e57be621a3a587a284c0c79a761f29e619b57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNotifyCodeConfiguration

## Description
Two divergence clusters, both on the identifier members of the `CreateNotifyCodeConfiguration` 200 response body. They share one root cause — the identifier this service mints for a notify code configuration — and are bundled here as 2 causes. Both must be closed before submitting.

Cause 1 of 2: the generated `$.notifyCodeConfiguration.notifyCodeConfigurationId` AND the `$.notifyCodeConfiguration.notifyCodeConfigurationArn` built from it are both rejected against the recorded response (fixture endusermessaging-notify-code-configuration-channels-and-tags, step task#1; same cluster also covers endusermessaging-notify-code-configuration-validation-and-idempotency step task#2).
  AWS: Smithy: CreateNotifyCodeConfiguration -> CreateNotifyCodeConfigurationOutput.notifyCodeConfiguration (NotifyCodeConfiguration), whose `notifyCodeConfigurationId` (NotifyCodeConfigurationId, @required, @length 1..64, @pattern ^[A-Za-z0-9_-]+$) and `notifyCodeConfigurationArn` (AmazonResourceName, @required, @length 20..256, @pattern ^arn:[A-Za-z0-9_:/-]+$) are both required. The model states no format for the bare identifier — NotifyCodeConfigurationIdOrArn documents it as "Treat identifiers as opaque values and don't assume a length or format" — so the only authority for the value's form is the recording: recorded behavior only. The recorded create response carries a system-generated identifier that the replay holds as a shaped (non-asserted) value, and the ARN carries that same identifier in its resource field after the service's `end-user-messaging` arnNamespace (aws.api#service arnNamespace/endpointPrefix `end-user-messaging`) and the resource segment of the notify-code-configuration resource. HTTP status is 200 in both the recording and the emulator, so the status and the error channel are NOT at issue here; only the form of the two identifier members is.
  Emulator: answers 200 but reports an identifier of the form `ncc-` + 17 lowercase hexadecimal digits (replay saw `ncc-b2fc2cc4981192c98`) and an ARN `arn:aws:end-user-messaging:<region>:<account>:notify-code-configuration/<that id>` (replay saw `arn:aws:end-user-messaging:us-west-2:000000000000:notify-code-configuration/ncc-b2fc2cc4981192c98`; the region and the account are environment values and are not the requirement). The replay rejects both members as `value_mismatch` against the recorded shaped identifier, so the minted value does not satisfy the form the recording carries for this member. The region/account in the ARN and the particular digits are per-run values, NOT part of the requirement; what diverges is the identifier's form, and the ARN diverges only because it embeds it.
  Why: a client that round-trips the identifier the create response hands back — storing it, matching it against the identifiers the real service issues, or parsing the ARN's resource field to recover the bare id — gets an identifier shaped unlike anything AWS issues for this resource. Anything that keys off the recorded form (a fixture, a CloudFormation/Terraform style resource matcher, a log correlation rule) fails against the emulator even though the call succeeded.
  Fix: the notify-code-configuration identifier mint and the ARN composed from it — `ComAmazonawsEndusermessagingEndusermessagingState::mint_notify_code_configuration_id` / `minted_id` and `notify_code_configuration_arn` in this service's state, reached from the CreateNotifyCodeConfiguration handler. Note the mint currently shares one body width and alphabet with the brand-profile mint (a single `MINTED_ID_BODY_LENGTH`/`MINTED_ID_DIGITS` pair justified in-comment from the model's `bp-abc12345678901234` / `ncc-abc12345678901234` examples), so the notify-code-configuration form cannot currently differ from the brand-profile one even where the recording says it does; re-derive the ncc identifier form from the recorded create response rather than from the shared constant. Also make the view used by Get/List/Update report the same value, so the whole resource stays consistent once the form changes.
  Traces: endusermessaging-notify-code-configuration-channels-and-tags#task#1 (representative); endusermessaging-notify-code-configuration-validation-and-idempotency#task#2 (same cluster).

Cause 2 of 2: the same generated `$.notifyCodeConfiguration.notifyCodeConfigurationId` is rejected on the lifecycle fixture's create (fixture endusermessaging-notify-code-configuration-lifecycle, step task#1), where only the identifier member is compared and it alone diverges.
  AWS: as above — NotifyCodeConfiguration.notifyCodeConfigurationId is @required and its value in the recorded 200 response is the service-generated identifier (recorded behavior only; the model documents it as opaque).
  Emulator: 200 with `ncc-226c6a96d56bcbdc3` — again `ncc-` + 17 lowercase hex digits — reported as `value_mismatch` against the recorded shaped identifier. The later steps of that fixture (get/update/delete of the configuration) pass, so the emulator is internally consistent: what is wrong is the minted form itself, on every create, not the propagation of it.
  Why: the first thing a lifecycle client does with a created configuration is carry its identifier forward; an identifier in a form the service never issues makes that identifier unusable for anything that validates or recognizes it, and makes a recorded transcript unreplayable.
  Fix: same component as Cause 1 — the identifier mint in this service's state, used by the CreateNotifyCodeConfiguration handler. This cause is listed separately because it is a separate replay cluster and must be re-replayed on its own fixture.
  Traces: endusermessaging-notify-code-configuration-lifecycle#task#1.

Not covered by anything already filed: the only open endusermessaging issue is "CreateBrandProfile attributesCreated undercounts the service default attribute template", which is a different operation and a different member and does not cover these clusters. Neither cluster carried a `stub_path` or an `owned_by`.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; 113 steps, 108 passed, 5 mismatched, 2 divergence clusters, score 95.6%).

Cluster 1 — service endusermessaging, CreateNotifyCodeConfiguration, verdict mismatch, expected_status 200, actual_status 200, fixture endusermessaging-notify-code-configuration-channels-and-tags step task#1, affected_count 2:
  $.notifyCodeConfiguration.notifyCodeConfigurationId: value_mismatch (expected '<shaped-not-asserted>', got 'ncc-b2fc2cc4981192c98')
  $.notifyCodeConfiguration.notifyCodeConfigurationArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:end-user-messaging:us-west-2:000000000000:notify-code-configuration/ncc-b2fc2cc4981192c98')
  affected: endusermessaging-notify-code-configuration-channels-and-tags#task#1, endusermessaging-notify-code-configuration-validation-and-idempotency#task#2

Cluster 2 — service endusermessaging, CreateNotifyCodeConfiguration, verdict mismatch, expected_status 200, actual_status 200, fixture endusermessaging-notify-code-configuration-lifecycle step task#1, affected_count 1:
  $.notifyCodeConfiguration.notifyCodeConfigurationId: value_mismatch (expected '<shaped-not-asserted>', got 'ncc-226c6a96d56bcbdc3')

Expected (AWS): 200 with notifyCodeConfiguration.notifyCodeConfigurationId equal to the system-generated identifier in the form the recorded create response carries, and notifyCodeConfigurationArn equal to arn:aws:end-user-messaging:<region>:<account>:notify-code-configuration/<that identifier> (resource segment per the service's end-user-messaging arnNamespace). Actual (emulator): 200 with an identifier of the form 'ncc-' + 17 lowercase hex digits, and an ARN embedding it; both rejected against the recording.

Model evidence cited: smithy_query operation=CreateNotifyCodeConfiguration (output notifyCodeConfiguration @required; http POST /v1/notify-code-configurations, success 200); smithy_query shape=NotifyCodeConfiguration,NotifyCodeConfigurationId (notifyCodeConfigurationId @required @length 1..64 @pattern ^[A-Za-z0-9_-]+$; notifyCodeConfigurationArn -> AmazonResourceName @length 20..256 @pattern ^arn:[A-Za-z0-9_:/-]+$); smithy_query doc shape=NotifyCodeConfigurationIdOrArn ("Treat identifiers as opaque values and don't assume a length or format"); smithy_query service_info (arnNamespace/endpointPrefix end-user-messaging). No status or error-code divergence is involved: both the recording and the emulator answer 200.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture endusermessaging-notify-code-configuration-channels-and-tags, step task#1 — POST /v1/notify-code-configurations creating a notify code configuration with channel parameters and tags. The response is 200, but $.notifyCodeConfiguration.notifyCodeConfigurationId and $.notifyCodeConfiguration.notifyCodeConfigurationArn are reported as value_mismatch against the recorded response. The same cluster reproduces on endusermessaging-notify-code-configuration-validation-and-idempotency step task#2.
3. Cause 2: replay fixture endusermessaging-notify-code-configuration-lifecycle, step task#1 — the lifecycle create. The response is 200 and $.notifyCodeConfiguration.notifyCodeConfigurationId is reported as value_mismatch; the fixture's later get/update/delete steps pass, confirming the emulator propagates its own identifier consistently and that only the minted form diverges.
4. Compare the minted identifier against the recorded create response: the emulator emits 'ncc-' followed by 17 lowercase hexadecimal digits (e.g. ncc-b2fc2cc4981192c98, ncc-226c6a96d56bcbdc3 — the digits themselves are per-run), produced by the shared minted_id helper in this service's state.
5. After changing the mint, re-replay ALL THREE fixture steps named above (both clusters) — a fix verified on only one of them leaves the other cause unexercised.
