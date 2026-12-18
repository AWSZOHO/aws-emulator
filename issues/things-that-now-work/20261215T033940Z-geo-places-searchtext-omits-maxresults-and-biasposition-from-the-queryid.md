Issue-Source: trace-sweep-divergence
Issue-Trace: search-text-validation-rejected
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: search-text-validation-rejected
Issue-Shape-Id: com.amazonaws.geoplaces#PlacesService
Issue-Key: geo-places|SearchText|4xx->4xx|$.fieldList[name="BiasPosition"]
Issue-Key: geo-places|SearchText|4xx->4xx|$.fieldList[name="MaxResults"]
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Trace-Services: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 1350a580773b89a684606d5d026dc6d8077c3229

# SearchText omits MaxResults and BiasPosition from the QueryId mutual-exclusion fieldList

> _Note: this issue was identified against the code base at commit `1350a580773b89a684606d5d026dc6d8077c3229`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchText

## Description
Cause 1 of 1: the set of members SearchText treats as mutually exclusive with QueryId is too narrow, so a request that sets QueryId together with MaxResults and/or BiasPosition is refused with a ValidationException whose FieldList names only some of the fields the caller must change.

AWS: SearchText models ValidationException (HTTP 400) with required Message, Reason and FieldList members (Smithy: ValidationException.Message/Reason/FieldList, jsonName message/reason/fieldList; ValidationExceptionField.Name/Message, jsonName name/message; ValidationExceptionReason values UnknownOperation|Missing|CannotParse|FieldValidationFailed|Other|UnknownField). The model documents one exclusivity about the id in prose only -- SearchTextRequest$QueryId: "Exactly one of the following fields must be set: QueryText or QueryId" -- and says nothing about MaxResults or BiasPosition beside an id, so for those two this is recorded behavior only. The recorded response for a request naming its query by QueryId while also sending MaxResults and BiasPosition is HTTP 400 ValidationException whose fieldList carries one entry PER member that may not accompany the id, including an entry {name: "MaxResults", message: "Only one of the following fields may be set: 'QueryId', 'MaxResults'."} and an entry {name: "BiasPosition", message: "Only one of the following fields may be set: 'QueryId', 'BiasPosition'."}. In that message the fixed text is "Only one of the following fields may be set: ", followed by the single-quoted, comma-separated member names with 'QueryId' first and a trailing period; the variable parts are the member names themselves, which come from the request's own members -- 'MaxResults' and 'BiasPosition' are values from this request, not part of the template.

Emulator: the handler returns HTTP 400 ValidationException (status and error shape match), but its fieldList is missing the MaxResults and BiasPosition entries entirely -- the replay reports `$.fieldList[name="MaxResults"]: missing` and `$.fieldList[name="BiasPosition"]: missing` (expected the two entries above, got None). The cause is `QUERY_ID_CONFLICTS`, declared as a one-element list containing only "QueryText" (src/ops/search_text.rs:181), which is the only list `crate::state::members_present` is consulted with on the QueryId path (search_text.rs:318-321); every member not in that list is simply accepted beside the id. Consequently MaxResults is validated only against its own 1..100 range and BiasPosition only as a WGS 84 two-element position, and both are then honoured rather than refused. The per-member message formatter itself is correct: `query_id_exception` builds each entry's message as `crate::state::only_one_of(&["QueryId", member])` (search_text.rs:196-217), which already produces AWS's wording -- only the membership of the conflicting-member list is wrong.

Why: a client that sends a Suggest-minted QueryId alongside a page size or a bias position is told, in AWS, exactly which fields to drop -- one fieldList entry per offending field, so it can fix the request in a single round trip. Against the emulator the same request comes back with an incomplete fieldList (or, when QueryText is absent, is accepted and answered 200), so a client's error-handling that walks fieldList to report or repair the offending members silently under-reports them, and code validated against the emulator ships requests that AWS rejects. A client relying on the emulator also cannot discover that a resuming call must not re-state its page size or its search area.

