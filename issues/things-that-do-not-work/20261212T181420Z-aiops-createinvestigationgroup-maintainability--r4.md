Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.aiops#AIOps
Issue-Commit: 682804802afbd1d6093eb82bbeefc2a0ba18eac6

# The create/update role-then-KMS resolution chain is composed twice instead of single-homed in state

_Filed: 2026-12-12T18:14:20Z_
_Operation: CreateInvestigationGroup | Class: maintainability_

> _Note: this issue was identified against the code base at commit `682804802afbd1d6093eb82bbeefc2a0ba18eac6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The two rules a write resolves against ANOTHER emulated service — `state::role_arn_rejection` (IAM) and `state::encryption_key_rejection` (KMS) — are individually single-homed in `crate::state`, but the COMPOSITION a write applies them in (role first, then the key, each short-circuiting into that operation's own modelled `ValidationException`, both awaited before the store is locked) is spelled out twice: once in `CreateInvestigationGroup::handle` and once, step-for-step identically, in `UpdateInvestigationGroup::handle`.

This is the SAME defect class the crate already fixed for the synchronous rules (fixed issue `20261025T165730Z-aiops-createinvestigationgroup-maintainability`, which produced `state::write_configuration_rejection`), on the chain that fix deliberately left outside it. The crate's own rule for such a chain is stated in `state.rs`: the composition is single-homed "because the chain is itself part of the contract" and "a create and an update can neither disagree about which input is refused nor about which rule reports it". The async pair breaks that rule: reordering the two resolutions, or adding a third resolved value, has to be done in two files, and nothing in the test suite pins the ORDER between them (no row makes a request whose roleArn AND whose kmsKeyId are both unusable), so one copy can drift from the other silently — the create would then report the key where the update reports the role for the same request.

The fix is a single awaited helper in `crate::state` beside the two rules it composes (taking `ctx`, the region, an `Option<&str>` role — the create's role is `@required`, the update's is not — and the optional `encryptionConfiguration`), with each handler still wrapping the returned sentence in its own modelled `ValidationException`. Every response byte and every existing test stays unchanged.

## Evidence

Copy 1 — `services/service-com-amazonaws-aiops-aiops/src/ops/create_investigation_group.rs:291-317`:
```
        let region = crate::state::request_region(ctx.parts());
        if let Some(why) = crate::state::role_arn_rejection(ctx, &region, &input.role_arn).await {
            return Err(CreateInvestigationGroupErrorModeled::ValidationException(
                ValidationException { message: Some(why) },
            )
            .into());
        }
        ...
        if let Some(why) = crate::state::encryption_key_rejection(
            ctx,
            &region,
            input.encryption_configuration.as_ref(),
        )
        .await
        {
            return Err(CreateInvestigationGroupErrorModeled::ValidationException(
                ValidationException { message: Some(why) },
            )
            .into());
        }
```

Copy 2 — `services/service-com-amazonaws-aiops-aiops/src/ops/update_investigation_group.rs:257-284`, the same two resolutions in the same order, each lifted the same way:
```
        if let Some(role_arn) = input.role_arn.as_deref() {
            if let Some(why) = crate::state::role_arn_rejection(ctx, &region, role_arn).await {
                return Err(UpdateInvestigationGroupErrorModeled::ValidationException(
                    ValidationException { message: Some(why) },
                )
                .into());
            }
        }
        ...
        if let Some(why) = crate::state::encryption_key_rejection(
            ctx,
            &region,
            input.encryption_configuration.as_ref(),
        )
        .await
        {
            return Err(UpdateInvestigationGroupErrorModeled::ValidationException(
                ValidationException { message: Some(why) },
            )
            .into());
        }
```

The crate's own single-homing rule for a chain of write rules — `services/service-com-amazonaws-aiops-aiops/src/state.rs:1621-1629`:
```
/// The individual rules are single-homed above; so is their composition, because the
/// chain is itself part of the contract: the rules are applied in the order
/// [`encryption_configuration_rejection`], [`cross_account_configurations_rejection`],
/// [`collection_bounds_rejection`], and the FIRST one with something to say is what
/// the request is refused with ... so a create and an update can neither disagree about which input is refused
/// nor about which rule reports it.
```
and the same doc acknowledging that the two async rules are composed per-handler instead — `state.rs:1638-1641`:
```
/// The rules that resolve a value against another emulated service are not part of it
/// either — [`role_arn_rejection`] and [`encryption_key_rejection`] are awaited, and
/// every operation applies them AFTER this chain, so a request the chain can refuse from
/// its own contents is refused without a hop.
```
Each rule's own doc also states it is one body for both writers — `state.rs:1685-1686`: "ONE function for every operation that writes the member — the create and the update — so the two cannot judge the same value differently" and `src/state/encryption_key.rs:72-73`: "ONE function for every operation that stores the member — the create and the update — so the two cannot judge the same key differently."

Tests that exercise BOTH copies and must keep passing unchanged: `tests/all/investigation_group_role_resolution.rs` (create rows plus the `PATCH` rows at `:587`, `:617`, `:654`, asserting `(400, VALIDATION, ROLE_NOT_ASSUMABLE)`) and `tests/all/encryption_configuration_names_a_usable_key.rs` (`:28` — "`CreateInvestigationGroup` AND through `UpdateInvestigationGroup`" — with `KMS_KEY_NOT_USABLE` rows at `:651`, `:666`, `:694`). No test in the crate drives a request that violates BOTH rules at once, which is exactly the fact a drift between the two copies would change.

## Steps to Reproduce

1. Open `src/ops/create_investigation_group.rs:291-317` and `src/ops/update_investigation_group.rs:257-284` side by side: the same role-then-KMS resolution chain, with the same short-circuit and the same ValidationException lift, appears in both handlers
2. Swap the two resolutions in ONE handler only (resolve the KMS key before the role) and observe that the other handler keeps the old order, so a request whose roleArn and whose kmsKeyId are both unusable is refused with ROLE_NOT_ASSUMABLE by one write and KMS_KEY_NOT_USABLE by the other
3. Run the crate's tests: `cargo test -p service-com-amazonaws-aiops-aiops` still passes after that swap, because `investigation_group_role_resolution.rs` and `encryption_configuration_names_a_usable_key.rs` each violate only one of the two rules per row — nothing pins the composition
4. Single-home the composition in `crate::state` beside `role_arn_rejection`/`encryption_key_rejection` and re-run both suites: every status, code and message must be byte-identical
