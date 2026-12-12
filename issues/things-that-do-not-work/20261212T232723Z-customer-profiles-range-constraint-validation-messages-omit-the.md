Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-ccp-traj-absent-domain
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-ccp-traj-absent-domain customer-profiles-ccp-traj-search-request-mistakes customer-profiles-create-and-update-domain-share-the-expiration-days-floor-and-ceiling customer-profiles-list-identity-resolution-jobs-on-a-new-domain customer-profiles-rule-based-matches-listing
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|ListDomains|4xx->4xx|$.Message
Issue-Key: customer-profiles|SearchProfiles|4xx->4xx|$.Message
Issue-Key: customer-profiles|CreateDomain|4xx->4xx|$.Message
Issue-Key: customer-profiles|UpdateDomain|4xx->4xx|$.Message
Issue-Key: customer-profiles|ListIdentityResolutionJobs|4xx->4xx|$.Message
Issue-Key: customer-profiles|ListRuleBasedMatches|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: d4b31da8fe17b2acd082d4d170fde3584dfec604

# customer-profiles range-constraint validation messages omit the rejected value

> _Note: this issue was identified against the code base at commit `d4b31da8fe17b2acd082d4d170fde3584dfec604`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDomains

## Description
Six Customer Profiles operations refuse an out-of-range integer member with the right status (400) and the right error shape, but with a truncated message: the emulator's constraint-violation formatter omits the `Value '<rejected value>'` clause that AWS always includes, emitting "... detected: Value at '<member>' ..." instead of "... detected: Value '<v>' at '<member>' ...". The shared fault is the message template used by the shared request range-validation path; each cause below is a distinct operation/member reached through it, and each must be re-replayed. 6 causes.

Message rule shared by all six causes.
AWS: the sentence is AWS's standard constraint-violation report. Its FIXED text is "<n> validation error detected: Value '", then "' at '", then "' failed to satisfy constraint: Member must have value greater than or equal to " (or "... less than or equal to "). Its VARIABLE parts are: the count of violations, the rejected value exactly as it arrived in the request, the wire member name as the model names it in lowerCamel form ('maxResults', 'defaultExpirationDays'), and the bound taken from the member's Smithy @range. No part of it is per-run, so the whole sentence is reproducible.
Emulator: the `Value '<v>' ` segment is absent in every case, i.e. the formatter is interpolating the member name and the bound but not the offending value.
Why: clients and SDK test suites parse or assert on this sentence to learn WHICH value was rejected — AWS's message is self-contained, so an operator reading the emulator's 400 (or a regression test matching on it) cannot tell what was sent, and a client that echoes the service message back to its user drops the only actionable detail. Any assertion written against real AWS text fails against the emulator even though the request was correctly refused.
Fix: the shared request-validation message formatter for @range violations in the customer-profiles crate (the component that builds the "1 validation error detected: ..." string), so it interpolates the rejected value for every operation that routes through it; the six handlers below only need to keep passing the received value into it.

Cause 1 of 6: ListDomains maxResults below the minimum.
AWS: Smithy ListDomains.MaxResults -> maxSize100, @range min 1 max 100, httpQuery 'max-results'; modeled error BadRequestException (httpError 400). A value of 0 is refused with 400 and "1 validation error detected: Value '<v>' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1".
Emulator: 400 with the same error shape but "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1".
Traces: customer-profiles-ccp-traj-absent-domain#task#5.

Cause 2 of 6: SearchProfiles maxResults below the minimum.
AWS: Smithy SearchProfiles.MaxResults -> maxSize100, @range min 1 max 100; BadRequestException (400). Same sentence with member 'maxResults'.
Emulator: same truncation (value clause missing).
Traces: customer-profiles-ccp-traj-search-request-mistakes#task#6 (also task#7).

Cause 3 of 6: CreateDomain defaultExpirationDays below the minimum.
AWS: Smithy CreateDomain.DefaultExpirationDays -> expirationDaysInteger, @required, @range min 1 max 1098; BadRequestException (400). Refusal reads "1 validation error detected: Value '<v>' at 'defaultExpirationDays' failed to satisfy constraint: Member must have value greater than or equal to 1".
Emulator: same sentence without the "Value '<v>' " clause.
Traces: customer-profiles-create-and-update-domain-share-the-expiration-days-floor-and-ceiling#task#1 (also task#2).

