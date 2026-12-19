Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.licensemanagerlinuxsubscriptions#LicenseManagerLinuxSubscriptions
Issue-Commit: 986b7f2d6e7f25f95f946bb08dce5f295d31bd82

# State the minted provider id/ARN form once: the suites re-implement crate::state::provider_id and provider_arn by hand

_Filed: 2026-12-16T07:36:50Z_
_Operation: RegisterSubscriptionProvider | Class: maintainability_

> _Note: this issue was identified against the code base at commit `986b7f2d6e7f25f95f946bb08dce5f295d31bd82`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The form of a minted subscription-provider identity is a RULE this crate states once, in two `pub` functions of `crate::state` that `RegisterSubscriptionProvider` mints every registration through (`register_provider` -> `provider_arn(region, &provider_id(self.minted_providers))`):

* `provider_id(sequence)` renders the store's monotonic sequence as the UUID-shaped id (`00000000-0000-4000-8000-<12 hex>`);
* `provider_arn(region, id)` builds the ARN around `PROVIDER_RESOURCE_TYPE` through `emulator_server::emulator_arn`, so the account segment is the emulator's canonical account rather than a literal.

Both are `pub`, in the `pub mod state` the suites already import records and status constants from, and both carry doc comments saying they are the shape a minted identity has. The test suites nevertheless re-implement both rules by hand: the id's `format!` appears as a private `fn provider_id` in four suites and inline in eight more, and the ARN grammar is re-spelled in the shared harness's `provider_arn_for`. Each copy is an independent statement of the same computation, so a change to the minted id shape (its nibbles, its width) or to the ARN grammar (partition, resource type, account source) leaves the copies spelling an identity the service no longer mints, and the suites keep passing against ids and ARNs the handler would never produce — the very drift this crate already closed for its tag-refusal assertion, its tag projection and its harness (see the fixed issues `…-untagresource-maintainability.md`, `…-listtagsforresource-maintainability.md`, `…-tagresource-maintainability--r2.md`).

