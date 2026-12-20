Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: 0d5bedc548240fb5ac24a9e5fdee2a6947d99fdb

# SplitCredit cancels the original credit by writing creditStatus directly, leaving the paired credit/{creditId}/status preference reporting the opposite value

_Filed: 2026-12-16T17:11:18Z_
_Operation: SplitCredit | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0d5bedc548240fb5ac24a9e5fdee2a6947d99fdb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate states that a credit's `creditStatus` and the stored `CREDIT_PREFERENCE_OPTIONS` key `credit/{creditId}/status` are two faces of ONE fact, kept in step by `ComAmazonawsBillingAwsbillingState::apply_preference_to_named_resource`. Its sibling ledger writer, `TransferCredit`/`move_credit_to_account`, honours that: it reaches into `billing_preferences` and reconciles the `credit/{creditId}/*` keys with the change it made to the credit record, and reasons explicitly about the `status` key while doing so.

`SplitCredit`'s state writer does not. `ComAmazonawsBillingAwsbillingState::split_credit` flips the original credit's `credit_status` to `DISABLED` straight on the ledger record and never touches the `credit/{creditId}/status` preference stored for that same credit. After

  UpdateBillingPreferences(CREDIT_PREFERENCE_OPTIONS, credit/1/status = ENABLED)  ->  SplitCredit(creditId = 1)

the two reads of that one fact disagree permanently: `GetCredits` reports credit 1 with `creditStatus: DISABLED` (the split cancelled it) while `GetBillingPreferences(features=["CREDIT_PREFERENCE_OPTIONS"])` keeps reporting `credit/1/status = ENABLED`. A client that consults the preference surface to learn whether the credit participates in billing runs — the very question both members answer — is told the opposite of the truth.

The stale key is also live: `set_preference` calls `apply_preference_to_named_resource` unconditionally, BEFORE and independently of its own `changed` test (state.rs:1632-1634), so a later `UpdateBillingPreferences` that merely re-sends the already-stored `ENABLED` writes `credit_status = ENABLED` back onto the credit the split cancelled, undoing the cancellation `SplitCredit` performed — and because `changed` is false, nothing is recorded in `preference_history` either, so the un-cancellation leaves no trace on the surface that caused it.

The fix is the one the sibling writer already shows: `split_credit` must leave the `credit/{creditId}/status` preference consistent with the `credit_status` it writes on the credit it cancels. The split's own pinned outcomes stay unchanged — the parent still reports `DISABLED` (`tests/all/credit_split.rs:503-507`) and the children still inherit the original's status (`tests/all/credit_split.rs:482-486`).

## Evidence

The rule, stated once in this crate — `services/service-com-amazonaws-billing-awsbilling/src/state.rs:1652-1665` (doc of `apply_preference_to_named_resource`):
```
    /// Carry a preference whose key names an attribute the model records ON the
    /// resource the key names through to that resource's own record, so the
    /// attribute the preference sets is the one every operation that reports or
    /// acts on the resource reads.
    ///
    /// The one such pair this service models is the documented
    /// `credit/{creditId}/status` key of [`CREDIT_PREFERENCE_OPTIONS_FEATURE`]
    /// and [`Credit::credit_status`]: a `PreferenceValue` and a `CreditStatus`
    /// are the same two values (`ENABLED`, `DISABLED`), and the credit's field
    /// is what states "whether the credit participates in billing runs" — the
    /// fact `GetCredits` reports and the credit-application pass decides
    /// participation by
```
and `src/state.rs:1628-1634`, where the carry runs regardless of whether the stored preference changed:
```
    pub fn set_preference(&mut self, feature: &str, key: &str, value: &str, at: SystemTime) {
        ...
        let changed = self.billing_preferences.get(&slot).map(String::as_str) != Some(value);
        self.billing_preferences.insert(slot, value.to_string());
        self.apply_preference_to_named_resource(feature, key, value);
        if !changed || history_feature_for(feature).is_none() {
            return;
        }
```

The sibling ledger writer that DOES keep the preference store in step — `src/state/credit_transfers.rs:161` and its helper at `:172-179`:
```
        self.forget_credit_sharing_preferences(&key);
...
    /// Drop every stored sharing preference of the credit `credit_id`: the
    /// `credit/{creditId}/{option}` keys of [`CREDIT_PREFERENCE_OPTIONS_FEATURE`]
    /// that [`is_sharing_key`] counts as sharing keys.
    ///
    /// The credit's own `status` key is NOT one of them — it says whether the
    /// credit participates in billing runs, which a transfer does not change —
```

The writer that skips it — `src/state/credit_splits.rs:486-492`, the ONLY line in `split_credit` that touches `credit_status`, with no companion write to `billing_preferences`:
```
            // "Cancels the original credit": a cancelled credit participates in
            // no billing run, so the credit-application pass applies it to no
            // further charge — and still finalizes the application of the
            // reserved amount that "still applies to that bill" once the bill
            // is finalized.
            stored.credit_status = Some(CREDIT_STATUS_DISABLED.to_string());
        }
```
(grep confirms `split_credit` never names `billing_preferences`, `forget_credit_sharing_preferences` or `set_preference`.)

That the crate treats "a credit-record write must leave the stored `credit/{creditId}/*` preferences consistent" as a requirement is pinned for the sibling by `tests/all/credit_transfer.rs:746-817`:
```
async fn a_transfer_removes_the_credit_s_stored_sharing_preferences() {
    // The credit's sharing settings are also the `credit/{creditId}/{option}`
    // preferences stored for it, every option but `status` being a sharing key:
    ...
    assert_eq!(
        stored,
        vec![
            ("credit/1/status".to_string(), "ENABLED".to_string()),
            ("credit/2/sharing".to_string(), "DISABLED".to_string()),
        ],
```
No equivalent assertion exists for `SplitCredit`: `tests/all/credit_split.rs` checks only the credit projections (`:503-507` "the split cancels the original credit", `:482-486` the children's inherited `creditStatus`) and never reads `GetBillingPreferences`, which is why the divergence is uncovered. `tests/all/credit_status_preference.rs:118-183` covers only the preference -> credit direction.

## Steps to Reproduce

1. Redeem or provision a credit the caller owns, stored under creditId `1`, with an available balance of at least 400.00.
2. Call UpdateBillingPreferences with feature=`CREDIT_PREFERENCE_OPTIONS` and billingPreferencesPerKey=[{key: `credit/1/status`, value: `ENABLED`}] — 200; the preference is stored and `credits["1"].credit_status` is set to ENABLED (state.rs:1690-1691).
3. Call SplitCredit with creditId=`1` and two portions summing to the available balance (each >= 100.00) — 200; `split_credit` sets `credits["1"].credit_status = DISABLED` (credit_splits.rs:491) and writes nothing to `billing_preferences`.
4. Call GetCredits for the owning account: credit `1` reports `creditStatus: DISABLED`.
5. Call GetBillingPreferences with features=[`CREDIT_PREFERENCE_OPTIONS`]: the entry `credit/1/status` still reports `ENABLED` — the two reads of the one documented fact now disagree.
6. Call UpdateBillingPreferences again with the identical pair {key: `credit/1/status`, value: `ENABLED`}: `set_preference` finds `changed == false` so records no history, but `apply_preference_to_named_resource` still runs and writes `credit_status = ENABLED` back onto the credit the split cancelled. GetCredits now reports the cancelled original as ENABLED again.
