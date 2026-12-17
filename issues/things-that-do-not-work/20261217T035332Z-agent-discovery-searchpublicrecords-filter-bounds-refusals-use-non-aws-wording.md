Issue-Source: trace-sweep-divergence
Issue-Trace: agent-discovery-public-record-search-filter-bounds
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: agent-discovery-public-record-search-filter-bounds agent-discovery-search-public-records-request-bounds
Issue-Shape-Id: com.amazonaws.agentdiscovery#BelfryGlobalDP
Issue-Key: agent-discovery|SearchPublicRecords|4xx->4xx|$.message
Issue-Key: agent-discovery|SearchPublicRecords|2xx->4xx|$.records
Issue-Key: agent-discovery|SearchPublicRecords|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.agentdiscovery#BelfryGlobalDP
Issue-Trace-Services: com.amazonaws.agentdiscovery#BelfryGlobalDP
Issue-Commit: c9cb1dd612a8898acebccefc8a3333dbbdf5a958

# SearchPublicRecords filter-bounds refusals use non-AWS wording and reject a request AWS accepts

> _Note: this issue was identified against the code base at commit `c9cb1dd612a8898acebccefc8a3333dbbdf5a958`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchPublicRecords

## Description
Two causes in this bundle, both in SearchPublicRecords' `filters` bounds enforcement for the agent-discovery service. Close BOTH before submitting.

