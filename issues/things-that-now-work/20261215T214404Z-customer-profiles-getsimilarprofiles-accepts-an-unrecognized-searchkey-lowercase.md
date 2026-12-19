Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: customer-profiles.get-similar-profiles-rejects-a-lowercase-profileid-search-key
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles.get-similar-profiles-rejects-a-lowercase-profileid-search-key|_refusal#13|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: 8b406d4c266036891c42471a3ec11a48007de1d1

# customer-profiles GetSimilarProfiles accepts an unrecognized SearchKey (lowercase `profileId`) and returns a match group instead of BadRequestException

> _Note: this issue was identified against the code base at commit `8b406d4c266036891c42471a3ec11a48007de1d1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSimilarProfiles

## Description
Cause 1 of 1: GetSimilarProfiles does not validate the `SearchKey` value against the set of search keys the domain's matching configuration supports, so a key that differs only in casing from a supported one is silently treated as if it were the supported key.

AWS: Smithy models `GetSimilarProfiles.SearchKey` only as `string1To255` (@required, @length min 1 max 255), so the model itself enumerates no values — recorded behavior only. The recording shows AWS treats the search key as an exact, case-sensitive token: `SearchKey="ProfileId"` resolves the rule-based match group and returns `ProfileIds`/`MatchId`/`MatchType`/`RuleLevel`, while the same request with `SearchKey="profileId"` (identical `DomainName`, `MatchType=RULE_BASED_MATCHING` and `SearchValue`) is refused with HTTP 400 and the modeled error `BadRequestException` (GetSimilarProfiles errors: AccessDeniedException 403, BadRequestException 400, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429), message `GetSimilarProfiles failed due to invalid input`. That message is entirely fixed text for this error class — it carries no value taken from the request or from state, so it must be reproduced verbatim, with the error code `BadRequestException` and status 400.

Emulator: the request with `SearchKey="profileId"` is accepted. The emulator answers HTTP 200 with a fully populated success body — `ProfileIds` listing both matched profiles, plus `MatchId`, `MatchType: "RULE_BASED_MATCHING"` and `RuleLevel: 1` — i.e. exactly the answer the correctly-cased `ProfileId` lookup produces. No error code, no 400. Hypothesis: the handler either ignores `SearchKey` entirely when `MatchType` is `RULE_BASED_MATCHING`, or compares it case-insensitively, so any string reaches the match-group lookup.

Why: a client relying on AWS's behavior loses the only signal that it asked the wrong question. A caller that misspells or mis-cases the search key gets a confident 200 and a match group that was not keyed on what it asked for, so it silently attributes the wrong profiles to the wrong key; against real AWS the same code raises `BadRequestException` and the caller corrects the key. Negative-path tests and input-validation layers written against AWS pass against the emulator and fail in production. The divergence also hides unsupported search keys generally: any value at all is accepted, so no client can discover which keys a domain actually supports.

Fix: input validation in the GetSimilarProfiles handler for the customer-profiles service (services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/get_similar_profiles.rs). `SearchKey` must be matched exactly, case-sensitively, against the keys the requested `MatchType` supports, and an unrecognized value must short-circuit to `BadRequestException` (HTTP 400) with the message above, before any match-group lookup against state runs. Also confirm the refusal has no side effect on state: the recording re-runs the valid `ProfileId` lookup afterwards and expects the same `MatchId` and the same profile set.

Traces: customer-profiles.get-similar-profiles-rejects-a-lowercase-profileid-search-key.

## Evidence
Check: customer-profiles.get-similar-profiles-rejects-a-lowercase-profileid-search-key [mismatch]

Setup (all succeeded against the emulator): CreateDomain with RuleBasedMatching enabled (MatchingRules [{Rule:["EmailAddress"]}], AttributeTypesSelector ONE_TO_ONE on PersonalEmailAddress, ConflictResolution RECENCY, MaxAllowedRuleLevelForMatching 1); two CreateProfile calls sharing one PersonalEmailAddress; ListRuleBasedMatches returned a non-empty MatchIds, so the match group exists.

Control call — PASSED: GetSimilarProfiles(DomainName=<domain>, MatchType="RULE_BASED_MATCHING", SearchKey="ProfileId", SearchValue=<profile id>) returned both matched ProfileIds.

Diverging call: the same request with SearchKey="profileId".
  Expected (AWS, recorded): refusal — Error.Code "BadRequestException", Error.Message "GetSimilarProfiles failed due to invalid input", HTTP 400.
  Actual (emulator): HTTP 200 and a success body:
    {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '179', ...}},
     'ProfileIds': ['<id-a>', '<id-b>'], 'MatchId': '<match-id>', 'MatchType': 'RULE_BASED_MATCHING', 'RuleLevel': 1}
  (the ids, match id, content-length, date and request id above are per-run values from one recording and are not part of the requirement; the status, the error code and the message text are.)

Harness assertion:
  File "check_customer_profiles_get_similar_profiles_rejects_a_lowercase_profileid_search_key.py", line 85, in run
    got = _refusal(lambda: lookup("profileId"))
  File "check_customer_profiles_get_similar_profiles_rejects_a_lowercase_profileid_search_key.py", line 23, in _refusal
    raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
  AssertionError: the call was expected to be refused but returned {... 'ProfileIds': [...], 'MatchId': ..., 'MatchType': 'RULE_BASED_MATCHING', 'RuleLevel': 1}

Smithy (services/service-com-amazonaws-customerprofiles-customerprofiles-20200815): GetSimilarProfiles POST /domains/{DomainName}/matches, success code 200; SearchKey -> string1To255, @required, @length(min 1, max 255), no enum; errors include BadRequestException (client, httpError 400).

Note: the open/fixed issue 20261209T123316Z-customer-profiles-getsimilarprofiles-stub.md implemented this operation's happy path (the ProfileId control call now succeeds). This is a distinct, net-new validation gap on the same operation, not a reopen of that issue: nothing here is refused that AWS accepts — the emulator accepts what AWS refuses.

## Steps to Reproduce
1. CreateDomain in customer-profiles with DefaultExpirationDays=7 and RuleBasedMatching {Enabled: true, MatchingRules: [{Rule: ["EmailAddress"]}], AttributeTypesSelector: {AttributeMatchingModel: "ONE_TO_ONE", EmailAddress: ["PersonalEmailAddress"]}, ConflictResolution: {ConflictResolvingModel: "RECENCY"}, MaxAllowedRuleLevelForMatching: 1}.
2. CreateProfile twice in that domain with different FirstName/LastName but the SAME PersonalEmailAddress, keeping both returned ProfileIds.
3. Poll ListRuleBasedMatches(DomainName=<domain>) until MatchIds is non-empty.
4. Control: GetSimilarProfiles(DomainName=<domain>, MatchType="RULE_BASED_MATCHING", SearchKey="ProfileId", SearchValue=<first ProfileId>) — expect 200 with both ProfileIds. (Passes today.)
5. Repeat step 4 with SearchKey="profileId" (lowercase p), everything else identical.
   Expected: HTTP 400, Error.Code "BadRequestException", Error.Message "GetSimilarProfiles failed due to invalid input".
   Actual: HTTP 200 with the same success body as step 4.
6. Re-run step 4 and confirm MatchId and the ProfileIds set are unchanged by the refused lookup.
