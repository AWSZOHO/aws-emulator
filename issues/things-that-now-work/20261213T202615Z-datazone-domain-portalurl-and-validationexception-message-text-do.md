Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-asset-filter-update-and-list
Issue-Step: setup#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-asset-filter-update-and-list datazone-custom-asset-type-revisions-read-back datazone-domain-tags-added-overwritten-and-removed datazone-form-type-create-read-delete datazone-glossary-term-create-and-glossary-delete datazone-iam-role-user-profile-register-and-get datazone-lineage-event-read-and-delete datazone-search-types-managed-catalog-in-new-domain datazone-subscription-approved-then-revoked
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|CreateDomain|2xx->2xx|$.portalUrl
Issue-Key: datazone|GetDomain|2xx->2xx|$.portalUrl
Issue-Key: datazone|SearchUserProfiles|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 2ac82e7465bc8fbbc0ddeb2eb84477f1ea171358

# datazone domain portalUrl and ValidationException message text do not follow AWS's format

> _Note: this issue was identified against the code base at commit `2ac82e7465bc8fbbc0ddeb2eb84477f1ea171358`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDomain

## Description
Two datazone string members are emitted in a shape AWS never produces: the domain's data-portal URL and the constraint-violation message of ValidationException. 3 net-new causes are bundled here.

Cause 1 of 3 — CreateDomain's portalUrl is not a DataZone data-portal URL.
AWS: Smithy CreateDomain -> POST /v2/domains, code 201, output member portalUrl: String, documented "The URL of the data portal for this Amazon DataZone domain." Recorded behavior: the value is an https URL whose HOST identifies the domain's data portal in the AWS DataZone portal namespace (host of the form <domainId>.datazone.<region>.on.aws), with no port and no path component; the domain identifier appears in the host, not in a path. The requirement here is that structural form — the recording's concrete host is an environment value and is NOT the requirement.
Emulator: a loopback URL with an explicit port and a synthetic path (replay: "$.portalUrl: value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:36109/_aws/datazone-portal/dzd_...')"), which the corpus flags as a shape divergence rather than a per-run host difference.
Why: a client that derives the domain identifier from the portal host, or that validates/stores the portal URL against the DataZone portal format, rejects or mis-parses the value; the member stops being usable as the portal locator AWS documents.
Fix: the CreateDomain response serializer / domain state — build portalUrl from the stored domain id and region in the documented host form instead of from the listener's bind address.
Traces: datazone-asset-filter-update-and-list#setup#2 (cluster covers 9 steps across 9 fixtures).

Cause 2 of 3 — GetDomain's portalUrl has the same non-AWS form.
AWS: Smithy GetDomain -> GET /v2/domains/{identifier}, code 200, same portalUrl: String member with the same documented meaning and recorded structural form.
Emulator: same loopback host:port + path value as cause 1 (replay: "$.portalUrl: value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:39971/_aws/datazone-portal/dzd_...')").
Why/Fix: as cause 1, on the read path (GetDomain serializer, sharing whatever helper builds the portal URL).
Traces: datazone-domain-tags-added-overwritten-and-removed#task#10.

Cause 3 of 3 — the maxResults ValidationException message omits the rejected value.
AWS: Smithy SearchUserProfiles -> POST /v2/domains/{domainIdentifier}/search-user-profiles, input maxResults: MaxResults with @range min 1 max 50; a violation is ValidationException, httpError 400. AWS's constraint-violation message template is fixed text with values substituted from the request: "<N> validation error detected: Value '<rejected value>' at '<member name>' failed to satisfy constraint: Member must have value less than or equal to <max>". The fixed parts are "validation error(s) detected: Value", "at", "failed to satisfy constraint: Member must have value less than or equal to"; the variable parts are the error count, the rejected value as sent, the member name and the modelled range maximum.
Emulator: 400 with the value clause elided — "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 50" instead of "... Value '51' at 'maxResults' ...".
Why: the message is part of the error contract; a client or test that surfaces or matches AWS's wording loses the offending value, so the operator cannot see WHICH value was rejected and string-matching clients do not recognise the error.
Fix: the shared constraint-validation message builder (range check for integer members) — interpolate the rejected request value into the "Value '<v>' at '<member>'" clause, taking the value from the request and the bound from the model.
Traces: datazone-iam-role-user-profile-register-and-get#task#9.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator booted from this checkout.
- datazone-asset-filter-update-and-list#setup#2 — CreateDomain, 201/201, 9 affected steps (datazone-custom-asset-type-revisions-read-back#setup#2, datazone-domain-tags-added-overwritten-and-removed#setup#2, datazone-form-type-create-read-delete#setup#2, datazone-glossary-term-create-and-glossary-delete#setup#2, datazone-iam-role-user-profile-register-and-get#setup#3, datazone-lineage-event-read-and-delete#setup#2, datazone-search-types-managed-catalog-in-new-domain#setup#2, datazone-subscription-approved-then-revoked#setup#2): "$.portalUrl: value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:36109/_aws/datazone-portal/dzd_0mxm9olmv00001')".
- datazone-domain-tags-added-overwritten-and-removed#task#10 — GetDomain, 200/200: "$.portalUrl: value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:39971/_aws/datazone-portal/dzd_0mxma93hc00001')". (The loopback host and the port vary per run and are not the finding; the URL's structure — port plus path instead of a portal host — is.)
- datazone-iam-role-user-profile-register-and-get#task#9 — SearchUserProfiles, 400/400: "$.message: value_mismatch (expected \"1 validation error detected: Value '51' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 50\", got \"1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 50\")". The status (400) and error type (ValidationException) already match; only the message text diverges.
Model: GetDomainOutput.portalUrl: String, doc "The URL of the data portal for this Amazon DataZone domain."; SearchUserProfiles maxResults @range{min:1,max:50} with ValidationException httpError 400.

## Steps to Reproduce
1. POST /v2/domains to create a domain and read portalUrl from the 201 — it is a loopback URL with a port and an /_aws/datazone-portal/<domainId> path instead of an https portal-host URL carrying the domain id in the host.
2. GET /v2/domains/{domainId} and read portalUrl — same form.
3. POST /v2/domains/{domainId}/search-user-profiles with userType=DATAZONE_IAM_USER and maxResults=51 — the 400 ValidationException message omits the "Value '51'" clause AWS includes.
4. Replay datazone-asset-filter-update-and-list step setup#2, then the steps in trace_ids (datazone-domain-tags-added-overwritten-and-removed#task#10 and datazone-iam-role-user-profile-register-and-get#task#9).

## Resolution
Cause 3 (the maxResults ValidationException message) is FIXED: a clause refusing a value
outside a modelled `@range` now states the rejected value as the request sent it when the
member arrived in the request BODY, and keeps naming the member alone when the model binds
that member to the request URI — the two halves the corpus records of the same member
(SearchUserProfiles in the body, ListDataSources as `@httpQuery("maxResults")`).

Causes 1 and 2 (the domain's `portalUrl`) are DECLINED, so their two Issue-Keys still
diverge on replay and are not fixed. The host the recording carries is an environment value,
and this emulator's environment is the endpoint the caller is talking to: a URL an operation
hands a caller to follow has to lead back to this emulator (AGENTS.md), which is what the
current value does and what this emulator actually serves that address from. The recorded
`<domainId>.datazone.<region>.on.aws` host was itself filed and fixed as a defect
(`host_not_own`) in 20261109T180500Z-datazone-domain-responses-return-a-portalurl-on-the.md,
so the two findings cannot both be satisfied by any one value.
