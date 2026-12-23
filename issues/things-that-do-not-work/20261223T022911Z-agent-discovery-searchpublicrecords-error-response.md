Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.agentdiscovery#BelfryGlobalDP
Issue-Commit: d7cded29d8a974474a906be6eb2cbfdc33245c06

# A modelled-constraint refusal answers a ValidationException body with no errorCode, while every handler-raised refusal carries one

_Filed: 2026-12-23T02:29:11Z_
_Operation: SearchPublicRecords | Class: error-response_

> _Note: this issue was identified against the code base at commit `d7cded29d8a974474a906be6eb2cbfdc33245c06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states — in the model's own words and in its own state module — that `errorCode` is a required member of every error body this surface serializes, and it has one helper (`crate::state::invalid_argument`) that sets it. Every refusal the HANDLER raises goes through that helper and carries `errorCode: INVALID_ARGUMENT` (the filter-grammar refusals, the restated `maxResults` bound), and the server-error path does the same through `store_unavailable()` with `INTERNAL_ERROR`.

The refusal path for a MODELLED input constraint does not. `src/service/validation.rs::refused` is the service's `override_refusal` seam, and the only thing it can hand back is `smithy_server_runtime::Refused`, which carries exactly two fields — `code` and `message`. There is no third field for `errorCode`, and nothing else on that path supplies one. So a request refused by the boundary walk — `maxResults: 101`, `maxResults: 0`, `nextToken: ""`, a `query` of 1025 characters — answers a 400 whose body is `__type` + `message` and NOTHING else, while the very next request, refused one line later inside `handle` for an out-of-grammar `filters`, answers the same status and the same `__type` WITH `errorCode: INVALID_ARGUMENT`.

One service therefore serializes two different shapes of `ValidationException` depending on which side of the boundary walk refused the request, and the half that omits the member is the half the crate's own comment says must carry it. The crate's own tests show the split: the filter/handler refusal tests assert `errorCode`, the boundary-refusal test asserts only `__type` and `message`, so nothing pins the omission as intentional.

## Evidence

The rule, from the model — smithy_query(query="doc", shape="ValidationException"): "Thrown when a request fails input validation. <p>`errorCode` carries ARD's Appendix B code, `INVALID_ARGUMENT`, which ARD's OpenAPI makes a required member of every error body on the ARD surface."

The crate restating that rule as its own — services/service-com-amazonaws-agentdiscovery-belfryglobaldp/src/state.rs:102-112:
```
/// The modelled `ValidationException` for a request this service refuses, carrying the
/// `errorCode` the ARD surface makes required of every error body.
///
/// Shared, so one refusal is worded one way however many places can raise it; each
/// operation lifts it into its own error channel with `.into()`.
pub fn invalid_argument(message: impl Into<String>) -> ValidationException {
    ValidationException {
        message: Some(message.into()),
        error_code: Some(ERROR_CODE_INVALID_ARGUMENT.to_string()),
    }
}
```
and services/service-com-amazonaws-agentdiscovery-belfryglobaldp/src/ops/search_public_records.rs:303-311:
```
/// A 400 `ValidationException` refusing the request's `filters` member, carrying the
/// rule the expression broke as the walk worded it, in this service's own modelled error
/// shape and with the `errorCode` the ARD surface requires.
...
fn filter_refusal(message: String) -> SearchPublicRecordsError {
    SearchPublicRecordsErrorModeled::ValidationException(invalid_argument(message)).into()
}
```

The path that skips it — services/service-com-amazonaws-agentdiscovery-belfryglobaldp/src/service/validation.rs:41-43:
```
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    aws_validation_refusal_withholding_violations(refusal, states_no_value)
}
```
wired at services/service-com-amazonaws-agentdiscovery-belfryglobaldp/src/service.rs:118-129 (`fn override_refusal(...) { ... validation::refused(refusal) }`), and the type it is forced to answer in — vendor/smithy-server-runtime/src/pre_dispatch.rs:180-188:
```
/// The caller-visible answer chosen for a [`Refusal`]: the code a client
/// branches on, and the message it shows.
pub struct Refused {
    /// Error code / `__type` shape name.
    pub code: String,
    /// Human-readable message, unescaped — each protocol escapes it itself.
    pub message: String,
}
```
Two fields, no `errorCode`; the service.rs comment beside the seam confirms only those two travel: "Code and message are replaced together, and the code stays the modelled `ValidationException` (HTTP 400) a client branches on — only the wording changes." (service.rs:126-127).

The asymmetry the crate's own tests record — handler-side refusal, tests/all/public_record_search.rs:863-867:
```
assert_eq!(
    response["errorCode"].as_str(),
    Some(ERROR_CODE_INVALID_ARGUMENT),
    "case {case:?}: expected the errorCode {ERROR_CODE_INVALID_ARGUMENT}, got {response}"
);
```
(the same assertion at tests/all/filter_bound_refusal_wording.rs:187-189 and :264-266, and the server-error counterpart at tests/all/public_record_search.rs:1251-1253 for `ERROR_CODE_INTERNAL_ERROR`) — versus boundary refusal, tests/all/constraint_refusal_wording.rs:139-149, which asserts `__type` and `message` and never looks at `errorCode`:
```
assert!(
    response["__type"]
        .as_str()
        .is_some_and(|code| code.contains("ValidationException")),
    "case {case:?}: expected a ValidationException, got {response}"
);
assert_eq!(
    response["message"].as_str(),
    Some(message.as_str()),
    ...
```
No test or comment in the crate states a reason for the omission; `src/service/validation.rs:1-28`, which explains everything else this seam chooses, discusses only the message wording.

## Steps to Reproduce

1. Boot the emulator from this checkout and POST /records/search with body {"filters": {}} (a filter the handler refuses). Observe 400 with __type ...ValidationException, message "filters must hold at least one condition; omit it to search without a filter." AND errorCode "INVALID_ARGUMENT" — the assertion at tests/all/public_record_search.rs:863-867 pins this.
2. POST /records/search with body {"maxResults": 101} (a value outside the modelled @range{1,100}, refused by the boundary walk before `handle` runs). Observe 400 with __type ...ValidationException and message "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" — and NO errorCode member in the body.
3. Repeat step 2 with {"nextToken": ""} and with a `query` of 1025 characters: same shape, same missing member.
4. Read services/service-com-amazonaws-agentdiscovery-belfryglobaldp/src/state.rs:102-104 ("carrying the `errorCode` the ARD surface makes required of every error body") and vendor/smithy-server-runtime/src/pre_dispatch.rs:183-188 (`Refused` has only `code` and `message`): the seam src/service/validation.rs:41-43 uses cannot carry the member the crate says every error body must carry.
