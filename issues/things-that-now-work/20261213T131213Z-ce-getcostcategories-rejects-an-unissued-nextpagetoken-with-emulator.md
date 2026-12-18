Issue-Source: trace-sweep-divergence
Issue-Trace: cost-explorer-cost-categories-request-validation
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cost-explorer-cost-categories-request-validation
Issue-Shape-Id: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Key: ce|GetCostCategories|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Trace-Services: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Commit: eef3ff66614dfcae5a8301dbb202c4b3e9dcee84

# ce GetCostCategories rejects an unissued NextPageToken with emulator-authored "Provided token is invalid"

> _Note: this issue was identified against the code base at commit `eef3ff66614dfcae5a8301dbb202c4b3e9dcee84`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCostCategories

## Description
Cause 1 of 1: GetCostCategories refuses a NextPageToken it never issued with the wrong message text.

AWS: Cost Explorer models InvalidNextTokenException for GetCostCategories (Smithy: GetCostCategories errors include InvalidNextTokenException, errorKind client, httpError 400 defaulted; member Message -> ErrorMessage; doc "The pagination token is invalid. Try again without a pagination token."). The Smithy model does not state the on-wire sentence, so the requirement for the sentence is recorded behavior only: the recording shows HTTP 400 with the error body member $.Message carrying exactly "NextPageToken is invalid". That sentence is entirely FIXED text — it names the modeled input member (NextPageToken) and interpolates nothing from the request or from emulator state, so there is no variable part to fill in from a run.

Emulator: for the same request it answers HTTP 400 (status matches) but serializes $.Message as "Provided token is invalid" — a different, emulator-authored sentence that neither names the NextPageToken member nor matches AWS's wording. Replay reports: `$.Message: value_mismatch (expected 'NextPageToken is invalid', got 'Provided token is invalid')`.

Why: the error message is part of the contract. A client that branches on, logs, or asserts against the refusal text for an expired/garbled pagination cursor (pagination wrappers and test suites commonly match the member name in the sentence to decide which token to drop) sees a sentence AWS never emits, so the retry-without-a-token path the exception documents is not recognised and the condition surfaces as an unclassified 400.

Fix: the GetCostCategories handler's pagination-token validation in the cost-explorer service crate — the place where an unrecognised NextPageToken is turned into InvalidNextTokenException. It must emit AWS's fixed sentence "NextPageToken is invalid" for this error class rather than a generic token-refusal string shared with other paginated operations. Status (400) and the error shape are already correct; only the message text needs to change.

Traces: cost-explorer-cost-categories-request-validation#task#3 (GetCostCategories, expected_status 400, actual_status 400, verdict mismatch).

Related but NOT covering this: the open ce issues 20261209T104329Z-ce-validationexception-quotes-the-smithy-pattern-verbatim-instead.md and 20261212T094650Z-ce-cost-query-enum-refusals-diverge-dimension-value.md own the ValidationException pattern/enum wording clusters; neither carries this pagination-token refusal or its replay key.

## Evidence
Fixture cost-explorer-cost-categories-request-validation, step task#3, operation GetCostCategories.
Expected (recorded AWS): HTTP 400, body member $.Message = "NextPageToken is invalid".
Actual (emulator): HTTP 400, body member $.Message = "Provided token is invalid".
Replay detail: `$.Message: value_mismatch (expected 'NextPageToken is invalid', got 'Provided token is invalid')`.
Divergence key: service=ce|GetCostCategories|status=400->400|keys=$.Message. verdict=mismatch, affected_count=1, stub_path empty, owned_by empty.
Smithy (services/service-com-amazonaws-costexplorer-awsinsightsindexservice): GetCostCategories.errors includes InvalidNextTokenException (client, 400, member Message: ErrorMessage); input member NextPageToken @length 0..8192.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture cost-explorer-cost-categories-request-validation, step task#3: call Cost Explorer GetCostCategories with a required TimePeriod and a NextPageToken value this emulator never issued.
3. Observe the response: status is 400 as expected, but the JSON error body's Message member reads "Provided token is invalid" where the recording has "NextPageToken is invalid".
