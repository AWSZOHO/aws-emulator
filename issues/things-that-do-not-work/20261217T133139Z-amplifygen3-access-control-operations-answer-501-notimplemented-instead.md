Issue-Source: trace-sweep-divergence
Issue-Trace: amplifygen3-app-subresource-refusals
Issue-Step: task#14
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifygen3-app-subresource-refusals amplifygen3-environment-access-control-disable-and-list amplifygen3-environment-update-and-runtime-refusals amplifygen3-undeployed-environment-alias-and-access-control-refusals
Issue-Shape-Id: com.amazonaws.amplifygen3#Omega
Issue-Key: amplifygen3|GetAccessControl|4xx->5xx|$.message
Issue-Key: amplifygen3|GetAccessControl|4xx->5xx|$headers.x-amzn-errortype
Issue-Key: amplifygen3|GetAccessControl|4xx->5xx|status
Issue-Key: amplifygen3|ListAccessControls|2xx->5xx|$.AccessControls
Issue-Key: amplifygen3|ListAccessControls|2xx->5xx|status
Issue-Key: amplifygen3|ListAccessControls|4xx->5xx|$.message
Issue-Key: amplifygen3|ListAccessControls|4xx->5xx|$headers.x-amzn-errortype
Issue-Key: amplifygen3|ListAccessControls|4xx->5xx|status
Issue-Key: amplifygen3|UpdateAccessControl|4xx->5xx|$.message
Issue-Key: amplifygen3|UpdateAccessControl|4xx->5xx|$headers.x-amzn-errortype
Issue-Key: amplifygen3|UpdateAccessControl|4xx->5xx|status
Issue-Finder-Service: com.amazonaws.amplifygen3#Omega
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega
Issue-Commit: 84dc49e2eb2c2948db3395b7c959c648082e3ae4

# amplifygen3 access control operations answer 501 NotImplemented instead of modeled responses

