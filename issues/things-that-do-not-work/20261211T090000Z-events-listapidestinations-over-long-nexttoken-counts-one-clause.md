Issue-Source: trace-sweep-divergence
Issue-Trace: events-list-api-destinations-next-token-length
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: events-list-api-destinations-next-token-length
Issue-Shape-Id: com.amazonaws.eventbridge#AWSEvents
Issue-Key: events|ListApiDestinations|4xx->4xx|$.message
Issue-Commit: 2516e17b76e5b893c245e1aec7be47710f0c3323

# events: ListApiDestinations counts ONE validation error for an over-long NextToken where AWS counts two, and the second clause is not in the replay report

> _Note: this issue is the residue of `20261210T165808Z-events-6-causes-refusal-wording-clause-order-bus` (cause 4 of 6), whose other five causes are fixed. It is filed on its own because closing that issue must not read as closing this step, and because fixing it needs the recorded response, which the replay report clips._

## Operation
ListApiDestinations

## Description
A `NextToken` longer than the modelled maximum is refused with the right status, the right error code, the right member path, the caller's own value echoed in full and the clause the model justifies — and with a count of ONE validation error, where the recording counts TWO.

AWS: `smithy_query(query="operation", operation="ListApiDestinations")` declares exactly one constraint on that member — `NextToken` `@length 1..2048`, no `@pattern` — and the operation models only `InternalException` (500), so the refusal travels on the protocol `ValidationException` channel. Recorded behavior: 400 with a message beginning `2 validation errors detected: Value '<the token the request carried>' …`, i.e. the counted envelope over TWO clauses.

Emulator: 400 `ValidationException` with `1 validation error detected: Value '<the token>' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 2048` — the boundary's own clause for the one constraint this model declares.

Why: the message is a requirement. A client that matches, logs or parses the refusal of a paging token sees a different count and one clause fewer than AWS states.

What is NOT the defect, checked and ruled out:

* the handler's decode-failure short circuit (`crate::state::INVALID_NEXT_TOKEN`) does not pre-empt the modelled bound — a token PAST the bound is refused by the boundary walk and never reaches the handler, which the message above shows;
* no second MEMBER of the request is in violation: the emulator and AWS read the same model, and this service's walk reports every violated member of one request (four clauses over two members where two are broken, `tests/all/refusal_clause_order.rs`);
* AWS does not state a member's whole `@length` set for a scalar: an empty `RuleName` is recorded as the expression clause and the FLOOR clause alone, with no ceiling clause, and an over-long archive `Description` — a member with no expression at all — is recorded as one clause;
* so the second clause can only be a constraint AWS's own validator applies to this member and the published model does not carry.

## Evidence
Replay of `simparity-wire-aws-v1` (fixture `events-list-api-destinations-next-token-length`, step task#9; the cluster also covers task#10 and task#11), status 400 on both sides, key `$.message`:

```
expected: 2 validation errors detected: Value 'BBBBBBBB…
actual:   1 validation error detected: Value 'BBBBBBBB…
```

The report clips both strings INSIDE the quoted token (the token is past the 2048-character bound, so the clip falls far short of the first clause's requirement sentence), and the corpus itself is not in this checkout — no fixture tree, and the replay tool is the only reader of it. So the requirement sentence of AWS's second clause is not available from here, and no reading of the model supplies it. Writing one would be inventing wire text: a guess that neither matches the recording nor states a rule.

## Steps to Reproduce
1. `ListApiDestinations` with `NextToken` one character past 2048 — expect the counted envelope over TWO clauses; observe one.
2. Read the recorded response of `events-list-api-destinations-next-token-length#task#9` in full (a reader with corpus access) and take the second clause's requirement sentence from it.
3. Apply it where every other constraint clause of this service is worded (`src/service.rs`'s `constraint_clause`, over the violations the boundary walk reports), with the member path, the value echo and the clause order left exactly as they are.
