Issue-Source: trace-sweep-divergence
Issue-Trace: bcm-dashboards-list-dashboards-max-results-above-range-rejected
Issue-Step: task#1
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bcm-dashboards-list-dashboards-max-results-above-range-rejected
Issue-Shape-Id: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Key: bcm-dashboards|ListDashboards|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Trace-Services: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Commit: c43d329f1d4e4661e28d1dc54a9bb65cf72e1f46

# bcm-dashboards: ListDashboards maxResults @range ValidationException message echoes the rejected value AWS omits

> _Note: this issue was identified against the code base at commit `c43d329f1d4e4661e28d1dc54a9bb65cf72e1f46`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDashboards

## Description
One cause.

=== Cause 1 of 1: the @range constraint message for ListDashboards.maxResults is rendered in the value-echoing form instead of the valueless form this service uses for numeric range violations ===

AWS: Smithy (services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json) - ListDashboards.maxResults targets MaxResults, an integer with @range min 1 max 100 and @default 20; the operation models ValidationException (HTTP 400). A maxResults above the modeled maximum is refused with HTTP 400 and code ValidationException. Recorded behavior for the message: the service emits the constraint message WITHOUT a value position, i.e. the fixed text "1 validation error detected: Value at '<member>' failed to satisfy constraint: Member must have value less than or equal to <max>", whose only variable parts are the member path taken from the request ('maxResults') and the modeled bound (100). No rejected value is interpolated. (The value '101' in the recorded step is the request's input, not part of the template.)

Emulator: status 400 and code ValidationException are CORRECT, but the message is "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" - it inserts a "Value '<rejected value>' at" segment where the service emits a bare "Value at". The fixed text and the bound otherwise match; the divergence is exactly the interpolated value segment, which the emulator's generic numeric-range formatter adds for every @range violation.

Why: the constraint message is a requirement, not incidental text. Clients and test suites that string-compare or parse a ValidationException message for this service (to confirm which member was rejected, or to assert on the documented message) see an extra value segment and an off-by-one word order, so an exact-match assertion fails against the emulator even though the request was correctly refused. It also misleads a developer into believing this service echoes rejected numeric input in validation errors, which it does not.

Fix: the constraint-violation message formatter in this service's request-validation layer - for @range violations on numeric members it must render the valueless "Value at '<member>' failed to satisfy constraint: Member must have value less than or equal to <max>" form (and the symmetric "greater than or equal to <min>" for the lower bound), rather than reusing the value-echoing template. Note this is the OPPOSITE direction from the aggregate @length case already filed as cause 2 of open issue 20261022T215638Z-bcm-dashboards-dashboardname-pattern-unenforced-constraint-not-found.md (where the value position must be filled with the rejected list, not a placeholder): the two templates differ per constraint kind, so fixing one must not be done by collapsing both onto a single formatter path. That open behavioral issue does NOT cover this wire divergence - it names no ListDashboards/maxResults check and carries no replay key for this fixture step.

Traces: bcm-dashboards-list-dashboards-max-results-above-range-rejected#task#1 (ListDashboards, maxResults=101).

## Evidence
Corpus simparity-wire-aws-v1, fixture bcm-dashboards-list-dashboards-max-results-above-range-rejected, step task#1, verdict mismatch.

Expected status 400, actual status 400 (match). Error code ValidationException (match).

$.message: value_mismatch
  Expected: "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"
  Actual:   "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"

Fixed text of the expected message: "1 validation error detected: Value at '" + <member> + "' failed to satisfy constraint: Member must have value less than or equal to " + <max>. Variable parts: the member path from the request (maxResults) and the modeled upper bound from the Smithy @range trait (100). The emulator's extra "'101' " segment is the request's own input value and is not part of the template.

Model citation: Smithy ListDashboards.maxResults -> MaxResults, integer, @range {min: 1, max: 100}, @default 20; errors include ValidationException (httpError 400).

## Steps to Reproduce
1. Boot the emulator and point a botocore bcm-dashboards client at its endpoint.
2. Call list_dashboards(maxResults=101) (any value above the modeled maximum of 100 reproduces it; a value below 1 reproduces the symmetric lower-bound case).
3. Observe HTTP 400 / ValidationException (correct) with message "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100".
4. Expected: "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" - no value position.
5. Re-replay fixture bcm-dashboards-list-dashboards-max-results-above-range-rejected step task#1 to confirm.
