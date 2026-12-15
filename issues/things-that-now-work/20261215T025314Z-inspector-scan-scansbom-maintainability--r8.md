Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.inspectorscan#InspectorScan
Issue-Commit: bc202c4418a2cf7f97e62659b79a024981a3ff8d

# The requiredness rule for a `components[]` entry (`type` must be stated, `name` must be stated) is implemented twice — resolve_component_tree and validate_component_subtree — so the two component walks can drift

_Filed: 2026-12-15T02:53:14Z_
_Operation: ScanSbom | Class: maintainability_

> _Note: this issue was identified against the code base at commit `bc202c4418a2cf7f97e62659b79a024981a3ff8d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate decides, in two separate functions, the SAME rule for one kind of object: what a CycloneDX `components[]` entry must state to be a component of the report. Both copies run the identical four steps in the identical order — `component_object`, `validate_component_members`, "`type` must be STATED" (`submitted_component_type(...).is_none()` -> `InvalidValue("type")`), "`name` must be STATED" (`required_component_name`) — under the identical `MAX_COMPONENT_NESTING` guard that refuses with the identical `InvalidValue("components")` clause.

`resolve_component_tree` owns the copy for the document's own component tree (the entries the scan re-identifies); `validate_component_subtree` owns the copy for a component subtree the report keeps verbatim (today: the children of a deprecated 1.4 `metadata.tools[]` entry). The crate's own documentation says these two sites implement ONE rule — `validate_component_subtree`'s doc comment points at `resolve_component_tree` for the very requiredness pair it then re-states in code — yet nothing shares the code, so the two copies can drift: a third member the specification requires on a component, a different refusal class for an unstated `type`, or a change to the order the per-entry checks fire in has to be written twice, and whichever copy is missed decides the same member differently depending on where in the document the component was submitted.

This is the residue of the extraction the crate already did once: the fixed issue `20261202T162704Z-inspector-scan-scansbom-maintainability--r6` pulled the `type` ENUMERATION test into `submitted_component_type` so that `resolve_component_tree` and `tool_component` could not drift on it. The REQUIREDNESS wrapper around that accessor (plus `required_component_name` and the shared depth guard) is still written out twice, at the two sites that both read a plain `components[]` entry. The comment at `validate_component_members` explains only why requiredness is not folded into THAT accessor (a tool entry may state no `type`, a `components[]` entry must); it gives no reason for the two `components[]`-entry sites to each hold their own copy.

A fix is a single private helper (e.g. `required_component_members(object)`) holding the four steps, called by both walks, leaving `tool_component`'s looser rule (which permits an absent `type` and stamps `TOOL_COMPONENT_TYPE`) exactly as it is. No response member and no refusal clause changes, so every existing test stays green.

## Evidence

Copy 1 — services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs:1261-1277 (`validate_component_subtree`):
```rust
fn validate_component_subtree(entries: &[Value], depth: usize) -> Result<(), ScanSbomError> {
    if depth > MAX_COMPONENT_NESTING {
        return Err(invalid(SbomDefect::InvalidValue("components")));
    }
    for entry in entries {
        let object = component_object(entry)?;
        validate_component_members(object)?;
        if submitted_component_type(object)?.is_none() {
            return Err(invalid(SbomDefect::InvalidValue("type")));
        }
        let _name = required_component_name(object)?;
        if let Some(children) = submitted_components(object)? {
            validate_component_subtree(children, depth + 1)?;
        }
    }
    Ok(())
}
```

Copy 2 — the same four steps, same order, same refusals, in src/ops/scan_sbom.rs:1518-1548 (`resolve_component_tree`):
```rust
    if depth > MAX_COMPONENT_NESTING {                                   // 1518
        return Err(invalid(SbomDefect::InvalidValue("components")));     // 1519
    }                                                                     // 1520
    ...
    for entry in entries {                                                // 1522
        let object = component_object(entry)?;                            // 1523
        ...
        validate_component_members(object)?;                              // 1528
        ...
        if submitted_component_type(object)?.is_none() {                  // 1542
            return Err(invalid(SbomDefect::InvalidValue("type")));        // 1543
        }                                                                 // 1544
        let name = required_component_name(object)?;                      // 1548
```

The crate itself states the two sites implement ONE rule — src/ops/scan_sbom.rs:1236-1247 (`validate_component_subtree`'s doc):
```text
/// Read every entry of a `components[]` array the report CARRIES OVER as
/// submitted, and everything nested under it, by the rule one component of the
/// report is read by ([`validate_component_members`] plus the two members the
/// component form requires).
///
/// An entry here is an ordinary component object rather than the tool object
/// [`tool_component`] reads, so BOTH members CycloneDX 1.5 makes required on a
/// component are required of it, exactly as they are of a `components[]` entry
/// ([`resolve_component_tree`])
```

And the comment that explains only the accessor-level exclusion, not the duplication — src/ops/scan_sbom.rs:1205-1208 (`validate_component_members`'s doc):
```text
/// Requiredness is NOT decided here: a `components[]` entry must STATE a
/// classification where a tool entry may leave it to the scan, so each site
/// adds that on top ([`required_component_name`],
/// [`submitted_component_type`]).
```

Test coverage that pins both copies and keeps a shared helper honest:
* tests/all/scan_sbom_component_required_name.rs — `name` required "on a `components[]` entry and on a deprecated `metadata.tools[]` entry alike" (:163).
* tests/all/scan_sbom_component_classification.rs — the classification enumeration "on a `components[]` entry and a deprecated 1.4 `metadata.tools[]` entry alike" (:8).
* tests/all/scan_sbom_tool_entry_component_members.rs:191-219 — the `validate_component_subtree` copy: `"a tool entry's child component naming no name"` expects member `"name"`, `"a tool entry's child component stating no classification"` and `"...naming no classification the specification states"` both expect member `"type"`.
* tests/all/scan_sbom_components_member.rs / scan_sbom_refusals.rs — the `components` member clause and the nesting refusal for the `resolve_component_tree` copy.

## Steps to Reproduce

1. Open services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs and read `validate_component_subtree` at lines 1261-1277.
2. Read `resolve_component_tree` at lines 1518-1548: the same `MAX_COMPONENT_NESTING` guard with the same `InvalidValue("components")` refusal, the same `component_object` + `validate_component_members`, the same `submitted_component_type(object)?.is_none() -> InvalidValue("type")` branch and the same `required_component_name(object)?` call, in the same order.
3. Read the doc comment at lines 1236-1247, which says this subtree walk applies "the rule one component of the report is read by", "exactly as they are of a `components[]` entry ([`resolve_component_tree`])" — i.e. the crate names it as one rule while holding two copies of it.
4. Observe that adding a third required component member, or changing which clause an unstated `type` is refused with, requires editing both copies; editing only one makes a carried-over subtree and the scanned component tree decide the same member differently.