Cause 1 of 2: the ValidationException message for a filter expression that breaks a documented `filters` bound is worded by the emulator, not by AWS (fixture agent-discovery-public-record-search-filter-bounds, step task#3; cluster of 10 steps across both filter-bounds fixtures).
  AWS: Smithy model services/service-com-amazonaws-agentdiscovery-belfryglobaldp/smithy-model/com-amazonaws-agentdiscovery-belfryglobaldp.json — SearchPublicRecordsRequest$filters (document SearchFilterExpression) documents the grammar and its limits: "at most 10 conditions, `$in` takes 1-25 values, values are strings of 1-512 characters, and `{}` is invalid. A `document` can't carry `@length`, so the service enforces these and answers a filter past them with a ValidationException, as Agent Registry does." The operation models ValidationException @httpError 400 with members `message` (errorMessage) and `errorCode` (ArdErrorCode, here INVALID_ARGUMENT). The recorded 400 body words the `$in` arity refusal as:
    "$in on 'identifier' takes an array of 1-25 values."
  Fixed text of that message class: "<operator> on '<field>' takes an array of <min>-<max> values." — the operator token ($in), the field the condition names (here 'identifier', quoted with single quotes) and the documented bounds (1-25) are the variable parts, taken from the request and from the documented limit. There is NO `filters: ` prefix and NO received-count suffix.
  Emulator: same status 400, but $.message is "filters: $in takes between 1 and 25 values, got 26." — it prefixes the member name (`filter_refusal` formats "filters: {message}"), re-words "takes an array of 1-25 values" as "takes between 1 and 25 values", drops the field the condition was on entirely, and appends the received count. The same rewording applies to the other bound refusals in this cluster (condition count, value length, grammar terms), which all flow through the same formatter.
  Why: the message is part of the contract for an error class. A client that matches, logs or surfaces the refusal reason sees text AWS never emits, cannot tell WHICH field's condition broke the bound (the emulator omits it, so a multi-condition filter gives the caller no way to locate the offending term), and any test or support tooling asserting AWS's wording fails against the emulator.
  Fix: SearchPublicRecords' validation/refusal formatting — the `filter_refusal` helper and the message strings in the `Filter` walk (`in_operands`, `text_operand`, the condition/branch arms) must emit AWS's per-rule wording, including the field name, and must not prefix the member name or append the received count.
  Traces: agent-discovery-public-record-search-filter-bounds#task#3 (representative), plus task#5, task#7, task#8, task#9 of that fixture and task#3, task#4, task#5, task#7, task#8 of agent-discovery-search-public-records-request-bounds.

Cause 2 of 2: a request inside the documented bounds is REFUSED instead of answered (fixture agent-discovery-search-public-records-request-bounds, step task#6).
  AWS: recorded behavior — the recording answers this request HTTP 200 with body `{"records": []}`. That is consistent with the model: SearchPublicRecordsResponse$records is @required, so a search matching nothing serializes an empty list rather than omitting the member, and the documented `filters` limits are inclusive ("at most 10 conditions", "`$in` takes 1-25 values", "values are strings of 1-512 characters"), so an expression AT a bound is admitted and simply matches no record.
  Emulator: HTTP 400 (a ValidationException) and no `records` member at all — the replay reports `status: expected 200, got 400` and `$.records: missing (expected [], got None)`.
  Hypothesis: the request sits at an inclusive boundary of the filter grammar (or replays a page token for these criteria) and the emulator's walk refuses it rather than admitting it; the operation's only 400 paths are `page_size`, `validate_filter`/`filter_refusal` and `resume_offset`, so one of those is stricter than the documented rule. The model and the recording state only that the request is valid and returns an empty result set.
  Why: a caller that narrows a search with a filter at the documented limit gets a hard client error instead of an empty page. Because ValidationException is non-retryable, a legitimate query fails permanently, and a paginating client that expected the @required `records` member sees a body without it.
  Fix: SearchPublicRecords' request validation — the bound comparisons in the `filters` walk (validate_filter / Filter::expression / in_operands / text_operand) and the `nextToken` criteria binding in `resume_offset` must admit every value the documented limits admit, so only out-of-bound requests reach the refusal path.
  Traces: agent-discovery-search-public-records-request-bounds#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 17 steps, 6 passed, 11 mismatched, score 35.3%):

Cause 1 — fixture agent-discovery-public-record-search-filter-bounds, step task#3, operation SearchPublicRecords, verdict mismatch, expected_status 400, actual_status 400:
  detail: $.message: value_mismatch (expected "$in on 'identifier' takes an array of 1-25 values.", got 'filters: $in takes between 1 and 25 values, got 26.')
  divergence_key: service=agent-discovery|SearchPublicRecords|status=400->400|keys=$.message
  affected (10): agent-discovery-public-record-search-filter-bounds#task#3, #task#5, #task#7, #task#8, #task#9; agent-discovery-search-public-records-request-bounds#task#3, #task#4, #task#5, #task#7, #task#8
  Emulator source of the wording: services/service-com-amazonaws-agentdiscovery-belfryglobaldp/src/ops/search_public_records.rs — `filter_refusal` formats "filters: {message}" (line ~273) and `in_operands` formats "$in takes between 1 and 25 values, got N." (lines ~526-531).

Cause 2 — fixture agent-discovery-search-public-records-request-bounds, step task#6, operation SearchPublicRecords, verdict mismatch, expected_status 200, actual_status 400:
  detail: status: expected 200, got 400\n$.records: missing (expected [], got None)
  divergence_key: service=agent-discovery|SearchPublicRecords|status=200->400|keys=$.records,status
  affected (1): agent-discovery-search-public-records-request-bounds#task#6

Model citations: smithy_query(query="doc", shape="SearchPublicRecordsRequest", member="filters") — documented limits "at most 10 conditions, `$in` takes 1-25 values, values are strings of 1-512 characters, and `{}` is invalid ... answers a filter past them with a ValidationException"; smithy_query(query="closure", operation="SearchPublicRecords") — ValidationException @httpError 400 {message, errorCode:ArdErrorCode}, SearchPublicRecordsResponse$records @required, http POST /records/search, success 200.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay agent-discovery-public-record-search-filter-bounds step task#3 — POST /records/search (SearchPublicRecords) with a `filters` expression whose `$in` on the `identifier` field carries 26 values (one past the documented maximum of 25). Expected: 400 ValidationException whose message is "$in on 'identifier' takes an array of 1-25 values." Actual: 400 whose message is "filters: $in takes between 1 and 25 values, got 26." The same divergence reproduces on the other nine steps of the cluster, which exercise the other documented filter bounds.
3. Cause 2: replay agent-discovery-search-public-records-request-bounds step task#6 — the request in that step sits inside the documented bounds. Expected: 200 with body {"records": []}. Actual: 400 with no `records` member.
