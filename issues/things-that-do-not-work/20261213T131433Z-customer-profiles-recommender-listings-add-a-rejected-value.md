Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-object-types-and-recommenders-list-what-the-domain-holds
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-object-types-and-recommenders-list-what-the-domain-holds recommender-schemas-list-a-fresh-domain-empty
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|ListRecommenders|4xx->4xx|$.message
Issue-Key: customer-profiles|ListRecommenderSchemas|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: eef3ff66614dfcae5a8301dbb202c4b3e9dcee84

# customer-profiles recommender listings add a rejected-value clause AWS omits from maxResults validation

> _Note: this issue was identified against the code base at commit `eef3ff66614dfcae5a8301dbb202c4b3e9dcee84`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRecommenders

## Description
The two recommender listing operations refuse an out-of-range max-results with the right status (400) and the right body key ($.message, lower-case), but with a message that carries one clause more than AWS's: the emulator interpolates a "Value '<v>' " segment into a report that AWS emits without it for these operations. The shared fault is the constraint-violation message template used on the recommender listing path. 2 causes.

Message rule shared by both causes.
AWS: recorded behavior for these two operations — the body key is the lower-case "message" and its text is "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100". FIXED text: "<n> validation error detected: Value at '", then "' failed to satisfy constraint: Member must have value less than or equal to ". VARIABLE parts: the violation count, the wire member name in lowerCamel form ('maxResults'), and the bound taken from the member's Smithy @range max. The rejected value does NOT appear. Nothing in it is per-run.
Emulator: emits the same sentence with an extra "Value '<rejected value>' " clause before "at 'maxResults'".
Why: a client or regression suite matching AWS's text for these operations sees an extra clause and treats a correctly-refused request as a divergence; anything parsing the sentence positionally mis-reads the member name.
Fix: the request range-validation message formatter on the recommender listing path in the customer-profiles service crate (the component that builds the lower-case "message" validation report for ListRecommenders/ListRecommenderSchemas) must not interpolate the rejected value for this report form.
IMPORTANT for whoever fixes this: open issue 20261212T232723Z-customer-profiles-range-constraint-validation-messages-omit-the.md is the OPPOSITE direction — for ListDomains/SearchProfiles/CreateDomain/UpdateDomain/ListIdentityResolutionJobs/ListRuleBasedMatches the recorded AWS text (upper-case $.Message) DOES contain "Value '<v>' " and the emulator omits it. The two report forms must therefore stay distinct; collapsing them into one template will break one side or the other. 20261213T053309Z-customer-profiles-updatedomain-ceiling-refusal-omits-the-rejected.md is likewise the other direction and covers neither operation here.

Cause 1 of 2: ListRecommenders max-results above the ceiling.
AWS: Smithy ListRecommenders.MaxResults -> ListRecommendersRequestMaxResultsInteger, @range min 1 max 100, @httpQuery 'max-results'; modeled error BadRequestException (httpError 400). GET /domains/{DomainName}/recommenders with a value above 100 is refused 400 with $.message as the rule above, bound 100.
Emulator: 400 with the same bound and member but the extra "Value '<v>' " clause.
Traces: customer-profiles-object-types-and-recommenders-list-what-the-domain-holds#task#7.

Cause 2 of 2: ListRecommenderSchemas max-results above the ceiling.
AWS: Smithy ListRecommenderSchemas.MaxResults -> maxSize100, @range min 1 max 100, @httpQuery 'max-results'; BadRequestException (400). GET /domains/{DomainName}/recommender-schemas above the ceiling gives the identical sentence.
Emulator: identical extra clause, confirming one shared formatter rather than a per-operation slip.
Traces: recommender-schemas-list-a-fresh-domain-empty#task#4.

## Evidence
Cause 1 — fixture customer-profiles-object-types-and-recommenders-list-what-the-domain-holds, step task#7, operation ListRecommenders: status 400 == 400; $.message expected "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100", got "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100".
Cause 2 — fixture recommender-schemas-list-a-fresh-domain-empty, step task#4, operation ListRecommenderSchemas: status 400 == 400; identical expected/actual pair.
(The 101 is the request's value; it fills no slot in AWS's template for these operations, which is exactly the divergence.)
Model basis: Smithy ListRecommenders.MaxResults @range{min:1,max:100} (httpQuery max-results), ListRecommenderSchemas.MaxResults -> maxSize100 @range{min:1,max:100}; BadRequestException httpError 400 modeled on both operations.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Cause 1: create a domain, then GET /domains/{domain}/recommenders?max-results=101. Status is already 400; compare $.message to AWS's "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" — the emulator inserts a "Value '<v>' " clause. Fixture customer-profiles-object-types-and-recommenders-list-what-the-domain-holds, step task#7.
3. Cause 2: GET /domains/{domain}/recommender-schemas?max-results=101 and compare $.message the same way. Fixture recommender-schemas-list-a-fresh-domain-empty, step task#4.
4. Re-check the operations listed in 20261212T232723Z-customer-profiles-range-constraint-validation-messages-omit-the.md afterwards: their upper-case $.Message form must still CONTAIN the value clause.
