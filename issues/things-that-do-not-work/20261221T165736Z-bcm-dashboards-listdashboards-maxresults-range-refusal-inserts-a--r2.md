Issue-Source: trace-sweep-divergence
Issue-Trace: bcm-dashboards-list-dashboards-max-results-above-range-rejected
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bcm-dashboards-list-dashboards-max-results-above-range-rejected
Issue-Shape-Id: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Key: bcm-dashboards|ListDashboards|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Trace-Services: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Commit: a64118e26ca499ec9e987c19ba3a566129cb523c

# bcm-dashboards ListDashboards maxResults range refusal inserts a rejected-value clause AWS omits

> _Note: this issue was identified against the code base at commit `a64118e26ca499ec9e987c19ba3a566129cb523c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDashboards

## Description
The ValidationException the emulator raises for an out-of-range `maxResults` on ListDashboards is worded with an extra `Value '<n>'` clause that the service does not emit, so the refusal body diverges from AWS on the one field a client reads. 1 cause.

Cause 1 of 1: ListDashboards maxResults @range refusal message (fixture bcm-dashboards-list-dashboards-max-results-above-range-rejected, step task#1).
  AWS: Smithy: ListDashboards.maxResults targets MaxResults with @range min 1, max 100 and @default 20; the operation models ValidationException (client error, httpError 400). A page size above the ceiling is refused 400 ValidationException, and the recorded message for this service's range violation is the validation-framework sentence WITHOUT a value position: the fixed text is "<count> validation error detected: Value at '<memberPath>' failed to satisfy constraint: Member must have value less than or equal to <max>". Its variable parts are the error count, the member path taken from the request (`maxResults`), and the ceiling taken from the member's modelled @range max (100). The rejected value itself is NOT part of the template for this service — the recording omits it.
  Emulator: answers the right status (400) and error shape but words the message as "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100", inserting a `Value '<rejected>'` clause between the prefix and the member path.
  Why: a client that matches on the refusal text — a recorded-cassette matcher, a test asserting the service's refusal wording, or any code that parses the member path out of the sentence by position — sees a different sentence from the emulator than from AWS. Validation-surface tests pass against AWS and fail against the emulator even though the status, error code and member are right, and any consumer that strips the clause positionally reads the wrong member path.
  Fix: the ListDashboards input validation / ValidationException message formatter for this service — the place that renders the @range violation sentence. It must emit the member path and the modelled bound only, and must not interpolate the request's rejected value into the sentence for this service's range violations.
  Traces: bcm-dashboards-list-dashboards-max-results-above-range-rejected#task#1.

Not covered by the open bcm-dashboards issues: 20261022T215638Z-bcm-dashboards-dashboardname-pattern-unenforced-constraint-not-found.md concerns @pattern enforcement and not-found wording, and 20261217T032849Z-bcm-dashboards-responses-advertise-content-type-application-x.md / 20261219T065327Z-bcm-dashboards-responses-announce-content-type-application-x.md concern the response Content-Type media type, not the ValidationException text. Earlier issues on this same sentence (20261214T125153Z, 20261216T170432Z, 20261219T065327Z-bcm-dashboards-listdashboards-...) are RESOLVED and therefore do not cover this replay failure, which the current corpus still reproduces.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true, score 85.7%, 7 mismatched steps of 49):

fixture bcm-dashboards-list-dashboards-max-results-above-range-rejected, step task#1, operation ListDashboards, verdict mismatch:
  expected_status 400, actual_status 400
  detail: $.message: value_mismatch (expected "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100", got "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100")
  divergence_key: service=bcm-dashboards|ListDashboards|status=400->400|keys=$.message
  affected (1 step): bcm-dashboards-list-dashboards-max-results-above-range-rejected#task#1

Model evidence (smithy_query operation=ListDashboards on services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json): input member maxResults -> MaxResults, "range": {"min": 1, "max": 100}, "default": 20; errors include ValidationException (errorKind client, httpError 400).

Fixed vs variable text: fixed = "validation error detected: Value at '" ... "' failed to satisfy constraint: Member must have value less than or equal to "; variable = the error count, the member path from the request (maxResults), and the bound from the model (100). The string `101` in the emulator's message is a per-request value and must not appear at all.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture bcm-dashboards-list-dashboards-max-results-above-range-rejected, step task#1 — a signed ListDashboards call (X-Amz-Target AWSBCMDashboardsService.ListDashboards) whose body sets maxResults above the modelled ceiling of 100.
3. Read the 400 response body's `message` field: the emulator renders "Value '<rejected>' at 'maxResults' ..." where the recording has "Value at 'maxResults' ...".
4. After removing the rejected-value clause from this service's range-violation formatter, re-replay that fixture step and confirm the message matches the recording exactly, and that the other bcm-dashboards fixtures still pass.
