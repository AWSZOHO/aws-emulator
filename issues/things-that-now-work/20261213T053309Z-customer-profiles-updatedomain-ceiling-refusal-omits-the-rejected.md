Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: customer-profiles.cp-update-domain-rejects-expiration-days-above-the-maximum
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles.cp-update-domain-rejects-expiration-days-above-the-maximum|run#10|AssertionError|assert got == ("BadRequestException", expected_message), (
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: 05a0a53c3ce5d8d4ebf912623d3d5acfd563452c

# customer-profiles UpdateDomain ceiling refusal omits the rejected value from its validation message

> _Note: this issue was identified against the code base at commit `05a0a53c3ce5d8d4ebf912623d3d5acfd563452c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDomain

## Description
One net-new cause.

Cause 1 of 1: UpdateDomain refusing DefaultExpirationDays above the 1098-day ceiling emits AWS's constraint-violation sentence with the `Value '<rejected value>' ` clause missing.

AWS: Smithy UpdateDomain.DefaultExpirationDays -> expirationDaysInteger, @range {min: 1, max: 1098}; UpdateDomain is PUT /domains/{DomainName} (success 200) and models BadRequestException with httpError 400. A value one past the ceiling is refused with HTTP 400, error code BadRequestException, and AWS's standard constraint-violation report. The FIXED text of that sentence is "<n> validation error detected: Value '", then "' at '", then "' failed to satisfy constraint: Member must have value less than or equal to ". Its VARIABLE parts are: the count of violations, the rejected value exactly as it arrived in the request, the wire member name in the lowerCamel form the model uses on the wire ('defaultExpirationDays'), and the bound taken from the member's @range max (1098). No part of the sentence is per-run, so the whole sentence is reproducible. The recorded/real response for a request of 1099 is therefore: BadRequestException / "1 validation error detected: Value '1099' at 'defaultExpirationDays' failed to satisfy constraint: Member must have value less than or equal to 1098" — where 1099 is the request's value filling the template, not part of it.

Emulator: status and error code are correct (BadRequestException), but the message is "1 validation error detected: Value at 'defaultExpirationDays' failed to satisfy constraint: Member must have value less than or equal to 1098" — the entire "Value '<rejected value>' " clause is absent. The member name and the bound are interpolated; the offending value is not. The positive control (UpdateDomain with exactly 1098) is accepted, so the operation itself works; only the refusal wording diverges.

Why: AWS's validation sentence is self-contained — a client, an operator reading the 400, or a regression suite asserting on real-AWS text learns WHICH value was rejected from that clause. Against the emulator any assertion written against AWS's wording fails even though the request was correctly refused, and a client that surfaces the service message to its user drops the only actionable detail. Error messages are part of the contract, so this is a fidelity defect, not cosmetic.

Fix: the shared request range-validation message formatter in the customer-profiles crate (the component that builds the "<n> validation error detected: ..." string for @range violations), so it interpolates the rejected value; the UpdateDomain handler's validation only needs to keep passing the received value into it.

Related (does NOT cover this): open issue 20261212T232723Z-customer-profiles-range-constraint-validation-messages-omit-the.md reports the same missing clause from the WIRE corpus, including an UpdateDomain cause — but on the @range MINIMUM (defaultExpirationDays below 1) and an unrelated operation for the maximum half. The behavioral check filed here exercises the UpdateDomain CEILING path and is not owned by it per the replay report, so it is filed separately; a fixer closing that issue should re-replay this check too, since the fix is expected to be the same shared formatter.

Traces: behavioral check customer-profiles.cp-update-domain-rejects-expiration-days-above-the-maximum.

## Evidence
Check: customer-profiles.cp-update-domain-rejects-expiration-days-above-the-maximum [mismatch].

Assertion (check line 58):
  AssertionError: UpdateDomain(DefaultExpirationDays=1099) raised ('BadRequestException', "1 validation error detected: Value at 'defaultExpirationDays' failed to satisfy constraint: Member must have value less than or equal to 1098"); real AWS enforces the same 1098-day ceiling as CreateDomain and rejects it with ('BadRequestException', "1 validation error detected: Value '1099' at 'defaultExpirationDays' failed to satisfy constraint: Member must have value less than or equal to 1098")

Expected (AWS):  code BadRequestException, HTTP 400, message "1 validation error detected: Value '<rejected value>' at 'defaultExpirationDays' failed to satisfy constraint: Member must have value less than or equal to 1098"
Actual (emulator): code BadRequestException, HTTP 400, message "1 validation error detected: Value at 'defaultExpirationDays' failed to satisfy constraint: Member must have value less than or equal to 1098"

Delta: the fixed text "Value '" ... "' at '" and the variable rejected value between them are missing; everything else in the sentence matches. The count ("1"), the member name ('defaultExpirationDays') and the bound (1098) are the only other variable parts and they are correct.

Passing context in the same check (so this is not a broken operation): the control call UpdateDomain(DefaultExpirationDays=1098) succeeded and echoed 1098, establishing that the ceiling itself is enforced at the right boundary and that only the refusal message diverges.

Model basis: Smithy com.amazonaws.customerprofiles — UpdateDomain input member DefaultExpirationDays targets expirationDaysInteger with @range {min: 1, max: 1098}; UpdateDomain errors include BadRequestException (httpError 400); http binding PUT /domains/{DomainName}, success code 200. The value 1099 is the request's value filling the message template, not part of the requirement.

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite (run_behavioral_suite).
2. Run check customer-profiles.cp-update-domain-rejects-expiration-days-above-the-maximum, or by hand:
   a. CreateDomain with a fresh DomainName and DefaultExpirationDays=366.
   b. UpdateDomain on that domain with DefaultExpirationDays=1098 — accepted, echoes 1098 (control).
   c. UpdateDomain on that domain with DefaultExpirationDays=1099.
3. Inspect the refusal: the status (400) and error code (BadRequestException) are already correct. Compare the message to AWS's "1 validation error detected: Value '1099' at 'defaultExpirationDays' failed to satisfy constraint: Member must have value less than or equal to 1098" — the emulator omits the "Value '1099' " clause.
4. GetDomain afterwards: DefaultExpirationDays must still read 1098 and LastUpdatedAt must be unchanged from the accepted update (the rejected call must persist nothing).
