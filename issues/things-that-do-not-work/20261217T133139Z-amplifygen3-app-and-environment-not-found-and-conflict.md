Issue-Source: trace-sweep-divergence
Issue-Trace: amplifygen3-app-create-read-list-delete
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifygen3-app-create-read-list-delete amplifygen3-app-tag-untag-and-list amplifygen3-branch-refusals-in-own-environment amplifygen3-cache-operations-refused-without-deployment amplifygen3-domain-association-unknown-domain-own-app amplifygen3-environment-variables-and-app-tags amplifygen3-frontend-only-app-backend-operations amplifygen3-list-environment-aliases amplifygen3-undeployed-environment-alias-and-access-control-refusals amplifygen3-unknown-name-refusals amplifygen3-update-app-build-config amplifygen3-app-default-environments-and-tags amplifygen3-frontend-app-default-environments-read-and-delete
Issue-Shape-Id: com.amazonaws.amplifygen3#Omega
Issue-Key: amplifygen3|GetApp|4xx->4xx|$.message
Issue-Key: amplifygen3|DeleteApp|4xx->4xx|$.message
Issue-Key: amplifygen3|GetEnvironment|4xx->4xx|$.message
Issue-Key: amplifygen3|CreateEnvironment|4xx->4xx|$.message
Issue-Related: 20261217T133139Z-amplifygen3-validation-messages-render-constraint-values-incorrectly-for.md
Issue-Finder-Service: com.amazonaws.amplifygen3#Omega
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega
Issue-Commit: 84dc49e2eb2c2948db3395b7c959c648082e3ae4

# amplifygen3 app and environment not-found and conflict messages use non-AWS wording

