Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: 8b8c3b2c0b63e2e3c92cdfb0a88ec4900116f85f

# UpdateBillingView stamps updatedAt on a request that changes nothing, unlike the crate's other @idempotent billing-view writers

_Filed: 2026-12-16T18:52:30Z_
_Operation: UpdateBillingView | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8b8c3b2c0b63e2e3c92cdfb0a88ec4900116f85f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateBillingView` assigns `view.updated_at = Some(updated_at)` unconditionally, at the very end of the handler, after the three optional members have each been applied-or-skipped. Only `arn` is required by the model (`name`, `description` and `dataFilterExpression` are all optional), so two kinds of request reach that line having changed nothing about the stored record:

* `UpdateBillingView{arn}` with every optional member omitted — nothing is read off the request at all, yet `updatedAt` moves to now and is returned in the response and reported by every later `GetBillingView`/`ListBillingViews`;
* `UpdateBillingView{arn, dataFilterExpression: <the expression the view already holds>}` — the handler's OWN code recognises this case and deliberately leaves `viewDefinitionLastUpdatedAt` where it was ("a retry of an update that already landed — changes no definition"), but still advances `updatedAt` beside it.

The two sibling writers of the same record in this crate — `AssociateSourceViews` and `DisassociateSourceViews`, which are `@idempotent` exactly as `UpdateBillingView` is — gate BOTH instants on whether the stored value actually moved, and the state module's own `forget_view` doc states the rule for the pair explicitly: the two instants are what "a definition change moves", and a record the change did not touch "is left untouched". `AssociateContract` states the same reading of idempotency for its own dated field ("a contract the account already holds associated is answered the same success and left exactly as it was, instant included, since a retry of a call that already succeeded performs no further action").

So `UpdateBillingView` is the one writer of this record that makes a no-op request observable to a later reader: a client that retries an update it already landed, or that read-modify-writes the view back unchanged, sees `updatedAt` advance with no corresponding change.

## Evidence

The unconditional stamp — services/service-com-amazonaws-billing-awsbilling/src/ops/update_billing_view.rs:283-301:

```
        if let Some(expression) = input.data_filter_expression {
            // `viewDefinitionLastUpdatedAt` is "the timestamp of when the billing
            // view definition was last updated": the data filter expression IS
            // that definition, so only a request that changes it moves this. A
            // request re-sending the expression the view already holds — a
            // read-modify-write that resubmits what it just read, or a retry of
            // an update that already landed — changes no definition, exactly as
            // re-associating a source view the view already draws from changes
            // none (`AssociateSourceViews`).
            let changed = view
                .data_filter_expression
                .as_ref()
                .is_none_or(|stored| !crate::state::same_data_filter_expression(stored, &expression));
            view.data_filter_expression = Some(expression);
            if changed {
                view.view_definition_last_updated_at = Some(updated_at);
            }
        }
        view.updated_at = Some(updated_at);
```

The sibling `@idempotent` writer gates both instants — src/ops/associate_source_views.rs:360-368:

```
        let changed = view.source_views != source_views;
        view.source_views = source_views;
        if changed {
            view.updated_at = Some(now);
            // The set of source views is part of the view definition, so a change
            // to it moves `viewDefinitionLastUpdatedAt` — the same member
            // `UpdateBillingView` moves when the data filter expression changes.
            view.view_definition_last_updated_at = Some(now);
        }
```

and so does the other — src/ops/disassociate_source_views.rs:336-343:

```
        if view.source_views != remaining {
            view.source_views = remaining;
            view.updated_at = Some(now);
            // The set of source views is part of the view definition, so a change
            // to it moves `viewDefinitionLastUpdatedAt` — the same member
            // `AssociateSourceViews` moves when it widens that set.
            view.view_definition_last_updated_at = Some(now);
        }
```

The state module states the rule for the pair, including the no-change case — src/state.rs:1313-1319 (doc of `forget_view`):

```
    /// A view that drew from `arn` and keeps at least one other source loses
    /// that one source and keeps the rest in the order it held them. Its source
    /// set is part of its definition, so the two instants a definition change
    /// moves — `updatedAt` and `viewDefinitionLastUpdatedAt`, the pair
    /// `AssociateSourceViews` and `DisassociateSourceViews` move when they widen
    /// or narrow the same set — move to `at`, and a view whose set did not
    /// contain `arn` is left untouched.
```

and the crate's reading of `@idempotent` for a dated field — src/ops/associate_contract.rs:11-14:

```
//! The association is
//! therefore repeatable — a contract the account already holds associated is
//! answered the same success and left exactly as it was, instant included, since
//! a retry of a call that already succeeded performs no further action.
```

Test coverage: no test pins the no-op case. tests/all/billing_view_definition_instant.rs:191-195 asserts only that `updatedAt` is PRESENT after an update, and in its "re-sent unchanged" pass `updatedAt` is already a number from the preceding changed update, so the assertion holds whether or not the re-send re-stamped:

```
                assert!(
                    stored["updatedAt"].is_number(),
                    "case {step_case:?}: every update stamps updatedAt, got {:?}",
                    stored["updatedAt"]
                );
```

The same file's "name only" step (tests/all/billing_view_definition_instant.rs:199-208) also always changes the name, so no test exercises an `UpdateBillingView` that carries no optional member at all.

## Steps to Reproduce

1. Boot the emulator as the organization's management account and call CreateBillingView with a name and one sourceViews entry; note the returned ARN.
2. Call UpdateBillingView with `{arn, dataFilterExpression: X}` and then GetBillingView; record the reported `updatedAt` and `viewDefinitionLastUpdatedAt`.
3. Call UpdateBillingView again with the SAME `{arn, dataFilterExpression: X}` — a retry of an update that already landed — and GetBillingView again: `viewDefinitionLastUpdatedAt` is unchanged (the handler's own `changed` gate at src/ops/update_billing_view.rs:292-299), but `updatedAt` has advanced.
4. Call UpdateBillingView with only `{arn}` — every optional member omitted, so the request carries nothing to apply — and GetBillingView: `updatedAt` advances again although no stored field moved.
5. Contrast with the siblings: call AssociateSourceViews naming a source the view already draws from, or DisassociateSourceViews naming a source it does not draw from, then GetBillingView — neither `updatedAt` nor `viewDefinitionLastUpdatedAt` moves (src/ops/associate_source_views.rs:360-368, src/ops/disassociate_source_views.rs:336-343).