Cause 4 of 6: UpdateDomain defaultExpirationDays below the minimum.
AWS: Smithy UpdateDomain.DefaultExpirationDays -> expirationDaysInteger, @range min 1 max 1098; BadRequestException (400). Same sentence, member 'defaultExpirationDays'.
Emulator: same truncation.
Traces: customer-profiles-create-and-update-domain-share-the-expiration-days-floor-and-ceiling#task#4.

Cause 5 of 6: ListIdentityResolutionJobs maxResults above the maximum.
AWS: Smithy ListIdentityResolutionJobs.MaxResults -> maxSize100, @range min 1 max 100; BadRequestException (400). Above the ceiling the constraint half reads "... failed to satisfy constraint: Member must have value less than or equal to 100", still prefixed with "Value '<v>' at 'maxResults'".
Emulator: the ceiling clause is right, the value clause is missing — so the defect is in the shared prefix, not in one bound.
Traces: customer-profiles-list-identity-resolution-jobs-on-a-new-domain#task#4.

Cause 6 of 6: ListRuleBasedMatches maxResults below the minimum.
AWS: Smithy ListRuleBasedMatches.MaxResults -> maxSize100, @range min 1 max 100; BadRequestException (400). Same sentence, member 'maxResults'. Note: the open issue 20261209T123316Z-customer-profiles-listrulebasedmatches-stub.md covers ListRuleBasedMatches being an unimplemented scaffold; it does NOT cover this message, which the operation already emits before reaching any stub, so whoever implements the operation must still produce AWS's full sentence.
Emulator: 400 with the value clause missing.
Traces: customer-profiles-rule-based-matches-listing#task#7.

## Evidence
All six clusters: expected status 400 == actual status 400, error shape asserted and matching; only $.Message diverges, and identically.
Cause 1 customer-profiles-ccp-traj-absent-domain#task#5 ListDomains: $.Message expected "1 validation error detected: Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1", got "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1".
Cause 2 customer-profiles-ccp-traj-search-request-mistakes#task#6 SearchProfiles: identical expected/actual pair for 'maxResults' (cluster also covers task#7).
Cause 3 customer-profiles-create-and-update-domain-share-the-expiration-days-floor-and-ceiling#task#1 CreateDomain: expected "1 validation error detected: Value '0' at 'defaultExpirationDays' failed to satisfy constraint: Member must have value greater than or equal to 1", got the same string with "Value at 'defaultExpirationDays'" (cluster also covers task#2).
Cause 4 same fixture #task#4 UpdateDomain: identical expected/actual pair for 'defaultExpirationDays'.
Cause 5 customer-profiles-list-identity-resolution-jobs-on-a-new-domain#task#4 ListIdentityResolutionJobs: expected "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100", got the same string with "Value at 'maxResults'".
Cause 6 customer-profiles-rule-based-matches-listing#task#7 ListRuleBasedMatches: identical expected/actual pair for 'maxResults' minimum.
Model basis: Smithy maxSize100 @range{min:1,max:100} behind ListDomains.MaxResults, SearchProfiles.MaxResults, ListIdentityResolutionJobs.MaxResults, ListRuleBasedMatches.MaxResults; expirationDaysInteger @range{min:1,max:1098} behind CreateDomain.DefaultExpirationDays (@required) and UpdateDomain.DefaultExpirationDays; BadRequestException httpError 400 is modeled on all six operations. The quoted values 0 and 101 are the requests' values filling the template, not part of it.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Cause 1: GET /domains?max-results=0 — compare $.Message to AWS's "1 validation error detected: Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1". Fixture customer-profiles-ccp-traj-absent-domain, step task#5.
3. Cause 2: POST /domains/{d}/profiles/search?max-results=0. Fixture customer-profiles-ccp-traj-search-request-mistakes, step task#6.
4. Cause 3: POST /domains/{d} with DefaultExpirationDays below 1. Fixture customer-profiles-create-and-update-domain-share-the-expiration-days-floor-and-ceiling, step task#1.
5. Cause 4: PUT /domains/{d} with DefaultExpirationDays below 1. Same fixture, step task#4.
6. Cause 5: GET /domains/{d}/identity-resolution-jobs?max-results=101 (above the ceiling). Fixture customer-profiles-list-identity-resolution-jobs-on-a-new-domain, step task#4.
7. Cause 6: GET /domains/{d}/profiles/ruleBasedMatches?max-results=0. Fixture customer-profiles-rule-based-matches-listing, step task#7.
8. In every case the status and error shape already match; only the "Value '<v>' " clause of $.Message is missing.
