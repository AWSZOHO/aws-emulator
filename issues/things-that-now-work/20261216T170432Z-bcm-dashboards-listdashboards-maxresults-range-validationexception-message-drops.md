Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bcm-dashboards.list-dashboards-max-results-out-of-range-rejected
Issue-Shape-Id: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Key: bcm-dashboards.list-dashboards-max-results-out-of-range-rejected|run#4|AssertionError|assert message == (
Issue-Finder-Service: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Trace-Services: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Commit: d0da2e2f3b841c46bc3322f00b0a16674373125c

# bcm-dashboards: ListDashboards maxResults @range ValidationException message drops the rejected-value clause AWS emits before the member path

> _Note: this issue was identified against the code base at commit `d0da2e2f3b841c46bc3322f00b0a16674373125c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDashboards

## Description
One cause.

=== Cause 1 of 1: the @range refusal message for ListDashboards.maxResults is rendered in the valueless form, omitting the "Value '<rejected value>' at" clause AWS emits ===

AWS: Smithy (services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json) — ListDashboards.maxResults targets MaxResults, an integer with @range {min: 1, max: 100} and @default 20; ListDashboards models ValidationException with httpError 400. A maxResults outside the modelled range is refused with HTTP 400 / code ValidationException, and the message is AWS's standard constraint-violation template, which carries a value position: fixed text "1 validation error detected: Value '" + <rejected value> + "' at '" + <member path> + "' failed to satisfy constraint: Member must have value less than or equal to " + <modelled max>. The variable parts are the value taken from the request, the member path taken from the request ('maxResults') and the bound taken from the model (100); the symmetric lower-bound wording is "Member must have value greater than or equal to <min>". Only the fixed text is the requirement — the particular number in any one run fills the template.

Emulator: HTTP 400 and code ValidationException are CORRECT, but the message is "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" — the "Value '<rejected value>' at" clause is collapsed to a bare "Value at", so the rejected input never appears. Observed by replaying list_dashboards(maxResults=101); the in-range positive control list_dashboards(maxResults=100) still succeeds, so only the message text diverges.

Why: the constraint message is part of the contract. A client (or a test harness) that parses or exact-matches a ValidationException message to report which member and which value were rejected gets a message that names no value, so it cannot echo the offending input back to the user, and an exact-match assertion against AWS's documented wording fails even though the request was correctly refused.

Fix: the constraint-violation message formatter in this service's request-validation layer — for @range violations on numeric input members it must render the value-echoing form "Value '<value>' at '<member>' failed to satisfy constraint: Member must have value less than or equal to <max>" (and the symmetric greater-than-or-equal form for the lower bound), interpolating the value from the request and the bound from the Smithy @range trait.

Note on already-filed issues: open issue 20261214T125153Z-bcm-dashboards-listdashboards-maxresults-range-validationexception-message-echoes.md describes this same message in the OPPOSITE direction (it asks for the valueless form and was grounded in a wire recording, not in this behavioral check); it does not cover this check and names no behavioral check id. Several closed issues (20261207T181254Z-...-omits-the--r3.md, 20261201T071225Z-...-omits.md, 20261113T142527Z-...-drops-the-rejected.md) claimed to fix exactly this direction, so the emulator has been flipped back and forth between the two templates; this behavioral check is the deterministic ground truth for the required wording and the formatter should be settled on the value-echoing form.

Traces: bcm-dashboards.list-dashboards-max-results-out-of-range-rejected (ListDashboards, maxResults=101).

## Evidence
Suite simparity-behavioral-aws-v1, check bcm-dashboards.list-dashboards-max-results-out-of-range-rejected, verdict mismatch.

Assertion that failed (check_bcm_dashboards_list_dashboards_max_results_out_of_range_rejected.py line 19):
  Expected message: "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"
  Actual message:   "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"

HTTP status 400 and error code ValidationException match; the divergence is confined to the message's missing "'101' " value clause between "Value" and "at".

Fixed text of the required message: "1 validation error detected: Value '" + <value> + "' at '" + <member> + "' failed to satisfy constraint: Member must have value less than or equal to " + <max>. Variable parts: the rejected value and the member path, both from the request, and the upper bound from the model. 101 and maxResults are this run's values, not part of the template.

Model citation: Smithy ListDashboards.maxResults -> MaxResults, integer, @range {min: 1, max: 100}, @default 20; errors include ValidationException (httpError 400).

## Steps to Reproduce
1. Boot the emulator and point a botocore bcm-dashboards client at its endpoint.
2. Call list_dashboards(maxResults=101) (any value above 100 reproduces it; any value below 1 reproduces the symmetric lower-bound case).
3. Observe HTTP 400 / ValidationException (correct) with message "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100".
4. Expected message: "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100".
5. Positive control: list_dashboards(maxResults=100) returns a response containing a 'dashboards' key (this still passes).
6. Re-replay behavioral check bcm-dashboards.list-dashboards-max-results-out-of-range-rejected to confirm the fix.
