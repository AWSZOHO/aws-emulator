Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Commit: 91e558e68196c256d1184abc6ee775d6decce9c3

# state.rs re-splits an ARN into partition/region/account three times, although it already reads ARNs through service_common::arn::parse

_Filed: 2026-12-14T18:59:07Z_
_Operation: CreateConnector | Class: maintainability_

> _Note: this issue was identified against the code base at commit `91e558e68196c256d1184abc6ee775d6decce9c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` carries three hand-rolled readers of an ARN's fields — `arn_region`, `arn_partition` and `arn_account` — each of which is the SAME computation ("take the Nth colon-separated field, treat an empty one as absent") written again with a different index. They are the readers `CreateConnector` decides a `CertificateAuthorityArn`'s placement with (`private_ca_failure_reason`, called at `create_connector.rs:241`) and the readers every Region-scoped lookup in the store is gated by (`connector`, `connector_mut`).

The same file already reads ARNs through the workspace's shared parse — `::service_common::arn::parse` at `state.rs:1381` — and documents that parse, in this crate's own words, as "the tree's one reading of it ... so no two services disagree about which values are ARNs and which vendor one names". That parse returns exactly the three fields these functions re-derive (`Arn { partition, vendor, region, account, resource }`), and its own doc names this case explicitly: a service that needs "the region an ARN names" reads it "from here rather than splitting the value again".

So one crate holds two readings of the ARN form: the shared one it declares authoritative, and three local copies that split the value a second time and accept text the shared one does not read as an ARN at all (`arn_region("x:y:z:us-east-1:a:b")` answers `Some("us-east-1")`). `service-common` is already a dependency of this crate (`Cargo.toml:37`), so nothing new is taken on.

The fix is confined to the three function bodies — read the fields off `::service_common::arn::parse(...)`, keeping the "empty field means absent" filter each one applies — so every response and every existing test stays as it is: the values these readers are called on are either `@pattern`-validated ARNs (`ConnectorArn`, `ChallengeArn`, `CertificateAuthorityArn`), ARNs this service minted itself (`connector_arn_prefix`), or values the store looks up and misses either way.

## Evidence

Three copies of one field read, services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:938-954:
```rust
pub fn arn_region(arn: &str) -> Option<&str> {
    arn.split(':').nth(3).filter(|region| !region.is_empty())
}
...
pub fn arn_partition(arn: &str) -> Option<&str> {
    arn.split(':').nth(1).filter(|partition| !partition.is_empty())
}
...
pub fn arn_account(arn: &str) -> Option<&str> {
    arn.split(':').nth(4).filter(|account| !account.is_empty())
}
```

The same file, 440 lines later, declaring the shared parse to be the one reading — state.rs:1376-1381:
```
/// The ARN form itself — six colon-separated fields, the literal `arn` first, a non-empty
/// partition, vendor and resource, an empty Region or account allowed — is the tree's one
/// reading of it ([`::service_common::arn::parse`]), so no two services disagree about which
/// values are ARNs and which vendor one names.
pub fn resource_arn_rejection(resource_arn: &str) -> Option<ResourceArnRejection> {
    let Some(arn) = ::service_common::arn::parse(resource_arn) else {
```

The crate API that replaces the span, services/common/src/arn.rs:82-107:
```
/// `value`'s six fields, or `None` when `value` is not a well-formed resource ARN.
...
/// and the partition, the vendor and the resource are non-empty. The ONE parse: a
/// service that needs more than the vendor (the region an ARN names, the resource type
/// it addresses) reads it from here rather than splitting the value again, so no two
/// services can disagree about what an ARN is.
pub fn parse(value: &str) -> Option<Arn<'_>> {
```
whose result carries `pub partition`, `pub region`, `pub account` (services/common/src/arn.rs:55-65).

The dependency is already present: services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/Cargo.toml:37 `service-common = { path = "../common" }`.

Callers of the three copies: src/ops/create_connector.rs:241 (`crate::state::private_ca_failure_reason(&region, &input.certificate_authority_arn)`), which at state.rs:986-992 uses all three; state.rs:602-618 (`connector` / `connector_mut`), the Region gate every read, delete and tag write passes through.

Existing tests that pin this behaviour unchanged: tests/all/connector_private_ca_reachability.rs (rows "a CA of the same Region and account in another partition", "a CA in a partition whose name carries three words", "a CA of another account in this connector's own Region", "a CA of an account whose id differs in one digit", "a CA of another account in another Region"); tests/all/region_isolation.rs (`every_operation_refuses_an_arn_of_another_region`, `an_arn_whose_region_segment_is_rewritten_resolves_nowhere`, `paging_one_regions_listing_never_crosses_into_another`); tests/all/region_segment_rule.rs; tests/all/resource_arn_validation.rs; tests/all/malformed_resource_arn.rs.

## Steps to Reproduce

1. Open services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs and read lines 938-954: `arn_region`, `arn_partition` and `arn_account` each call `arn.split(':').nth(N).filter(non-empty)` — one rule written three times.
2. Read lines 1376-1381 of the same file: the crate declares `::service_common::arn::parse` "the tree's one reading" of the ARN form and calls it for `resource_arn_rejection`.
3. Read services/common/src/arn.rs:82-107: that parse is documented as "The ONE parse: a service that needs more than the vendor (the region an ARN names, ...) reads it from here rather than splitting the value again", and its `Arn` struct (arn.rs:55-65) already exposes `partition`, `region` and `account`.
4. Confirm `service-common` is already a dependency: services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/Cargo.toml:37.
5. Confirm the three copies are live: src/ops/create_connector.rs:241 reaches `private_ca_failure_reason` (state.rs:981-995), which compares all three fields; state.rs:602-618 gates every Region-scoped lookup on `arn_region`.
6. Re-express the three functions over `::service_common::arn::parse` and run `cargo test -p service-com-amazonaws-pcaconnectorscep-pcaconnectorscep`: connector_private_ca_reachability, region_isolation, region_segment_rule, resource_arn_validation and malformed_resource_arn must all still pass with identical responses.
