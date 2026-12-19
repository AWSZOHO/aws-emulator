Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: 1b77a61929514e92908a9f8bae27b4a60822cfe9

# A BILLING_GROUP source view is reported as a source long after the billing group is gone, breaking the crate's own "no read can report a source the same plane answers 404 for"

_Filed: 2026-12-16T09:01:17Z_
_Operation: ListSourceViewsForBillingView | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `1b77a61929514e92908a9f8bae27b4a60822cfe9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Since `sourceViews` entries started resolving against the PROJECTED `BILLING_GROUP` views as well as the stored ones, a custom billing view can persist a source ARN whose only backing is a Billing Conductor billing group. Nothing in this crate holds that stored entry to the projection afterwards:

* `billing_group_views` is recomputed on every request off Billing Conductor's store, so a group that service no longer holds has no billing view here "at the instant of the read". The ARN then resolves to nothing: `GetBillingView`, `ListSourceViewsForBillingView` and the tagging plane all answer 404 for it.
* The stored `source_views` list of the custom view that drew from it is untouched. `ListSourceViewsForBillingView` reports `view.listed_source_views()` verbatim — "exactly the sources persisted on it" — so the read hands the caller a source ARN that the very same plane, in the very same request cycle, answers `ResourceNotFoundException` for. `GetBillingView` keeps counting it in `sourceViewCount`.
* This is precisely the state `unknown_source_view`'s own doc says cannot be observed ("so no read can report a source the same plane answers 404 for"), and the state `forget_view` goes to the trouble of preventing for this service's own deletes (it rewrites every derived view's source list, and removes a derived view whose LAST source went away). A source that was a billing-group view gets none of that upkeep, although `ListSourceViewsForBillingView` already holds the projection it would need to notice (it reads `billing_group_views` at line 415 to resolve the `arn` target, then never consults it for the entries it reports).

Secondary symptom of the same root cause, with no behavioural effect today: `own_health` resolves each source with `self.billing_views.get(source_arn)` alone, so a `BILLING_GROUP` source contributes nothing to the derived view's health even while its group exists — and the comment under that lookup asserts the opposite is impossible.

## Evidence

**The invariant the crate states for this very field** — src/state.rs:1474-1478 (doc of `unknown_source_view`, the helper both writers of `sourceViews` call):
```
    /// `sourceViews` entry that resolves to no view of this account names
    /// nothing to draw from. Every writer of a view's source list — the create
    /// that mints a view over them and the association that adds one later —
    /// refuses such a request with the modeled `ResourceNotFoundException`,
    /// built by [`billing_view_not_found`], so no read can report a source the
    /// same plane answers 404 for.
```
and src/state.rs:1480-1487, which is what admits a billing-group view as a source at all:
```
    /// Which ARNs resolve is the same question every ARN-addressed path of this
    /// plane asks, so it is answered from the same views: the records this store
    /// holds AND the `BILLING_GROUP` views projected off Billing Conductor's
    /// groups, passed in by the caller before this store was locked
    /// ([`billing_group_views`]).
```
with the implementation at src/state.rs:1500-1512 (`!self.billing_views.contains_key(*source) && !billing_group_views.contains_key(*source)`).

**The projection is live, so the backing can disappear** — src/state/billing_group_views.rs:87-90:
```
//! A group that store no longer holds — one a delete took — is no resource of
//! that service any more, so it has no billing view here either: this answers
//! the groups as they stand at the instant of the read, which is the whole point
//! of reading them rather than copying them.
```

**The read that then reports the dangling source** — src/ops/list_source_views_for_billing_view.rs:411-415 holds the projection:
```
        // The `BILLING_GROUP` views this account has are Billing Conductor's
        // billing groups seen from this plane, so they are read off that
        // service's store before this one is locked...
        let billing_group_views = crate::state::billing_group_views(&*self.engine);
```
uses it only for the target at :425-437 (`.get(&input.arn).or_else(|| billing_group_views.get(&input.arn))`), and then reports the entries unresolved at :447:
```
        let listed = view.listed_source_views();
```
which is src/state.rs:721-723 + :738-742:
```
    /// A view a CALLER created is reported with exactly the sources persisted on
    /// it, in the order it stores them
...
        self.source_views.iter().map(String::as_str).collect()
```

**The upkeep this crate performs only for its OWN deletes** — src/state.rs:1297-1311 (`forget_view`):
```
    /// Drop the view at `arn` and every reference the store holds to it ... and its
    /// place in every other view's source-view set.
    ///
    /// Those four are all a billing view is referenced by, so afterwards no
    /// record of the caller's own account names a view this store no longer
    /// holds ... and no read can report an
    /// association that points at nothing — the state `AssociateSourceViews`
    /// refuses to write.
```

**The health lookup that asserts this cannot happen** — src/state/health.rs:238-246:
```
        for source_arn in &view.source_views {
            let Some(source) = self.billing_views.get(source_arn) else {
                // Every writer of a source list resolves each ARN against this
                // store and a delete takes the deleted view out of every list of
                // the caller's own account that named it (`Self::forget_view`),
                // so no source of a view this service reports names a view the
                // store does not hold.
                continue;
            };
```
— false for every `BILLING_GROUP` source, which is never in `self.billing_views` by construction (src/state/billing_group_views.rs:99-114 builds a separate map).

**Test coverage: the suite stops one step short.** tests/all/billing_group_views_as_source_views.rs pins the WRITER side for a group that is already gone — :191-207 (`forget_group(&engine, gone)` then `create(...)` expecting 404) and :273-298 (the same ARN refused 404 by both writers) — and :178-188 asserts the post-create invariant ("Every source the reads report resolves through the same plane that served the create — the invariant the existence rule exists for", each reported source fetched with `GetBillingView` and asserted 200). No case calls `forget_group` AFTER a view already draws from that group's view and then re-checks that assertion, so the dangling state is unpinned in either direction.

## Steps to Reproduce

1. Boot the emulator with Billing Conductor mounted and record one billing group for the caller account (the `record_group`/`world` seam tests/all/billing_group_views_as_source_views.rs uses).
2. Call GetBillingView(arn="arn:aws:billing::<account>:billingview/billing-group-<group id>") and observe HTTP 200 with billingViewType=BILLING_GROUP.
3. Call CreateBillingView(name="over-a-group", sourceViews=["arn:aws:billing::<account>:billingview/billing-group-<group id>"]) and observe HTTP 200 with the new view's ARN (the entry resolves through state.rs:1500-1512).
4. Delete that billing group in Billing Conductor (equivalently `forget_group`, which removes it from `billing_groups`), so the projection no longer yields its billing view.
5. Call ListSourceViewsForBillingView(arn=<the custom view>) and observe the group view's ARN still reported in `sourceViews` (list_source_views_for_billing_view.rs:447 -> state.rs:738-742); GetBillingView(arn=<the custom view>) still counts it in `sourceViewCount`.
6. Call GetBillingView(arn="arn:aws:billing::<account>:billingview/billing-group-<group id>") and observe HTTP 404 ResourceNotFoundException for the very ARN the previous read reported as a source — the state state.rs:1477-1478 says no read can report.
