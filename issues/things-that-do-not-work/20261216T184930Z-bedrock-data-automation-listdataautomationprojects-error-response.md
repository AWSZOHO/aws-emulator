Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Commit: 8b8c3b2c0b63e2e3c92cdfb0a88ec4900116f85f

# libraryFilter answers 404 for a cross-Region libraryArn, the one answer this crate's single-homed admission rule says it must never give

_Filed: 2026-12-16T18:49:30Z_
_Operation: ListDataAutomationProjects | Class: error-response_

> _Note: this issue was identified against the code base at commit `8b8c3b2c0b63e2e3c92cdfb0a88ec4900116f85f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListDataAutomationProjects` resolves `libraryFilter.libraryArn` through `live_library` and answers the modelled `ResourceNotFoundException` (404) when nothing is held under it. For a well-formed ARN naming a Region OTHER than the one the request was signed for, nothing is ever held under it (every library this store holds carries the request Region's label in its ARN), so this path answers that cross-Region ARN with the 404 — while the crate's single-homed admission rule, which every other operation handed a `libraryArn` calls before its lookup, says such an ARN is a fact about the INPUT and must be refused with `ValidationException` (400) and `WRONG_REGION_MESSAGE`, "never answered as a resource that happens to be missing".

`libraryFilter.libraryArn` targets the very same modelled `DataAutomationLibraryArn` shape (`smithy_query(shape="DataAutomationLibraryFilter")`) as the eight handlers that do take the check, so the same input value is admitted by one rule on eight paths and by another on this one. The handler is not missing a feature: `crate::state::library_arn::region_refusal(ctx, ..)` already exists and is called verbatim in eight sibling handlers of this crate.

## Evidence

The rule, single-homed — `services/service-com-amazonaws-bedrockdataautomation-amazonbedrockkeystonebuildtimeservice/src/state/library_arn.rs:6-24`:
```
//! RULE. A `libraryArn` addresses a library of the endpoint the request reached, so an ARN
//! that is well formed ... but names a Region OTHER than the one the request was signed for addresses nothing this
//! endpoint can serve. That is a fact about the INPUT rather than about the store, so it is
//! refused with the modelled `ValidationException` (HTTP 400, ...) and [`WRONG_REGION_MESSAGE`], decided BEFORE the
//! lookup — never answered as a resource that happens to be missing, which a client reads as
//! "create it, or treat it as deleted" and retries.
...
//! It covers the `libraryArn` of every operation that resolves one ... so one input member has one admission
//! rule wherever it is bound.
```

A sibling taking it — `src/ops/get_data_automation_library.rs:147-149`:
```
        if let Some(refusal) = crate::state::library_arn::region_refusal(ctx, &input.library_arn) {
            return Err(GetDataAutomationLibraryErrorModeled::ValidationException(refusal).into());
        }
```
(the identical three lines appear in `update_data_automation_library.rs:159`, `delete_data_automation_library.rs:176`, `get_data_automation_library_entity.rs:161`, `list_data_automation_library_entities.rs:166`, `get_data_automation_library_ingestion_job.rs:154`, `list_data_automation_library_ingestion_jobs.rs:157`, `invoke_data_automation_library_ingestion_job.rs:182`).

This handler, which resolves a `libraryArn` and takes no such check — `src/ops/list_data_automation_projects.rs:237-250`:
```
        let library_filter = input.library_filter.as_ref();
        if let Some(filter) = library_filter {
            if store.live_library(&filter.library_arn, now).is_none() {
                return Err(
                    ListDataAutomationProjectsErrorModeled::ResourceNotFoundException(
                        ResourceNotFoundException {
                            message: Some(
                                crate::state::LIBRARY_ARN_NOT_FOUND_MESSAGE.to_string(),
```

Test coverage: `tests/all/library_arn_region_admission.rs:3-18` states the rule is under test "over every operation that resolves one" and tables only the library's own read/update/delete plus the three ingestion-job operations — the project listing's filter is in no row, so nothing pins the current 404 with a reason.

## Steps to Reproduce

1. Start the emulator and sign requests for us-east-1 (credential scope `.../us-east-1/bedrock/aws4_request`).
2. POST /data-automation-projects/ with body `{"libraryFilter":{"libraryArn":"arn:aws:bedrock:eu-west-1:000000000000:data-automation-library/abcdefabcdef"}}`.
3. Observe 404 ResourceNotFoundException with "The specified library Arn not found.".
4. POST /data-automation-libraries/arn%3Aaws%3Abedrock%3Aeu-west-1%3A000000000000%3Adata-automation-library%2Fabcdefabcdef/ (GetDataAutomationLibrary) signed for the same Region: 400 ValidationException with "The provided ARN is invalid for the service region" — two answers for one input value.
