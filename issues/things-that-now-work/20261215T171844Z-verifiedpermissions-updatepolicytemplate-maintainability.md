Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.verifiedpermissions#VerifiedPermissions
Issue-Commit: 41bee19fbd80115621df5d8fe2c19b556fb252ad

# The per-store Cedar-text budget check is written out four times, once per Cedar writer

_Filed: 2026-12-15T17:18:44Z_
_Operation: UpdatePolicyTemplate | Class: maintainability_

> _Note: this issue was identified against the code base at commit `41bee19fbd80115621df5d8fe2c19b556fb252ad`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Whether a policy store has room for a piece of Cedar text is one rule — the store's current Cedar byte total (`PolicyStore::cedar_bytes`), with the record being REPLACED subtracted on an update, plus the submitted text, against `MAX_POLICY_BYTES_PER_STORE` — and it is implemented separately in each of the four handlers that write Cedar text into a store: `CreatePolicy`, `CreatePolicyTemplate`, `UpdatePolicy` and `UpdatePolicyTemplate`.

The state module already owns the quantity (`PolicyStore::cedar_bytes`) and the bound (`MAX_POLICY_BYTES_PER_STORE`), but not the COMPARISON, so each handler re-derives the arithmetic: two of them as `cedar_bytes() + new > MAX` (the creates) and two as `cedar_bytes().saturating_sub(old) + new > MAX` (the updates). The four copies agree today — the suite pins that a store filled to exactly `MAX_POLICY_BYTES_PER_STORE` refuses the next write from each writer — but nothing holds them together: a change to the comparison (what counts toward the total, whether the boundary is inclusive, whether a template-linked policy's own text counts) has to be made in four files, and a copy that is missed diverges silently, which is exactly the drift the crate's other shared decisions (`name_already_taken`, `token_replay`, `immutable_scope_changes`, `PageCursor`/`page`, `schema_to_validate_against`) were each centralised to prevent.

The fix is one function on `PolicyStore` answering "is there room for this text, with this record's current contribution swapped out", with each handler still lifting the refusal into its OWN modelled error — `ServiceQuotaExceededException` for the three that model it, `ValidationException` for `UpdatePolicyTemplate`, which models no quota error. Every response and every existing test stays byte-for-byte unchanged; only the arithmetic moves.

## Evidence

The same rule, four copies.

Copy 1 — services/service-com-amazonaws-verifiedpermissions-verifiedpermissions/src/ops/create_policy.rs:418-421:
```
        if store.policies.len() >= crate::state::MAX_POLICIES_PER_STORE
            || store.cedar_bytes() + statement.as_ref().map_or(0, String::len)
                > crate::state::MAX_POLICY_BYTES_PER_STORE
        {
```

Copy 2 — services/service-com-amazonaws-verifiedpermissions-verifiedpermissions/src/ops/create_policy_template.rs:296-299:
```
        if store.policy_templates.len() >= crate::state::MAX_POLICY_TEMPLATES_PER_STORE
            || store.cedar_bytes() + input.statement.len()
                > crate::state::MAX_POLICY_BYTES_PER_STORE
        {
```

Copy 3 — services/service-com-amazonaws-verifiedpermissions-verifiedpermissions/src/ops/update_policy.rs:376-382:
```
        if let Some((def, _)) = replacement.as_ref() {
            let without_this_policy = store
                .cedar_bytes()
                .saturating_sub(policy.statement.as_ref().map_or(0, String::len));
            if without_this_policy + def.statement.len()
                > crate::state::MAX_POLICY_BYTES_PER_STORE
            {
```

Copy 4 — services/service-com-amazonaws-verifiedpermissions-verifiedpermissions/src/ops/update_policy_template.rs:306-309:
```
        let without_this_template = store.cedar_bytes().saturating_sub(template.statement.len());
        if without_this_template + input.statement.len()
            > crate::state::MAX_POLICY_BYTES_PER_STORE
        {
```

The quantity and the bound are ALREADY single-homed in the state module, which is what shows the comparison is the only part left duplicated — services/service-com-amazonaws-verifiedpermissions-verifiedpermissions/src/state.rs:1490-1504:
```
    /// The total bytes of Cedar text this store holds — its policies AND its
    /// policy templates, the quantity [`MAX_POLICY_BYTES_PER_STORE`] bounds. A
    /// template-linked policy adds nothing: its text is its template's, already
    /// counted once however many policies link to it.
    pub fn cedar_bytes(&self) -> usize {
```
and services/service-com-amazonaws-verifiedpermissions-verifiedpermissions/src/state.rs:75-79:
```
/// It bounds the store's Cedar text as a whole — [`PolicyStore::cedar_bytes`] —
/// so a policy template's statement counts against it exactly as a policy's
/// does: a template is Cedar text a caller stores in the same store, and the
/// policies linked to it re-use that same text.
pub const MAX_POLICY_BYTES_PER_STORE: usize = 1024 * 1024;
```

The crate's own stated remedy for exactly this shape, applied to the neighbouring rule — services/service-com-amazonaws-verifiedpermissions-verifiedpermissions/src/ops/mod.rs:1080-1083:
```
/// Callers decide this BEFORE the store's capacity: the name a request asks for
/// is already taken whatever room the store has left, so the caller is told the
/// name is taken rather than being told the store is full and left to discover
/// the collision after making room.
```
(`name_already_taken`, ops/mod.rs:1089, is decided once and lifted per operation; the capacity check it is ordered against is not.)

Test coverage that pins the current behaviour of all four copies, and that a fix must leave unchanged:
* tests/all/name_conflict_precedes_capacity.rs:37, :115, :303-343 — fills a store to EXACTLY `MAX_POLICY_BYTES_PER_STORE` (`assert_eq!(cedar_bytes(engine, store_id), MAX_POLICY_BYTES_PER_STORE, ...)`) and then asserts `"ServiceQuotaExceededException"` at :508 and :544 for the writers.
* tests/all/policy_update.rs:928-1011 — "replacement that would take the store past `MAX_POLICY_BYTES_PER_STORE`" asserting `"ServiceQuotaExceededException"` at :1011 (the `UpdatePolicy` copy).
* tests/all/error_messages.rs:52, :1356-1597 — the per-store quota refusal's `resourceId`, with the same fill-to-the-bound helper at :1356 and `assert_eq!(cedar_bytes(&engine, &full), MAX_POLICY_BYTES_PER_STORE)` at :1596.
* tests/all/policy_templates.rs / tests/all/template_placeholder_immutability.rs exercise the `UpdatePolicyTemplate` copy's `ValidationException` wording.

## Steps to Reproduce

1. Open services/service-com-amazonaws-verifiedpermissions-verifiedpermissions/src/ops/create_policy.rs and read lines 418-421: the store's Cedar byte total plus the submitted statement, compared with `crate::state::MAX_POLICY_BYTES_PER_STORE`.
2. Open src/ops/create_policy_template.rs lines 296-299: the same comparison, re-derived for a template's statement.
3. Open src/ops/update_policy.rs lines 376-382: the same comparison with the replaced policy's own bytes subtracted (`without_this_policy`).
4. Open src/ops/update_policy_template.rs lines 306-309: the same comparison again with the replaced template's bytes subtracted (`without_this_template`).
5. Observe that src/state.rs already single-homes both the quantity (`PolicyStore::cedar_bytes`, state.rs:1494) and the bound (`MAX_POLICY_BYTES_PER_STORE`, state.rs:79), so only the comparison is duplicated — four places to change, in four files, for one rule.
6. Confirm the fix is behaviour-preserving: each handler keeps its own refusal (402 `ServiceQuotaExceededException` for CreatePolicy/CreatePolicyTemplate/UpdatePolicy, 400 `ValidationException` for UpdatePolicyTemplate, which models no quota error), so tests/all/name_conflict_precedes_capacity.rs, tests/all/policy_update.rs and tests/all/error_messages.rs all still pass unchanged.
