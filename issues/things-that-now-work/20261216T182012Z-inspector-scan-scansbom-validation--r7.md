Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.inspectorscan#InspectorScan
Issue-Commit: e9bfd139d932e829f990902167c0359b4b858328

# The BOM's own `metadata.component` escapes the component accessor rule every other carried-over component site is read by

_Filed: 2026-12-16T18:20:12Z_
_Operation: ScanSbom | Class: validation_

> _Note: this issue was identified against the code base at commit `e9bfd139d932e829f990902167c0359b4b858328`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`validate_report_members` is the crate's single pass that refuses a submitted document carrying "one of the members the report is built from with a JSON type CycloneDX does not allow there". It reads `metadata`, then `metadata.properties`, then `metadata.tools` — and for the 1.5 object form it walks `metadata.tools.components[]` through `validate_component_subtree`, which reads every entry (at every depth) through `required_component_members`, so a mistyped or under-stated tool component is refused with `ValidationException`.

The `metadata` object's OWN component — CycloneDX's `metadata.component`, the component the BOM describes — is read through NO accessor at all. `cyclonedx_report` clones the submitted `metadata` wholesale (scan_sbom.rs:2490-2493) and writes it back into the answered document (scan_sbom.rs:2536), so whatever `metadata.component` carried is copied verbatim into a document the response presents as a CycloneDX 1.5 BOM. The crate itself names that site as one the report carries over (`ReportRefs::carried_over`, scan_sbom.rs:1369), and it already refuses a duplicate `bom-ref` there — but not a `name` that is a number, a missing `name`/`type`, a `type` outside the specification's classification enumeration, a `purl` the purl grammar rejects, or a `properties` that is not an array.

Result: one and the same object is refused with HTTP 400 at `metadata.tools.components[0]` and accepted with HTTP 200 at `metadata.component`, and in the second case the scan answers a "CycloneDX 1.5" document whose own describing component a consumer cannot read. This is the same class of gap the crate has already closed at the 1.4 `metadata.tools[]` entries and at the 1.5 `metadata.tools.components[]` entries; `metadata.component` is the remaining carried-over component site.

## Evidence

The one validation pass never reads `component` — services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs:1085-1124:
```
fn validate_report_members(document: &Map<String, Value>) -> Result<(), ScanSbomError> {
    let _serial_number = submitted_serial_number(document)?;
    let _version = submitted_bom_version(document)?;
    let _vulnerabilities = submitted_vulnerabilities(document)?;
    let Some(metadata) = submitted_metadata(document)? else {
        return Ok(());
    };
    let _properties = submitted_properties(metadata)?;
    match submitted_tools(metadata)? {
...
        SubmittedTools::Object(tools) => {
            let _services = submitted_services(tools)?;
            if let Some(components) = submitted_components(tools)? {
                validate_component_subtree(components, 0)?;
```
(`metadata.component` appears nowhere in that match; `grep -n 'component' src/ops/scan_sbom.rs` finds the string `metadata.component` only in the doc at line 1369.)

The rule the skipped site breaks, stated by the sibling walk — scan_sbom.rs:1313-1320 (doc of `validate_component_subtree`):
```
/// The rule holds at every DEPTH, not only at the top of an array: CycloneDX
/// 1.5 lets a component carry its own `components[]` (an assembly), and a
/// carried-over subtree is part of the document the response presents as a
/// CycloneDX 1.5 BOM, so a member the specification does not allow is refused
/// wherever in that subtree it was submitted.
```

The crate's own statement that `metadata.component` IS such a carried-over site — scan_sbom.rs:1366-1371 (doc of `ReportRefs::carried_over`):
```
/// the ref such an entry submitted does not appear in the answered document
/// and reserves nothing — while every OTHER ref the document carries
/// (`metadata.component`, a tool component, a submitted `vulnerabilities[]`
/// node, a component's `pedigree`, a service, …) is carried over into the
/// report and therefore does.
```

And the copy that carries it into the answer — scan_sbom.rs:2488-2493 and 2536:
```
    // The submitted `metadata` is the object the scan ADDS to: its own members
    // are carried over and the scan's are written beside them.
    let mut metadata = match submitted_metadata(&report)? {
        Some(existing) => existing.clone(),
...
    report.insert("metadata".to_string(), Value::Object(metadata));
```

The test suite states the same rule for the sibling site — tests/all/scan_sbom_tool_object_components.rs:6-23:
```
//! A `ScanSbom` report ADDS to the submitted document, and the 1.5 object form
//! of `metadata.tools` is kept verbatim in the answered document … So each entry of
//! `metadata.tools.components[]`, and everything nested under it at any depth,
//! is an object a COMPONENT of the answered CycloneDX 1.5 BOM is built from, and
//! one rule decides it:
//! * a member carrying a JSON type CycloneDX does not allow a component's member
//!   of that name … is REFUSED — HTTP 400 `ValidationException` naming that member,
//!   with the same sentence the same defect at every other carried-over component site is
//!   refused with, in every `outputFormat`;
//! * an entry stating none of the two members CycloneDX 1.5 makes required on a
//!   component … is refused for the member it states none of
```
Test coverage for `metadata.component` exists only for ref uniqueness and verbatim preservation of a WELL-FORMED component (tests/all/scan_carried_ref_collisions.rs:74-76, tests/all/scan_report_ref_uniqueness.rs:203-227, tests/all/scan_sbom.rs:656-661, all of which submit `{"type": "application", "name": "app"}`), so no test pins the acceptance of a malformed one or states a reason for it.

## Steps to Reproduce

1. Build a valid CycloneDX 1.5 BOM with one ordinary component, and set `metadata.component` to `{"type": "application", "name": 42}` (a `name` of the wrong JSON type).
2. POST /scan/sbom with that `sbom` and any `outputFormat`: the call answers HTTP 200 and `response['sbom']['metadata']['component']['name']` is the number 42, carried verbatim into a document the response declares `bomFormat: CycloneDX`, `specVersion: 1.5`.
3. Move the IDENTICAL object to `metadata.tools.components[0]` of the same document and repeat the call: HTTP 400 `ValidationException` with `message` = 'Input SBOM failed validation: Invalid value for "name"' (validate_report_members -> validate_component_subtree -> required_component_members).
4. Repeat step 2 with `metadata.component` = `{"name": "app"}` (no `type`), `{"type": "widget", "name": "app"}` (a classification outside CYCLONEDX_COMPONENT_TYPES), `{"type": "application", "name": "app", "purl": "not-a-purl"}`, and `{"type": "application", "name": "app", "properties": {}}`: each is answered 200 and copied into the report, while the same value at `metadata.tools.components[0]` is refused 400 for `type` / `type` / `purl` / `properties` respectively.