> _Note: this issue was identified against the code base at commit `84dc49e2eb2c2948db3395b7c959c648082e3ae4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetApp

## Description
The emulator's ResourceNotFoundException and ConflictException bodies carry prose of its own invention instead of AWS's message wording. The HTTP status (404 / 409) and the error type are correct in every cause; the $.message text is not, and an error message is a requirement.

AWS's message templates for this service, as the recorded responses show them:
  - unknown app:         "App with name '<appName>' not found"
  - unknown environment: "Environment with name '<environmentName>' not found in app '<appName>'"
  - duplicate app:       "App with name '<appName>' already exists"
Fixed text: "App with name '", "' not found", "' already exists", "Environment with name '", "' not found in app '", "'". Variable parts: <appName> and <environmentName> are the names taken from the request path/body. The particular generated names in the recordings are per-run and only fill those slots.

Cause 1 of 5 - GetApp on an unknown app (fixture amplifygen3-app-create-read-list-delete, step task#8).
AWS: Smithy services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json - GetApp (GET /apps/{AppName}) models ResourceNotFoundException with httpError 404. Recorded 404 message: "App with name '<appName>' not found".
Emulator: 404 with "There is no app named <appName> in this account."

Cause 2 of 5 - DeleteApp on an unknown app (fixture amplifygen3-app-create-read-list-delete, step task#11). Same template; emulator emits the same "There is no app named ... in this account." prose.

Cause 3 of 5 - CreateApp with a name that already exists (fixture amplifygen3-app-create-read-list-delete, step task#5).
AWS: CreateApp (POST /apps) models ConflictException with httpError 409. Recorded 409 message: "App with name '<appName>' already exists".
Emulator: 409 with "There is already an app named <appName> in this account."

Cause 4 of 5 - GetEnvironment on an unknown environment of a known app (fixture amplifygen3-app-default-environments-and-tags, step task#12).
AWS: GetEnvironment (GET /apps/{AppName}/environments/{EnvironmentName}) models ResourceNotFoundException httpError 404. Recorded 404 message: "Environment with name '<environmentName>' not found in app '<appName>'".
Emulator: 404 with "The app <appName> has no environment named <environmentName>."

Cause 5 of 5 - CreateEnvironment under an unknown app (fixture amplifygen3-frontend-app-default-environments-read-and-delete, step task#13).
AWS: CreateEnvironment resolves the parent app first and refuses 404 with the unknown-app template "App with name '<appName>' not found".
Emulator: 404 with "There is no app named <appName> in this account."

Why: a client that surfaces, logs, or matches on the error message sees text AWS never emits. Error-handling code that keys on message substrings (a common pattern where the error type alone is too coarse - e.g. distinguishing an unknown APP from an unknown ENVIRONMENT, which both arrive as ResourceNotFoundException) cannot tell the two apart from the emulator's wording, and golden-file/message assertions fail.

Fix: the error-construction sites for these refusals - the not-found and conflict paths in the GetApp / DeleteApp / CreateApp / GetEnvironment / CreateEnvironment handlers, or better the shared app/environment lookup helper they call - so the message is built from AWS's template with the requested name interpolated.

Traces: amplifygen3-app-create-read-list-delete#task#8 (cluster also covers #task#10, amplifygen3-app-tag-untag-and-list#task#13, amplifygen3-branch-refusals-in-own-environment#task#15, amplifygen3-cache-operations-refused-without-deployment#task#14, amplifygen3-domain-association-unknown-domain-own-app#task#10, amplifygen3-environment-variables-and-app-tags#task#18, amplifygen3-frontend-only-app-backend-operations#task#9, amplifygen3-list-environment-aliases#task#10, amplifygen3-undeployed-environment-alias-and-access-control-refusals#task#12, amplifygen3-unknown-name-refusals#task#13, amplifygen3-update-app-build-config#task#12); amplifygen3-app-create-read-list-delete#task#11; amplifygen3-app-create-read-list-delete#task#5; amplifygen3-app-default-environments-and-tags#task#12 (also #task#15, amplifygen3-frontend-app-default-environments-read-and-delete#task#9); amplifygen3-frontend-app-default-environments-read-and-delete#task#13.

## Evidence
Replay verdict: mismatch on all 5 clusters; expected_status == actual_status in every one (404, 404, 409, 404, 404), so only $.message diverges.

Cause 1 (GetApp, amplifygen3-app-create-read-list-delete#task#8), 12 affected steps:
  expected: "App with name '<appName>' not found"
  actual:   "There is no app named <appName> in this account."

Cause 2 (DeleteApp, amplifygen3-app-create-read-list-delete#task#11):
  expected: "App with name '<appName>' not found"
  actual:   "There is no app named <appName> in this account."

Cause 3 (CreateApp, amplifygen3-app-create-read-list-delete#task#5), status 409 both sides:
  expected: "App with name '<appName>' already exists"
  actual:   "There is already an app named <appName> in this account."

Cause 4 (GetEnvironment, amplifygen3-app-default-environments-and-tags#task#12), 3 affected steps:
  expected: "Environment with name '<environmentName>' not found in app '<appName>'"
  actual:   "The app <appName> has no environment named <environmentName>."

Cause 5 (CreateEnvironment, amplifygen3-frontend-app-default-environments-read-and-delete#task#13):
  expected: "App with name '<appName>' not found"
  actual:   "There is no app named <appName> in this account."

Fixed vs variable: the quoting style, the words "App with name", "Environment with name", "not found", "not found in app" and "already exists" are AWS's fixed text; the app and environment NAMES are the variable parts and are taken from the request - the emulator interpolates the right names into the wrong template, and additionally drops AWS's single quotes and adds a trailing period AWS does not emit.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Cause 1: GET /apps/<name> for an app that was never created (fixture amplifygen3-app-create-read-list-delete, step task#8). Status is 404 (correct); read $.message.
3. Cause 2: DELETE /apps/<name> for an app already deleted (same fixture, step task#11).
4. Cause 3: CreateApp twice with the same AppName (same fixture, step task#5). Status 409 (correct); read $.message.
5. Cause 4: GET /apps/<existingApp>/environments/<unknownEnv> (fixture amplifygen3-app-default-environments-and-tags, step task#12).
6. Cause 5: CreateEnvironment under an app name that does not exist (fixture amplifygen3-frontend-app-default-environments-read-and-delete, step task#13).
7. In each case the status and error type match the recording and only the message prose differs.
