Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-list-profile-attribute-values-of-created-profiles
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-list-profile-attribute-values-of-created-profiles
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|ListProfileAttributeValues|4xx->2xx|$.Message
Issue-Key: customer-profiles|ListProfileAttributeValues|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: customer-profiles|ListProfileAttributeValues|4xx->2xx|status
Issue-Key: customer-profiles|ListProfileAttributeValues|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: eef3ff66614dfcae5a8301dbb202c4b3e9dcee84

# customer-profiles ListProfileAttributeValues accepts a disallowed attribute and rewords domain-not-found

> _Note: this issue was identified against the code base at commit `eef3ff66614dfcae5a8301dbb202c4b3e9dcee84`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListProfileAttributeValues

## Description
ListProfileAttributeValues diverges from AWS on both of its refusal paths: it does not refuse an attribute that is outside the set of attributes the operation supports, and when it does refuse an absent domain it writes its own sentence instead of AWS's. The shared fault is that this operation's refusal logic (request validation + the not-found message) was written independently of AWS's, so neither refusal is reproducible by a client. 2 causes.

Cause 1 of 2: a request naming an attribute the operation does not allow is served as a success instead of refused.
AWS: Smithy ListProfileAttributeValues — GET /domains/{DomainName}/profile-attributes/{AttributeName}/values, AttributeName is an @httpLabel @required string1To255; modeled errors include BadRequestException (httpError 400) and ResourceNotFoundException (httpError 404). The model does not enumerate the allowed attribute names, so for the allow-list itself this is recorded behavior only: the recording shows AWS answering 400 with an error type header present and Message "City is not an allowed attribute." — fixed text "<AttributeName> is not an allowed attribute." where the only variable part is the attribute name taken verbatim from the request path; no part of it is per-run.
Emulator: answers 200 with a normal ProfileAttributeValuesResponse body — no status, no x-amzn-errortype header and no Message at all.
Why: a client probing which attributes it may aggregate on is told the attribute is valid and gets an empty/standard value list back. It therefore builds UI or a query plan over an attribute AWS rejects, and an SDK error path (BadRequestException) that must be exercised in the emulator can never be reached — the discrepancy only surfaces against real AWS.
Fix: the ListProfileAttributeValues handler's request validation in the customer-profiles service crate — it must check AttributeName against the operation's supported-attribute set before reading state, and emit BadRequestException/400 with AWS's sentence.
Traces: customer-profiles-list-profile-attribute-values-of-created-profiles#task#6.

Cause 2 of 2: the absent-domain refusal carries an emulator-authored message.
AWS: same operation; ResourceNotFoundException (httpError 404) is modeled. Recording shows 404 with Message "Domain with name sim2real-probe-cpattr-gone-cc5e7bc7 could not be found." — fixed text "Domain with name <DomainName> could not be found.", the single variable part being the domain name taken from the request's {DomainName} label. The status (404) and the error shape already match; only the wording diverges.
Emulator: 404 with Message "Domain <DomainName> is not found" — different wording, different word order, no trailing period.
Why: the message is part of the contract: clients, logs and regression suites that match AWS's sentence (or surface it to an operator) see a string that never occurs on AWS, so a correct refusal still reads as a divergence and any assertion on it fails.
Fix: the not-found message produced by the ListProfileAttributeValues handler (the shared domain-lookup refusal path it uses) in the customer-profiles service crate, so it renders AWS's fixed text with the requested domain name interpolated.
Traces: customer-profiles-list-profile-attribute-values-of-created-profiles#task#7.

Related open issues that do NOT cover these: 20261209T104327Z-customer-profiles-accepts-invalid-and-absent-resources-instead.md (other operations' missing refusals) and 20261213T045242Z-customer-profiles-integration-reads-getintegration-omits-stats-and.md (integration not-found wording). Neither names ListProfileAttributeValues or carries these replay keys.

## Evidence
Cause 1 — fixture customer-profiles-list-profile-attribute-values-of-created-profiles, step task#6, operation ListProfileAttributeValues: expected status 400, actual 200; $.Message expected 'City is not an allowed attribute.', got none; $headers.x-amzn-errortype expected present (shape-asserted), got none. ('City' is the attribute from the request filling the template, not part of it.)
Cause 2 — same fixture, step task#7, operation ListProfileAttributeValues: status 404 == 404; $.Message expected 'Domain with name sim2real-probe-cpattr-gone-cc5e7bc7 could not be found.', got 'Domain sim2real-probe-cpattr-gone-cc5e7bc7 is not found'. (The domain name is the request's value filling the template.)
Model basis: Smithy ListProfileAttributeValues, input ProfileAttributeValuesRequest {DomainName @httpLabel @required pattern ^[a-zA-Z0-9_-]+$ length 1..64, AttributeName @httpLabel @required string1To255}, errors BadRequestException(400) and ResourceNotFoundException(404).

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Cause 1: create a domain and profiles, then GET /domains/{domain}/profile-attributes/City/values. Expect 400 BadRequestException with Message '<AttributeName> is not an allowed attribute.'; the emulator answers 200 with a values response. Fixture customer-profiles-list-profile-attribute-values-of-created-profiles, step task#6.
3. Cause 2: GET /domains/{never-created-domain}/profile-attributes/{attr}/values. Status is already 404; compare $.Message to AWS's 'Domain with name <DomainName> could not be found.' Same fixture, step task#7.
