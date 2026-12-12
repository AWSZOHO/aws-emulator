Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.launchwizard#LaunchWizard
Issue-Commit: 9ae98e2e63135a328e159c195e147031a1abaf83

# Judge the icon path's WorkloadName restatement with the crate's own constraint walk instead of a hand-rolled character walk

_Filed: 2026-12-12T08:32:16Z_
_Operation: GetWorkload | Class: maintainability_

> _Note: this issue was identified against the code base at commit `9ae98e2e63135a328e159c195e147031a1abaf83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` states, in one place, how this crate judges a RESTATED string rule: through the framework's own constraint walk (`restated_member_schema` + `violations_of`/`satisfies`), explicitly "rather than by a hand-rolled character walk beside it". The icon-address module breaks that rule for the `WorkloadName` shape: `state::workload_icons::is_workload_name` restates the same `@length(1..100)` + `@pattern(^[A-Za-z][a-zA-Z0-9-_]*$)` rule as an inline byte-length comparison plus a per-character walk, so the rule the icon address round-trips is expressed in a second, independent form that can drift from the one the rest of the crate judges restated rules with (and from the model the doc cites). `aws_smithy_schema_server::constraints` is already a dependency of this crate (it is what `violations_of` drives), and this crate already owns the two thin wrappers needed (`restated_member_schema`, `satisfies`) — the same pair it uses for `DEPLOYMENT_NAME_SERVER_PATTERN`. Rewriting `is_workload_name` as `satisfies(&WORKLOAD_NAME_SCHEMA, label)` over a restated member schema accepts and refuses exactly the same labels (every character the rule admits is ASCII, so the byte length and the modelled length agree), so every response and every existing test stays unchanged.

## Evidence

The convention, in this crate's own words — services/service-com-amazonaws-launchwizard-launchwizard/src/state.rs:1529-1541:
```
/// A leaf string schema for a rule this crate RESTATES: one string member carrying the
/// `@length` and/or `@pattern` the restatement is made of.
...
/// And a rule the SERVICE applies to a member beyond the modelled
/// shape ([`DEPLOYMENT_NAME_SERVER_PATTERN`]) is not in the model at all. Either way the
/// value is judged by the framework's own constraint walk — one regex engine, one length
/// comparison — rather than by a hand-rolled character walk beside it.
fn restated_member_schema(
```
and the walk it means — state.rs:1653-1668:
```
/// The constraint violations `value` raises against `schema`, judged by the framework's
/// own constraint walk — the one place this crate drives that walk over a string.
fn violations_of(schema: &::aws_smithy_schema::Schema, value: &str) -> Vec<Violation> {
...
fn satisfies(schema: &::aws_smithy_schema::Schema, value: &str) -> bool {
```
(state.rs:23 already imports `::aws_smithy_schema_server::constraints::{Violation, ViolationKind}`, so the crate replacing this span is already a dependency.)

The hand-rolled copy — services/service-com-amazonaws-launchwizard-launchwizard/src/state/workload_icons.rs:92-104:
```
/// Whether `label` has the shape of a `WorkloadName`: len 1..100, `^[A-Za-z][a-zA-Z0-9-_]*$`
/// (`smithy_query(query="shape", shape="WorkloadName")`).
...
fn is_workload_name(label: &str) -> bool {
    (1..=100).contains(&label.len())
        && label.starts_with(|c: char| c.is_ascii_alphabetic())
        && label
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}
```
Reached from the implemented operation under review: services/service-com-amazonaws-launchwizard-launchwizard/src/ops/get_workload.rs:171-174 (`let icon_token = store.icon_token(&workload.workload_name); ... workload.to_data(&ctx.url_signer(), &icon_token)`), which hands out the address `workload_in_icon_path` → `is_workload_name` reads back (workload_icons.rs:79-90).

Test coverage that must stay green, unchanged: services/service-com-amazonaws-launchwizard-launchwizard/tests/all/workload_icon_address.rs:283-327 `an_icon_address_path_round_trips_a_catalogue_key_and_reads_back_nothing_else` (accepted rows `"SAP"`, `"a"`, `"Mixed-Name_1"`, `&"A".repeat(100)`; refused rows `"SAP/extra"`, `".."`, `""`, `"9SAP"`, `"SAP icon"`, `format!("A{}", "b".repeat(100))`), plus `following_an_entrys_icon_address_serves_that_entrys_icon` (line 169) and `an_address_naming_no_catalogue_entry_serves_no_icon` (line 197).

## Steps to Reproduce

1. Read services/service-com-amazonaws-launchwizard-launchwizard/src/state.rs:1529-1541 and 1653-1668: the crate declares that a restated `@length`/`@pattern` rule is judged by the framework's constraint walk, not by a hand-rolled character walk, and provides `restated_member_schema`/`satisfies` for exactly that.
2. Read services/service-com-amazonaws-launchwizard-launchwizard/src/state/workload_icons.rs:92-104: `is_workload_name` restates `WorkloadName`'s len 1..100 and `^[A-Za-z][a-zA-Z0-9-_]*$` as a byte-length range check plus a per-character walk.
3. Observe that the same rule now exists in two unrelated forms in one crate (the schema-driven path used for `DEPLOYMENT_NAME_SERVER_PATTERN`, and this walk), so a change to one cannot be seen from the other.
4. Replace the body of `is_workload_name` with a `satisfies(..)` call over a `restated_member_schema` carrying the `WorkloadName` length and pattern, then run tests/all/workload_icon_address.rs — the accepted and refused tables at lines 292-326 must still pass byte for byte.