Fix: the operation's validation in the SearchText handler -- widen the `QUERY_ID_CONFLICTS` member list so every member AWS does not admit beside a QueryId (MaxResults and BiasPosition in addition to QueryText) is passed through the existing `members_present` / `query_id_exception` path, which already emits one correctly worded fieldList entry per present member and sets Reason=FieldValidationFailed with the first pair as the top-level Message. No change is needed in the message helper or the serializer. Note that the handler's doc comment on `QUERY_ID_CONFLICTS` argues the opposite -- that an id constrains nothing but QueryText -- so that reasoning has to be revised along with the list, and the area-group branch (search_text.rs:369-397) must not re-admit a BiasPosition that the id path has already refused.

Related open issues on this operation describe different faults and do not cover this one: "SearchText discards the QueryType a QueryId carries and runs the term as a free-text search" (20261212T150641Z-geo-places-searchtext-wrong-behavior--r2.md) is about the resolved id's query kind, and "SearchText silently drops TravelMode" (20261214T070528Z-geo-places-searchtext-parameter-ignored.md) is about an ignored member, not the mutual-exclusion fieldList.

Traces: search-text-validation-rejected#task#2.

## Evidence
Replay verdict: mismatch, service geo-places, operation SearchText, fixture search-text-validation-rejected, step task#2. Expected status 400, actual status 400.

Detail as reported by the replay:
  $.fieldList[name="MaxResults"]: missing (expected {'name': 'MaxResults', 'message': "Only one of the following fields may be set: 'QueryId', 'MaxResults'."}, got None)
  $.fieldList[name="BiasPosition"]: missing (expected {'name': 'BiasPosition', 'message': "Only one of the following fields may be set: 'QueryId', 'BiasPosition'."}, got None)

Expected (AWS, from the recording): HTTP 400 ValidationException with reason FieldValidationFailed and a fieldList carrying one {name, message} entry per member that may not be set beside QueryId, each message being the fixed text "Only one of the following fields may be set: " plus the single-quoted member pair ('QueryId' first) and a period -- here including the MaxResults and BiasPosition entries quoted above.

Actual (emulator): HTTP 400 ValidationException with no fieldList entry for MaxResults and none for BiasPosition.

Source of the narrowing:
  services/service-com-amazonaws-geoplaces-placesservice/src/ops/search_text.rs:181
    const QUERY_ID_CONFLICTS: [&str; 1] = ["QueryText"];
  services/service-com-amazonaws-geoplaces-placesservice/src/ops/search_text.rs:318-321
    let conflicting = crate::state::members_present(&QUERY_ID_CONFLICTS, &[input.query_text.is_some()]);
  services/service-com-amazonaws-geoplaces-placesservice/src/ops/search_text.rs:196-217
    fn query_id_exception(..) -> ValidationException  // message = only_one_of(&["QueryId", member]) -- wording already correct

Model references used (smithy_query, model_path=services/service-com-amazonaws-geoplaces-placesservice/smithy-model/com-amazonaws-geoplaces-placesservice.json):
  SearchText: POST /v2/search-text, errors include ValidationException (httpError 400); input members MaxResults (Integer, range 1..100) and BiasPosition (Position, len 2..2)
  ValidationException: Message/Reason/FieldList all required; ValidationExceptionField: Name + Message required
  SearchTextRequest$QueryId doc: "Exactly one of the following fields must be set: QueryText or QueryId." (the model states no rule about MaxResults/BiasPosition beside an id -- recorded behavior only)

## Steps to Reproduce
1. Obtain a QueryId the service minted: POST /v2/suggest with a QueryText that yields a result item carrying Query.QueryId.
2. POST /v2/search-text with a body that names the query by that QueryId and ALSO sets MaxResults and BiasPosition (the shape the fixture step search-text-validation-rejected#task#2 sends).
3. AWS answers HTTP 400 ValidationException, reason FieldValidationFailed, with a fieldList entry for every member not admitted beside the id -- including {"name": "MaxResults", "message": "Only one of the following fields may be set: 'QueryId', 'MaxResults'."} and {"name": "BiasPosition", "message": "Only one of the following fields may be set: 'QueryId', 'BiasPosition'."}.
4. The emulator answers 400 but its fieldList contains neither entry, because QUERY_ID_CONFLICTS (src/ops/search_text.rs:181) lists only "QueryText".
5. Re-replay fixture search-text-validation-rejected, step task#2 to confirm a fix.
