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
Issue-Commit: 33403ec241413a5f2f63c73077308028ee0221a9

# bcm-dashboards ListDashboards maxResults range refusal inserts a rejected-value clause AWS omits

> _Note: this issue was identified against the code base at commit `33403ec241413a5f2f63c73077308028ee0221a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDashboards

## Description
1 cause.

Cause 1 of 1: the ValidationException message for a maxResults @range violation on ListDashboards carries a quoted rejected value that the recorded AWS message does not contain (fixture bcm-dashboards-list-dashboards-max-results-above-range-rejected, step task#1).
  AWS: Smithy: ListDashboards.maxResults targets MaxResults, @range {min 1, max 100}, @default 20; the violation is reported as ValidationException (errorKind client, httpError 400). The recorded response is HTTP 400 with error code ValidationException and message:
    "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"
  Its FIXED text is `1 validation error detected: Value at '` ... `' failed to satisfy constraint: Member must have value less than or equal to ` — note there is no value token between `Value` and `at`. Its VARIABLE parts are the member path, taken from the request (`maxResults`), and the bound, taken from the model (@range max, `100`). The rejected value itself does not appear anywhere in the message: that is the rule this fixture records.
  Emulator: answers the same 400/ValidationException but renders the message as "1 validation error detected: Value '<rejected value>' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" — i.e. it inserts a `'<value>' ` clause after `Value` (in this replay, with the request's out-of-range maxResults filling it).
  Why: a client that matches on the refusal text — a test asserting the documented message, a log/alarm pattern, or any error-classification layer keyed on the message body — does not match, because the emulator's text has an extra quoted token in the middle of an otherwise fixed sentence. The status and error code are right, so the mismatch is invisible until the text is compared.
  Fix: the ListDashboards input validation's @range message renderer (the ValidationException message-formatting path for numeric range violations) — it must emit the `Value at '<member>'` form without interpolating the rejected value, while keeping the member path and the bound derived from the request and the model.
  Traces: bcm-dashboards-list-dashboards-max-results-above-range-rejected#task#1.

This message has oscillated repeatedly between the value-echoing and value-omitting forms (resolved issues 20261214T125153Z-bcm-dashboards-listdashboards-maxresults-range-validationexception-message-echoes.md and 20261216T170432Z-bcm-dashboards-listdashboards-maxresults-range-validationexception-message-drops.md are the two most recent, and neither covers this failure — a resolved issue never does). The recorded form in this corpus is the value-OMITTING one quoted above; fix it to that and re-replay the fixture rather than flipping the renderer again. Neither open bcm-dashboards issue covers it: 20261022T215638Z-bcm-dashboards-dashboardname-pattern-unenforced-constraint-not-found.md concerns @pattern enforcement and not-found wording, and 20261217T032849Z-bcm-dashboards-responses-advertise-content-type-application-x.md concerns the response media type.

## Evidence
Replay of trace set simparity-wire-aws-v1 (49 steps, 30 passed, 19 mismatched, score 61.2%, emulator_up true, bootstrap_signal false):

fixture bcm-dashboards-list-dashboards-max-results-above-range-rejected, step task#1, operation ListDashboards, verdict mismatch:
  expected_status 400, actual_status 400
  detail: $.message: value_mismatch (expected "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100", got "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100")
  divergence_key: service=bcm-dashboards|ListDashboards|status=400->400|keys=$.message
  affected (1): bcm-dashboards-list-dashboards-max-results-above-range-rejected#task#1

Only `$.message` diverges — the HTTP status (400) and the error code (ValidationException) already match.

Model evidence (smithy_query operation=ListDashboards on services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json): input member maxResults -> {"target": "MaxResults", "default": 20, "range": {"min": 1, "max": 100}}; errors include {"shape": "ValidationException", "errorKind": "client", "httpError": 400}. The `100` in the message is that @range max and the `maxResults` is the member path; the `'101'` in the emulator's text is the request value from this one recording filling a clause the template does not have.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture bcm-dashboards-list-dashboards-max-results-above-range-rejected, step task#1: a signed ListDashboards call (X-Amz-Target AWSBCMDashboardsService.ListDashboards) whose maxResults exceeds the modelled @range max of 100.
3. The emulator answers HTTP 400 ValidationException, as AWS does, but compare `$.message`: it reads "1 validation error detected: Value '<the rejected maxResults>' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" where the recording reads "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100".
4. Remove the interpolated `'<value>' ` clause from the numeric @range message renderer, keeping the member path and the bound, then re-replay bcm-dashboards-list-dashboards-max-results-above-range-rejected#task#1 and confirm `$.message` matches exactly.
