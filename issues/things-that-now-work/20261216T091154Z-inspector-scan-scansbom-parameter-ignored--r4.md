Issue-Severity: MEDIUM
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.inspectorscan#InspectorScan
Issue-Commit: 7ae901a92742bd48f319266384871ceb7bd43c8d

# ScanSbom never reads `truncated` or `scanDuplicates`: both flags are parsed into the input and dropped

_Filed: 2026-12-16T09:11:54Z_
_Operation: ScanSbom | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `7ae901a92742bd48f319266384871ceb7bd43c8d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ScanSbomRequest` models two boolean flags whose documentation states, in its own sentences, what the scan does with them:

* `truncated` — "Specifies whether to return only the ID and affected components for each vulnerability. The default is false."
* `scanDuplicates` — "Specifies whether to scan components that the SBOM identifies as duplicates. If true, the scan includes them. If false or not set, the scan skips them."

Both members are deserialized into `ScanSbomInput` (`truncated: Option<bool>`, `scan_duplicates: Option<bool>`) and then read by NOTHING: a grep over the whole crate's `src/` finds the identifiers only in the input struct and in the handler's own module-doc restatement of the modeled contract. Concretely:

1. `truncated=true` changes nothing. `inspector_finding` always renders the full node (`title`, `description`, `source`, `cwes`, `vendorCreatedAt`, `vendorUpdatedAt`, `inspectorScore`, `epss`, `inspectorScoreDetails`, `cvss`, `remediation`, …) and `cyclonedx_vulnerability` always renders the full CycloneDX node, with no branch anywhere on the flag, so a caller that asks for only "the ID and affected components" is answered the untruncated report.
2. `scanDuplicates` is not consulted even for its DOCUMENTED DEFAULT. The scan loop iterates every entry of the resolved component tree unconditionally, so a document that identifies two of its entries as duplicates is scanned twice and both copies are reported — the opposite of the "If false or not set, the scan skips them" the handler's own doc restates. The crate holds no duplicate notion at all, yet it takes the flag on input and answers 200 as if it had honoured it.
3. The flags are not part of the recorded scan identity either: `ScanRecord` carries `output_format` and `sbom_digest` and nothing about them, and `scan_for(&digest, output_format)` keys the idempotency lookup on that pair, so two requests for one document that differ only in `truncated`/`scanDuplicates` are treated as a repeat of each other.

This report deliberately excludes the third dropped flag, `useVendorAdvisories`: a FIXED issue (20261102T024220Z) requires every INSPECTOR_ALT node to carry `vendorAdvisories`, and nothing here should be read as asking for that to be reversed.

## Evidence

Smithy (query="doc", shape="ScanSbomRequest"):
- member `truncated`: "Specifies whether to return only the ID and affected components for each vulnerability. The default is <code>false</code>."
- member `scanDuplicates`: "Specifies whether to scan components that the SBOM identifies as duplicates. If <code>true</code>, the scan includes them. If <code>false</code> or not set, the scan skips them."

The members exist on the input and nowhere else — services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/types/scan_sbom_types.rs:16-22:
```
pub struct ScanSbomInput {
    pub sbom: ::aws_smithy_types::Document,
    pub output_format: Option<String>,
    pub truncated: Option<bool>,
    pub scan_duplicates: Option<bool>,
    pub use_vendor_advisories: Option<bool>,
}
```
`grep -n 'truncated|scan_duplicates|use_vendor_advisories' services/.../src` returns, besides that struct, only prose: scan_sbom.rs:90 (`//! * \`truncated\` (Truncated) — Specifies whether to return only the ID and affected`), scan_sbom.rs:568 (`/// silently truncated document.`) — i.e. no code site reads either field. By contrast the sibling member `output_format` IS read at scan_sbom.rs:2906 (`let output_format = match input.output_format.as_deref() {`).

The handler doc states the rule the code under it breaks — services/service-com-amazonaws-inspectorscan-inspectorscan/src/ops/scan_sbom.rs:90-94:
```
//! * `truncated` (Truncated) — Specifies whether to return only the ID and affected
//!   components for each vulnerability. The default is false.
//! * `scanDuplicates` (ScanDuplicates) — Specifies whether to scan components that the SBOM
//!   identifies as duplicates. If true, the scan includes them. If false or not set, the scan
//!   skips them.
```
while the scan loop walks every component with no duplicate branch — scan_sbom.rs:2954-2977:
```
            for component in &parsed.components {
                if let Some(reason) = skip_reason(&store, component) {
...
                for index in store.matching_advisories(
```
(`skip_reason`, scan_sbom.rs:352-374, decides only `UnsupportedPurlNamespace` / `NoSupportedRules`), and the node renderers emit every member unconditionally — scan_sbom.rs:2748-2769 (`json!({ "id": ..., "title": ..., "severity": ..., "description": ..., ... "remediation": ... })`) and scan_sbom.rs:2217-2229.

Identity ignores the flags too — src/state.rs:98-115 (`pub struct ScanRecord { scan_id, received_at, output_format, component_count, sbom_serial_number, finding_ids, sbom_digest }`) and src/state.rs:346 (`pub fn scan_for(&self, sbom_digest: &str, output_format: OutputFormat) -> Option<&ScanRecord>`).

Test coverage: none. `grep -n 'truncated|scanDuplicates|useVendorAdvisories' services/.../tests` matches only the fixture string `package: "notation-truncated"` in tests/all/scan_sbom_cvss_notations.rs:93, so no test pins the current drop-the-flag behaviour or states a reason for it.

## Steps to Reproduce

1. Build a CycloneDX 1.5 SBOM with one vulnerable component (e.g. bom-ref 'c1', type 'library', name 'log4j-core', version '2.12.1', purl 'pkg:maven/org.apache.logging.log4j/log4j-core@2.12.1').
2. Call ScanSbom with outputFormat='INSPECTOR' and truncated=true; inspect response['sbom']['vulnerabilities'][0]: it still carries title, description, source, cwes, inspectorScore, cvss, remediation, … i.e. the identical body returned with truncated=false — compare the two responses byte-for-byte to see the flag has no effect.
3. Build a second SBOM whose components[] identifies two entries as duplicates of one package and call ScanSbom with scanDuplicates unset; observe the scan matches and reports BOTH entries (two vulnerabilities nodes, two messages/affects refs) although the member's documentation says an unset flag skips duplicate components.
4. Call ScanSbom twice on one document, once with truncated=true and once with truncated=false, and compare 'scanId'/'scanTimestamp': the second call is served as a repeat of the first because ScanRecord/scan_for key only on (sbom_digest, output_format).
