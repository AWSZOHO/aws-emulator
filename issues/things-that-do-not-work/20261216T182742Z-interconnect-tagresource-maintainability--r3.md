Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: e9bfd139d932e829f990902167c0359b4b858328

# The six-field ARN walk is hand-rolled in state.rs although the workspace crate this file already imports from states it once

_Filed: 2026-12-16T18:27:42Z_
_Operation: TagResource | Class: maintainability_

> _Note: this issue was identified against the code base at commit `e9bfd139d932e829f990902167c0359b4b858328`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::parse_connection_arn` re-implements the colon-field walk of an Amazon Resource Name by hand — it splits the value on `/`, then splits the remainder on `:` and steps through the six fields itself. The workspace crate `service-common` already owns that walk as `service_common::arn::parse`, and its own documentation states that it is the single place a service reads an ARN's fields from, precisely so two services cannot disagree about what an ARN is.

This is not an unavailable dependency: `service-common` is a declared dependency of this crate, and `state.rs` already reaches into that very module twice (`::service_common::arn::region_label` in `request_region` and in `arn_region`). So the crate consumes the shared ARN module for the Region field and hand-rolls the field walk sitting beside it, which is the duplication: the two copies of "what the six fields of an ARN are" can drift, and the shared module's doc says exactly that must not happen.

The fix is a pure refactor with no response change: `parse_connection_arn` keeps its signature, its `ConnectionArn` result and every interconnect-specific check it adds on top (partition `aws[a-z-]*`, vendor `interconnect`, non-empty Region, twelve-digit account, resource type `connection`, non-empty id), and only the generic field split is taken from `service_common::arn::parse`, whose `resource` field carries everything after the fifth colon. Splitting that `resource` with `rsplit_once('/')` reproduces the current function's acceptance set exactly, including the rows the suites pin (`connection/a/b`, `connection:x/id`, `<well-formed>:extra`, a five-digit account, another service's vendor, another resource type).

## Evidence

The shared walk, documented as the only one — services/common/src/arn.rs:82-108:
```
/// `value`'s six fields, or `None` when `value` is not a well-formed resource ARN.
///
/// Well formed here means all six fields are present, the first is literally `arn`,
/// and the partition, the vendor and the resource are non-empty. The ONE parse: a
/// service that needs more than the vendor (the region an ARN names, the resource type
/// it addresses) reads it from here rather than splitting the value again, so no two
/// services can disagree about what an ARN is.
#[must_use]
pub fn parse(value: &str) -> Option<Arn<'_>> {
    // `splitn(6, …)` leaves the whole resource — colons included — as the last field.
    let mut fields = value.splitn(6, ':');
    if fields.next()? != "arn" {
        return None;
    }
    let partition = fields.next()?;
    let vendor = fields.next()?;
    let region = fields.next()?;
    let account = fields.next()?;
    let resource = fields.next()?;
```
and the module header above it — services/common/src/arn.rs:3-10: "The ARN form a service reads a CALLER-SUPPLIED resource ARN against. An Amazon Resource Name is six colon-separated fields, `arn:<partition>:<vendor>:<region>:<account>:<resource>` …".

The second copy, in this crate — services/service-com-amazonaws-interconnect-interconnect/src/state.rs:1681-1706:
```
pub fn parse_connection_arn(arn: &str) -> Option<ConnectionArn<'_>> {
    let (qualifier, id) = arn.rsplit_once('/')?;
    let mut fields = qualifier.split(':');
    if fields.next() != Some("arn") {
        return None;
    }
    let partition = fields.next().filter(|partition| {
        partition
            .strip_prefix("aws")
            .is_some_and(|rest| rest.chars().all(|c| c.is_ascii_lowercase() || c == '-'))
    })?;
    if fields.next() != Some(ARN_NAMESPACE) {
        return None;
    }
    let region = fields.next().filter(|region| !region.is_empty())?;
    let account = fields.next().filter(|account| is_arn_account_field(account))?;
    if fields.next() != Some(ARN_RESOURCE_TYPE) || fields.next().is_some() || id.is_empty() {
        return None;
    }
```

The crate already depends on, and already calls into, that same module — services/service-com-amazonaws-interconnect-interconnect/Cargo.toml:35-37:
```
# `page_tokens::PageTokenKey`: the workspace's one way a listing authenticates the page
# cursors it issues, so a `nextToken` this service did not mint names no position.
service-common = { path = "../common" }
```
and services/service-com-amazonaws-interconnect-interconnect/src/state.rs:697-699:
```
pub fn arn_region(candidate: &str) -> &str {
    ::service_common::arn::region_label(candidate).unwrap_or(DEFAULT_REGION)
}
```

Test coverage that pins the acceptance set a refactor must not move: `tests/all/attach_point_member_constraints.rs:142-189` drives the malformed-ARN rows ("an arn that is not an ARN at all", "an empty arn", "an arn of another service's resource", "an arn of another resource type", "an arn whose account field is not twelve digits", "an arn carrying a field past the resource one", both length bounds); `tests/all/arn_scope_refusals.rs:136` and `tests/all/arn_region_segment_is_not_a_scope.rs:127,552` and `tests/all/client_refusals_carry_the_envelope.rs:508` call `parse_connection_arn` directly, so its signature and verdicts are asserted from the suites.

## Steps to Reproduce

1. Read services/common/src/arn.rs:82-108 — `service_common::arn::parse` walks the six fields of an ARN and its doc states it is "The ONE parse: a service that needs more than the vendor (the region an ARN names, the resource type it addresses) reads it from here rather than splitting the value again, so no two services can disagree about what an ARN is."
2. Read services/service-com-amazonaws-interconnect-interconnect/src/state.rs:1681-1706 — `parse_connection_arn` splits the value again by hand (`arn.rsplit_once('/')`, then `qualifier.split(':')`) and steps through `arn`, partition, vendor, region, account and resource type itself.
3. Read services/service-com-amazonaws-interconnect-interconnect/Cargo.toml:37 — `service-common = { path = "../common" }` is already a dependency, and services/service-com-amazonaws-interconnect-interconnect/src/state.rs:684,698 — the same file already calls `::service_common::arn::region_label`, so the shared ARN module is already reachable from the duplicated code.
4. Confirm the refactor is response-preserving: with `::service_common::arn::parse`, the `resource` field carries everything after the fifth colon, so `resource.rsplit_once('/')` plus the existing partition / vendor / region / account / resource-type / non-empty-id checks accepts and rejects exactly what the hand-rolled walk does — check it against the rows in tests/all/attach_point_member_constraints.rs:142-189 (`<well-formed>:extra`, `connection/` replaced by `environment/`, a five-digit account, vendor `directconnect`) and the direct calls in tests/all/arn_scope_refusals.rs:136 and tests/all/arn_region_segment_is_not_a_scope.rs:127.