> _Note: this issue was identified against the code base at commit `84dc49e2eb2c2948db3395b7c959c648082e3ae4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAccessControl

## Description
The emulator answers the three environment access-control operations with HTTP 501 and x-amzn-errortype NotImplemented, a status and error type this service does not model at all. AWS answers each with a modeled success or a modeled refusal. Note: these clusters carry NO stub_path in the replay report - they are not covered by a scaffold-stub issue - and no open issue owns their replay keys.

Cause 1 of 4 - GetAccessControl on an environment with access control not enabled (fixture amplifygen3-app-subresource-refusals, step task#14).
AWS: Smithy services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json - GetAccessControl, GET /apps/{AppName}/environments/{EnvironmentName}/access-control, output {AppName, EnvironmentName, ProviderType, Scope, Rule, Status (@required), StatusReason, EnabledAt, UpdatedAt}, errors AccessDenied(403) / InternalServer(500) / ResourceNotFound(404) / Throttling(429) / Validation(400) - 501 is not among them. Recorded response: HTTP 404 with message "Access control is not enabled on environment '<environmentName>' in app '<appName>'." Fixed text: "Access control is not enabled on environment '", "' in app '", "'."; variable parts are the environment and app names from the request path.
Emulator: HTTP 501, x-amzn-errortype NotImplemented, message "operation GET /apps/<app>/environments/<env>/access-control is not implemented in this emulator".

Cause 2 of 4 - ListAccessControls on an app with no access controls (fixture amplifygen3-app-subresource-refusals, step task#15).
AWS: ListAccessControls, GET /apps/{AppName}/access-controls, output {AccessControls (@required, list), NextToken}, paginated. Recorded response: HTTP 200 with AccessControls as an EMPTY list - the member is @required, so it is present even when the app has none.
Emulator: HTTP 501 / NotImplemented; $.AccessControls absent entirely.

Cause 3 of 4 - ListAccessControls on an unknown app (fixture amplifygen3-environment-access-control-disable-and-list, step task#15).
AWS: the operation models ResourceNotFoundException httpError 404; recorded response is 404 with the service's unknown-app message "App with name '<appName>' not found".
Emulator: HTTP 501 / NotImplemented.

Cause 4 of 4 - UpdateAccessControl on an environment with access control not enabled (fixture amplifygen3-undeployed-environment-alias-and-access-control-refusals, step task#10).
AWS: UpdateAccessControl, PATCH /apps/{AppName}/environments/{EnvironmentName}/access-control, output {Status (@required), StatusReason}, models ResourceNotFoundException 404. Recorded response: HTTP 404 with "Access control is not enabled on environment '<environmentName>' in app '<appName>'."
Emulator: HTTP 501 / NotImplemented.

Why: 501 is not in any of these operations' modeled error sets, so an AWS SDK cannot map it to a typed exception and surfaces it as an unknown/unmodeled error - retry and error-handling policies keyed on ResourceNotFoundException or on a successful empty list never fire. A caller that lists an app's access controls to decide whether to create one gets an exception instead of the empty list AWS returns, so a perfectly ordinary "none configured yet" path aborts. A caller probing whether access control is enabled on an environment cannot distinguish "not enabled" from "service broken".

Fix: the GetAccessControl, ListAccessControls and UpdateAccessControl handlers plus the access-control state they read - route all three to real handlers instead of the emulator's not-implemented fallback: ListAccessControls must return 200 with an empty AccessControls list for a known app and 404 with the unknown-app message for an unknown one; GetAccessControl and UpdateAccessControl must return 404 with the "Access control is not enabled on environment ... in app ..." message when the environment has no access control.

Traces: amplifygen3-app-subresource-refusals#task#14 (cluster also covers amplifygen3-environment-access-control-disable-and-list#task#10 and #task#12, amplifygen3-environment-update-and-runtime-refusals#task#13, amplifygen3-undeployed-environment-alias-and-access-control-refusals#task#9); amplifygen3-app-subresource-refusals#task#15 (also amplifygen3-environment-access-control-disable-and-list#task#9 and #task#13); amplifygen3-environment-access-control-disable-and-list#task#15; amplifygen3-undeployed-environment-alias-and-access-control-refusals#task#10.

## Evidence
Replay verdict: mismatch on all 4 clusters; the status itself diverges in every one.

Cause 1 (GetAccessControl, amplifygen3-app-subresource-refusals#task#14), 5 affected steps:
  status: expected 404, got 501
  $.message: expected "Access control is not enabled on environment '<env>' in app '<app>'.", got "operation GET /apps/<app>/environments/<env>/access-control is not implemented in this emulator"
  $headers.x-amzn-errortype: expected a modeled error type, got 'NotImplemented'

Cause 2 (ListAccessControls, amplifygen3-app-subresource-refusals#task#15), 3 affected steps:
  status: expected 200, got 501
  $.AccessControls: missing (expected [], got None)

Cause 3 (ListAccessControls, amplifygen3-environment-access-control-disable-and-list#task#15):
  status: expected 404, got 501
  $.message: expected "App with name '<appName>' not found", got "operation GET /apps/<app>/access-controls is not implemented in this emulator"
  $headers.x-amzn-errortype: got 'NotImplemented'

Cause 4 (UpdateAccessControl, amplifygen3-undeployed-environment-alias-and-access-control-refusals#task#10):
  status: expected 404, got 501
  $.message: expected "Access control is not enabled on environment '<env>' in app '<app>'.", got "operation PATCH /apps/<app>/environments/<env>/access-control is not implemented in this emulator"
  $headers.x-amzn-errortype: got 'NotImplemented'

The generated app names and the environment name in the recordings are per-run and only fill the message's variable slots; the requirement is the status, the error type and the message template.

Neither stub_path nor owned_by is set on any of these clusters, so none is covered by an existing scaffold-stub issue.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Cause 1: CreateApp, then GET /apps/<app>/environments/<env>/access-control for an environment on which access control was never enabled (fixture amplifygen3-app-subresource-refusals, step task#14). Expect 404 with the "Access control is not enabled..." message; the emulator answers 501/NotImplemented.
3. Cause 2: GET /apps/<app>/access-controls for an app with none configured (same fixture, step task#15). Expect 200 with AccessControls=[]; the emulator answers 501.
4. Cause 3: GET /apps/<unknownApp>/access-controls (fixture amplifygen3-environment-access-control-disable-and-list, step task#15). Expect 404 with the unknown-app message; the emulator answers 501.
5. Cause 4: PATCH /apps/<app>/environments/<env>/access-control on an environment without access control (fixture amplifygen3-undeployed-environment-alias-and-access-control-refusals, step task#10). Expect 404; the emulator answers 501.
6. Inspect the x-amzn-errortype header in 2-5: it is 'NotImplemented', which none of these operations model.
