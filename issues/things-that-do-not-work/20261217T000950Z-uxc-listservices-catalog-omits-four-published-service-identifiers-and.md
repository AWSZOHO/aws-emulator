Issue-Source: trace-sweep-divergence
Issue-Trace: uxc-catalog-list-services
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: uxc-catalog-list-services
Issue-Shape-Id: com.amazonaws.uxc#AWSAccountUXSetting
Issue-Key: uxc|ListServices|2xx->2xx|$.services[*]
Issue-Finder-Service: com.amazonaws.uxc#AWSAccountUXSetting
Issue-Trace-Services: com.amazonaws.uxc#AWSAccountUXSetting
Issue-Commit: 5fe00ab4708bd52ae7e90c479cd5ca5b9f7fb51c

# ListServices catalog omits four published service identifiers and publishes three the catalog does not name

> _Note: this issue was identified against the code base at commit `5fe00ab4708bd52ae7e90c479cd5ca5b9f7fb51c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListServices

## Description
Cause 1 of 1: the service-identifier catalog `ListServices` pages over has the wrong membership. Four identifiers AWS publishes are absent from it, and three identifiers AWS does not publish are present in it, so the `services` array the emulator returns is not the set AWS returns and — because the entries are sorted — every element after the first discrepancy sits at a different index than AWS puts it at.

AWS: Smithy — `ListServices` (GET /v1/services, restJson1) returns `ListServicesOutput{services: ServiceList (@length max 500, member Service @length(1,64) @pattern ^[a-z0-9]+(-[a-z0-9]+)*$), nextToken}` and is documented as returning "a paginated list of Amazon Web Services service identifiers that you can use as values for the visibleServices setting in UpdateAccountCustomizations" (`smithy_query(query="doc", shape="ListServices")`). The model fixes neither the membership nor the order of that catalog, so the membership is RECORDED BEHAVIOR ONLY: the recorded response for this listing contains the identifiers `appmonetization`, `assurance`, `context` and `continuum`, and does NOT contain `finspace`, `iq` or `lookoutequipment`. Because the same list is the ADMISSION list for the `visibleServices` setting, each identifier in it is also a legal value of that setting and each identifier absent from it is not.

Emulator: HTTP 200 (the modelled success status, matching) with a `services` array built from the fixed seed catalog in `crate::state` and sorted/de-duplicated at construction. That catalog never names `appmonetization`, `assurance`, `context` or `continuum`, and it does name `finspace`, `iq` and `lookoutequipment`. Replay reports seven diverging `$.services[i]` positions, which are the alignment edits between the two lists rather than seven independent wrong values: four positions where the expected identifier is missing from the emulator's list (`$.services[12]` expected `appmonetization`, got `apprunner`; `$.services[18]` expected `assurance`, got `auditmanager`; `$.services[63]` expected `context`, got `dataexchange`; `$.services[64]` expected `continuum`, got `datasync`) and three where the emulator carries an identifier the recorded catalog does not (`$.services[94]` `finspace`, `$.services[118]` `iq`, `$.services[132]` `lookoutequipment`). The identifiers, not the indices, are the requirement: the indices are a consequence of the membership error plus the ascending order both lists use.

Why: `ListServices` is the discovery call a console client makes before it writes `visibleServices`, and this emulator makes the same catalog the admission list for that setting (`is_catalog_service`, consulted by `UpdateAccountCustomizations`). So a client that discovers `appmonetization`, `assurance`, `context` or `continuum` from the real service and then sets it here is refused with a `ValidationException` (HTTP 400) for a value AWS accepts, and those four services can never be made visible; conversely a client that enumerates this emulator's catalog is offered `finspace`, `iq` and `lookoutequipment`, stores them, and then has a setting real AWS would not have accepted. Clients that page with `maxResults` also land on different entries than AWS returns at the same offsets, because the membership error shifts everything after index 12, and a `nextToken` offset therefore resumes at a different identifier.

Fix: the service's state — the seeded service catalog that backs this listing and the setting's admission check, in `services/service-com-amazonaws-uxc-awsaccountuxsetting/src/state.rs` (`SEED_SERVICE_CATALOG`, and the surrounding doc comment that asserts `iq` and the service-code spellings are observed entries and that lists which near spellings are deliberately omitted). The `ListServices` handler itself is not implicated: its paging, token minting and `@readonly` behaviour replay clean, it only serves whatever the catalog holds. Note the open issue "ListServices omits service codes and returns a shifted mislabelled Services catalog" (id 20261130T225151Z-service-quotas-listservices-omits-service-codes-and-returns-a-shifted) is the same CLASS of fault in a different service (service-quotas' `ServiceCode` catalog) and does not cover this one: different service, different namespace, different identifiers.

Traces: uxc-catalog-list-services#task#1.

## Evidence
Replay verdict: mismatch, expected_status 200 / actual_status 200, operation ListServices, service uxc, fixture uxc-catalog-list-services, step task#1. Seven `$.services[i]` keys diverge.

Identifiers AWS returns that the emulator omits (reported as the 'missing' positions):
- $.services[12]: expected `appmonetization`, got `apprunner`
- $.services[18]: expected `assurance`, got `auditmanager`
- $.services[63]: expected `context`, got `dataexchange`
- $.services[64]: expected `continuum`, got `datasync`

Identifiers the emulator returns that AWS does not (reported as the 'extra' positions, the `got` value being the surplus entry):
- $.services[94]: expected `es`, got `finspace`
- $.services[118]: expected `iotfleetwise`, got `iq`
- $.services[132]: expected `license-manager`, got `lookoutequipment`

Each of the three surplus entries is present verbatim in `SEED_SERVICE_CATALOG` (state.rs lines 331 `finspace`, 355 `iq`, 369 `lookoutequipment`), and none of the four omitted identifiers appears anywhere in it. All seven identifiers satisfy the modelled `Service` constraints (@length(1,64), @pattern ^[a-z0-9]+(-[a-z0-9]+)*$), so this is a membership error, not a validation one.

The requirement is that the SET of identifiers returned equals AWS's published catalog — `appmonetization`, `assurance`, `context` and `continuum` present; `finspace`, `iq` and `lookoutequipment` absent — and that the same set is what `UpdateAccountCustomizations` admits as `visibleServices` values. The specific list indices above are derived from that set plus the ascending order, not separate requirements.

## Steps to Reproduce
1. Boot the emulator from this checkout and point an AWS client at the uxc (AWSAccountUXSetting) endpoint.
2. Call `ListServices` (GET /v1/services), paging with the returned `nextToken` until it is absent, and collect the full `services` set.
3. Search that set for `appmonetization`, `assurance`, `context` and `continuum`: all four are absent, though AWS's recorded catalog contains them.
4. Search it for `finspace`, `iq` and `lookoutequipment`: all three are present, though AWS's recorded catalog does not contain them.
5. Observe the knock-on in the admission list: `UpdateAccountCustomizations` with `visibleServices: ["context"]` is refused with a ValidationException (HTTP 400) even though AWS publishes that identifier, while `visibleServices: ["iq"]` is accepted even though AWS does not.
6. Replay uxc-catalog-list-services#task#1 to confirm the fix.