Fix: have the suites call `state::provider_id(..)` and build their ARNs from `state::provider_arn(..)`/`PROVIDER_RESOURCE_TYPE` (the harness's `provider_arn_for` becoming the single call site), which renders byte-identical strings — no response and no test outcome changes.

## Evidence

The rule, stated once (and `pub`) — `src/state.rs:996-1005`:
```
/// The resource id of the `sequence`-th registration this account minted.
///
/// `SubscriptionProviderArn`'s pattern allows `[a-z0-9-\.]` in the resource segment and
/// the real service's ids are UUIDs, so this is UUID-shaped — 8-4-4-4-12 lowercase hex
/// with RFC 4122's version (4) and variant (8) nibbles — with the store's own monotonic
/// sequence in the node field. That makes every id unique and id order registration
/// order, so a list page and its cursor stay stable.
pub fn provider_id(sequence: u64) -> String {
    format!("00000000-0000-4000-8000-{sequence:012x}")
}
```
and `src/state.rs:977-990`:
```
/// The `SubscriptionProviderArn` of the registration carrying `id` in `region`.
///
/// Built through [`emulator_server::emulator_arn`], so the account segment is the
/// emulator's single canonical account id rather than a literal …
pub fn provider_arn(region: &str, id: &str) -> String {
    ::emulator_server::emulator_arn(
        PROVIDER_ARN_SERVICE,
        region,
        &format!("{PROVIDER_RESOURCE_TYPE}/{id}"),
    )
}
```
The one caller in production — `src/state.rs:607-608`, reached from `src/ops/register_subscription_provider.rs:253-261`:
```
        self.minted_providers += 1;
        let arn = provider_arn(region, &provider_id(self.minted_providers));
```

Copy 1 — `tests/all/tag_removal.rs:52-55`:
```
/// The provider id of row `index`, in the lowercase-hex UUID shape the service mints.
fn provider_id(index: usize) -> String {
    format!("00000000-0000-4000-8000-{:012x}", index + 1)
}
```
Copy 2 — `tests/all/shared_tag_projection.rs:107-110`:
```
/// The provider id of slot `index`, in the lowercase-hex UUID shape the service mints.
fn provider_id(index: usize) -> String {
    format!("00000000-0000-4000-8000-{:012x}", index + 1)
}
```
Copy 3 — `tests/all/state_refusal_classification.rs:131-135`:
```
/// The id of the `index`th seeded registration, inside the modelled
/// `SubscriptionProviderArn` grammar.
fn provider_id(index: usize) -> String {
    format!("00000000-0000-4000-8000-{:012x}", 0x5000 + index)
}
```
Copy 4 — `tests/all/paged_walk_under_writes.rs:44`:
```
    format!("00000000-0000-4000-8000-{:012x}", 0x1000 + index)
```
Inline copies of the same `format!`: `tests/all/subscription_providers.rs:62`, `tests/all/page_cursor_spelling.rs:98`, `tests/all/page_cursors_are_only_what_the_listing_minted.rs:121`, `tests/all/page_size_bounds.rs:114`, `tests/all/page_token_length_bound.rs:335`, `tests/all/resource_tags.rs:113`, `tests/all/shared_provider_projection.rs:167`, `tests/all/tag_selection_limit.rs:110`, `tests/all/error_taxonomy.rs:508`.

The ARN grammar, re-spelled instead of built — `tests/all/harness.rs:637-640`:
```
/// An ARN of this service's one resource kind, for `id`.
pub fn provider_arn_for(id: &str) -> String {
    format!("arn:aws:{SIGNING_NAME}:{REGION}:{ACCOUNT}:subscription-provider/{id}")
}
```
while the same file already imports from that very module — `tests/all/harness.rs:26-29`:
```
use service_com_amazonaws_licensemanagerlinuxsubscriptions_licensemanagerlinuxsubscriptions::state::{
    DiscoveredInstanceRecord, SubscriptionProviderRecord, PROVIDER_STATUS_ACTIVE,
    PROVIDER_STATUS_INVALID, PROVIDER_STATUS_PENDING, TOKEN_VALIDATION_DELAY,
};
```

Tests that cover the behaviour the copies stand in for, and that must stay unchanged: `tests/all/subscription_provider_registration.rs` (the minted identity over the wire), `tests/all/state_roundtrip.rs`, `tests/all/subscription_providers.rs`, `tests/all/shared_provider_projection.rs`, `tests/all/tag_removal.rs`, `tests/all/shared_tag_projection.rs`, `tests/all/state_refusal_classification.rs`, `tests/all/paged_walk_under_writes.rs`.

## Steps to Reproduce

1. Read `src/state.rs:977-1005`: `provider_arn` and `provider_id` are `pub` and documented as the one statement of a minted registration's ARN and id form; `src/state.rs:607-608` is the single production caller, reached from `RegisterSubscriptionProvider`'s handler.
2. Grep the suites for `0000-4000-8000`: twelve files spell `format!("00000000-0000-4000-8000-{:012x}", …)` themselves — four as a private `fn provider_id` (tag_removal.rs:53, shared_tag_projection.rs:108, state_refusal_classification.rs:133, paged_walk_under_writes.rs:44) and eight inline.
3. Read `tests/all/harness.rs:637-640`: `provider_arn_for` re-spells the ARN grammar (`arn:aws:<signing name>:<region>:<account>:subscription-provider/<id>`) that `state::provider_arn` builds through `emulator_server::emulator_arn`, in a file that already imports from `::state` (harness.rs:26-29).
4. Change the minted shape in one place — e.g. the version nibble in `provider_id`, or the resource segment `PROVIDER_RESOURCE_TYPE` — and observe that none of the copies follows: the suites keep seeding and asserting identities the handler no longer mints.
