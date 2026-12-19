Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.pinpointsmsvoice#PinpointSMSVoice
Issue-Commit: 648f7a0818a7db4bcfbcda2f26740d45eb772b3f

# A whitespace-padded NextToken the service never issued resumes the listing instead of being refused

_Filed: 2026-12-16T08:55:39Z_
_Operation: ListConfigurationSets | Class: validation_

> _Note: this issue was identified against the code base at commit `648f7a0818a7db4bcfbcda2f26740d45eb772b3f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListConfigurationSets` states, on `decode_token`, that the set of `NextToken` values it honours is exactly the set of strings `encode_token` writes — "character for character" — and refuses every other spelling of an otherwise-openable cursor as a token this service never handed out. The handler breaks that rule at the call site: the raw query value is first put through `refusal_wording::optional_parameter`, whose `Present` arm TRIMS the value, and only the trimmed string is handed to `decode_token`. So a `NextToken` that arrives with surrounding whitespace (`?NextToken=%20<issued-token>%20`) is silently normalised into the issued spelling, opens, and resumes the listing at that position — while `decode_token`'s own rule (and the suite documenting it) says a spelling the minter never wrote "names no position and is refused like any other unissued token". The request that should earn the one `BadRequestException` (HTTP 400) for an unusable `NextToken` is answered 200 with a resumed page instead.

The two rules in the crate are in direct tension for this one parameter: `optional_parameter`'s "the padding around it is not part of the value" versus `decode_token`'s "the decoder's acceptance set is the minter's output set and nothing wider". Nothing in the crate reconciles them, and no test pins the padded-token case — `tests/all/next_token_spelling.rs` only exercises hex upper-/mixed-case respellings, which ARE refused.

## Evidence

Rule side — services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/ops/list_configuration_sets.rs:416-423: "What is accepted is exactly what [`encode_token`] WRITES, character for character: the decoder's acceptance set is the minter's output set and nothing wider. Opening the bytes alone is not that, because a rendering reads back more spellings than it emits — `hex::decode` reads the upper- and mixed-case digits `hex::encode` never writes — and every one of those is a string this service never handed out. So the cursor read back is re-sealed and the result compared with the value as it arrived".

Same rule, restated for the suite — services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/tests/all/next_token_spelling.rs:6-12: "the values that name a position in a listing are exactly the strings the minter writes — nothing wider … every one of those extra spellings is a string this service never handed out, so it names no position and is refused like any other unissued token rather than resuming the listing somewhere."

Code side — services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/ops/list_configuration_sets.rs:223-231:
```
let asked_token = optional_parameter(input.next_token.as_deref());
let resume_after = match asked_token {
    OptionalValue::Nothing => None,
    OptionalValue::Blank => None,
    OptionalValue::Present(raw) => decode_token(&token_key, &region, raw),
};
```
and services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/ops/types/refusal_wording.rs:238-240:
```
// Content: the padding around it is not part of the value.
None => OptionalValue::Present(raw.trim()),
```
so `decode_token` never sees the value "as it arrived" at the service, and its own re-seal comparison (`(encode_token(key, region, after) == token)`, list_configuration_sets.rs:427) compares against the already-trimmed string — which is why a padded spelling passes.

Test coverage: `tests/all/next_token_spelling.rs` (hex respellings refused) and `tests/all/next_token_authentication.rs` (unminted tokens refused) cover the rule; neither drives a padded spelling, and `tests/all/blank_query_parameter.rs` only covers the empty/blank cases. The unit test `refusal_wording::tests::an_optional_value_is_nothing_only_when_it_bound_nothing` pins the helper's trimming, not the token acceptance set.

## Steps to Reproduce

1. Grant the entitlement and store enough configuration sets in one region that the listing spans more than one page (as `tests/all/next_token_authentication.rs` does).
2. GET /v1/sms-voice/configuration-sets?PageSize=2 and read the issued `NextToken` from the response.
3. GET /v1/sms-voice/configuration-sets?PageSize=2&NextToken=%20<issued-token>%20 — i.e. the same token with one leading and one trailing space.
4. Expected per `decode_token`'s stated rule and `next_token_spelling.rs`: the padded string is a spelling the minter never wrote, so it names no position and the request is refused with `BadRequestException` (HTTP 400, "The following parameter is null, empty or invalid: ['nextToken']").
5. Actual: `optional_parameter` trims the value, `decode_token` opens the issued cursor, and the service answers HTTP 200 with the page that follows that position.
6. Contrast: the same token with one hex digit upper-cased IS refused (next_token_spelling.rs), showing the two spellings are treated differently for no stated reason.
