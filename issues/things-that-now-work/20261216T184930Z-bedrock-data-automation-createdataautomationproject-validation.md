Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Commit: 8b8c3b2c0b63e2e3c92cdfb0a88ec4900116f85f

# Project create/update persists blueprint and library references without ever resolving them, skipping the crate's own reference helpers

_Filed: 2026-12-16T18:49:30Z_
_Operation: CreateDataAutomationProject | Class: validation_

> _Note: this issue was identified against the code base at commit `8b8c3b2c0b63e2e3c92cdfb0a88ec4900116f85f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateDataAutomationProject` stores `customOutputConfiguration` (whose `blueprints[].blueprintArn` / `document.fallbackBlueprints[]` are blueprint references) and `dataAutomationLibraryConfiguration` (whose `libraries[].libraryArn` are library references) straight onto the record without asking either of the two questions this crate already owns for exactly those references: `ComAmazonawsBedrockdataautomationAmazonbedrockkeystonebuildtimeserviceState::names_unknown_blueprint` and `live_library`. `UpdateDataAutomationProject` writes the same two members the same way.

Every OTHER path of this crate that is handed one of those references resolves it and refuses when it names nothing: `InvokeBlueprintOptimizationAsync` refuses a blueprint reference the store can tell names no blueprint, `ListBlueprints` refuses an unresolvable `blueprintArn`, and `ListDataAutomationProjects` refuses an unresolvable `libraryFilter.libraryArn` with the service's fixed library sentence rather than "a page that answers as if the filter had simply matched nothing". The deletion rule goes further and refuses to release a library a project's stored configuration still names, so that "the referring projects keep resolving the library they were configured with" — a guarantee the write path breaks on its own, because a project may be configured with a library ARN that resolved to nothing from the start (or with one whose removal has already settled, since the create takes no `settle_library_deletions`/`live_library` lookup at all).

The result is stored state the crate's own invariants say cannot exist: a project whose `dataAutomationLibraryConfiguration` names a library no read of this service can resolve, which `ListDataAutomationProjects`' library filter will then never match and whose delete-guard protects nothing.

## Evidence

The write, with no reference resolved — `services/service-com-amazonaws-bedrockdataautomation-amazonbedrockkeystonebuildtimeservice/src/ops/create_data_automation_project.rs:244-247`:
```
            standard_output_configuration: Some(input.standard_output_configuration),
            custom_output_configuration: input.custom_output_configuration,
            override_configuration: input.override_configuration,
            data_automation_library_configuration: input.data_automation_library_configuration,
```
and the same in `src/ops/update_data_automation_project.rs:202-205`:
```
        record.standard_output_configuration = Some(input.standard_output_configuration);
        record.custom_output_configuration = input.custom_output_configuration;
        record.override_configuration = input.override_configuration;
        record.data_automation_library_configuration = input.data_automation_library_configuration;
```

The helper the crate already has for the blueprint half — `src/state.rs:1078-1096`:
```
    /// Whether this store can tell that the submission's blueprint reference names NO
    /// blueprint of this account: either nothing is stored under `blueprint_arn`, or
    /// what is stored does not exist at the `stage` the submission selected
    pub fn names_unknown_blueprint(&self, blueprint_arn: &str, stage: Option<&str>) -> bool {
```
called by `src/ops/invoke_blueprint_optimization_async.rs:222-229`:
```
            // The job optimizes the blueprint its submission references, so a reference
            // this store cannot resolve describes no job
            if store.names_unknown_blueprint(
                &input.blueprint.blueprint_arn,
                input.blueprint.stage.as_deref(),
            ) {
```

The library half, resolved on the read side — `src/ops/list_data_automation_projects.rs:229-239`:
```
        // library resource the same way the blueprint filter names a blueprint, and is
        // resolved against the libraries this store holds AS OF NOW: an ARN no library of
        // this store is held under references a resource that is not there, which is this
        // operation's modeled 404 ... never a page that answers as if the filter had simply matched nothing.
            if store.live_library(&filter.library_arn, now).is_none() {
```

and the invariant the write path breaks — `src/state/library_deletion.rs:21-28`:
```
//! RULE. A library that is still IN USE is not released at all: while any DataAutomationProject
//! of this account names it in its stored configuration
//! ([`super::DataAutomationProjectRecord::library_references`]), the delete is refused ... so the referring
//! projects keep resolving the library they were configured with.
```

Test coverage: `tests/all/project_listing_library_filter.rs` and `tests/all/data_automation_library_deletion.rs` pin the read-side and delete-side resolution; no test exercises a create/update whose configuration names an unresolvable blueprint or library.

## Steps to Reproduce

1. CreateDataAutomationLibrary, then DeleteDataAutomationLibrary for it, and wait past LIBRARY_DELETION_SPAN so its removal settles (or simply pick any well-formed data-automation-library ARN no create minted).
2. CreateDataAutomationProject with `dataAutomationLibraryConfiguration.libraries = [{libraryArn: <that ARN>}]` (and `customOutputConfiguration.blueprints = [{blueprintArn: <a well-formed blueprint ARN no create minted>}]`).
3. Observe 201 Created: the project is persisted with both references.
4. GetDataAutomationProject: the project reports a library and a blueprint reference that GetDataAutomationLibrary / GetBlueprint both answer 404 for.
5. ListDataAutomationProjects with `libraryFilter.libraryArn` = that same ARN: 404 ResourceNotFoundException — the same ARN the create accepted is refused as a resource that is not there.
