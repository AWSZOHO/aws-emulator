Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: cd442d816d56d3d67c910fbc0bfdbb1d5d6b33db

# GetCredits reports a credit's balances as of the last WRITE, so an application the closing of the billing month finalized never reaches remainingAmount/exhaustDate

_Filed: 2026-12-16T10:36:11Z_
_Operation: GetCredits | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `cd442d816d56d3d67c910fbc0bfdbb1d5d6b33db`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

A credit's `remainingAmount`, `estimatedAmount` and `exhaustDate` are stored fields that only the credit-application pass (`ComAmazonawsBillingAwsbillingState::apply_credits_to_bills`) ever writes. That pass finalizes an application made to an in-flight bill only on the run that sees that bill finalized, and whether a bill is in flight is TIME-dependent: `SupportEligibleSpend::is_in_flight` reports any bill whose month has not closed as in flight, so a bill becomes final by the clock alone.

Nothing runs the pass when the clock makes that finalization due. Every call site of `apply_credits_to_bills` in the crate is a WRITE path — RedeemCredits, SplitCredit, TransferCredit, UpdateBillingPreferences (only when the request sets `credit/{creditId}/status`), `record_support_eligible_spend` and `record_support_eligible_usage_charge`. `GetCredits` takes the store lock and projects the stored credit record with no pass at all.

Consequence: once the billing month of a credited bill closes with no intervening write to this service, GetCredits keeps reporting the credit's unused balance WHOLE, keeps reporting an `estimatedAmount` (which the crate documents as present only while some application is still in flight), and never reports the `exhaustDate` of a credit the finalized bill consumed — while `GetCreditAllocationHistory`, which derives `isEstimatedBill` from the bill's standing at the instant of the read, reports that very same application as FINALIZED. Two reads of the same crate therefore contradict each other about whether one application is final, and the stale credit record persists until some unrelated write happens to run the pass.

This also contradicts the rule TransferCredit's own comment states for this pass: that what a credit and a bill owe each other is materialised by the call that makes it due "rather than by some later, unrelated write". The crate already has the idiom for it: the four contract-plane handlers call `state.settle_due_attestations(now)` before reading, precisely to materialise what the clock already made due.

## Evidence

The pass defers finalization to a later run, keyed on the clock — `services/service-com-amazonaws-billing-awsbilling/src/state/credit_application.rs:233-239`:
```
            // Whether the bill is still in flight is the standing of the bill
            // AS THIS PASS RUNS — a bill of a month that has not closed is
            // still accruing spend and so not finalized
            // ([`SupportEligibleSpend::is_in_flight`]) — so an application to
            // it draws on the estimated balance alone, and the pass that runs
            // once the month has closed finalizes it.
            let in_flight = spend.is_in_flight(at);
```
and only a non-in-flight run touches the unused balance — `src/state/credit_application.rs:269-275`:
```
                    if !in_flight {
                        budget.remaining_minor = budget
                            .remaining_minor
                            .saturating_sub(applied_minor)
```
The standing is a function of the CLOCK — `src/state/support_charges.rs:196-210`:
```
    /// A billing month's charges accrue until that month has closed, so a bill
    /// of the month the clock is in — or of one that has not begun — is still
    /// open whatever the record of it says, ...
    pub fn is_in_flight(&self, at: SystemTime) -> bool {
        self.is_estimated_bill
            || requested_month(&self.billing_month, at)
                .is_ok_and(|placement| placement != RequestedMonth::Past)
    }
```
but `GetCredits` never runs the pass — `src/ops/get_credits.rs:209-236` locks and projects only:
```
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
...
        let state = state.lock();
...
        let credits = state
            .credits_for_period(&input.account_id, family_payer, start_secs, end_secs)
            .iter()
            .map(credit_data)
            .collect();
```
while the sibling read DOES follow the clock — `src/ops/get_credit_allocation_history.rs:479-483` and `:605`:
```
        // The instant this read answers at: whether the bill an entry was
        // applied to is still in flight is its standing now, so the clock is
        // read once and every entry of the page is placed against the same
        // instant.
...
                        is_estimated_bill: entry_bill_in_flight(&state, allocation, now),
```
The crate states the rule this breaks — `src/ops/transfer_credit.rs:408-411`:
```
        // The pass is convergent, so a transfer to an account with no bill the credit
        // covers applies nothing and an application already recorded is not made
        // twice — whichever order the credit and the bill it covers reached this
        // account in, what they owe each other is materialised by this call rather
        // than by some later, unrelated write.
```
and the sibling plane's reads already materialise clock-due changes — `src/ops/list_contractual_investments.rs:435-442`:
```
        // A reporting operation (`@readonly`): what the clock ALREADY made due
        // is materialised before the records are read ...
        let mut state = state.lock();
        state.settle_due_attestations(std::time::SystemTime::now());
```
Test coverage: the suite exercises finalization only by RE-RECORDING the bill, and its own doc names the clock path it does not cover — `tests/all/credit_application.rs:767-770`: "The bill is of a month that has CLOSED and is first recorded as not yet finalized, which is the only way a bill becomes final while the clock stands still: a bill of the month the clock is in is still accruing spend, so it is in flight whatever the record of it says." The history read's clock-following is pinned by `tests/all/credit_allocation_bill_standing.rs:324-327`: "The standing an entry reports is the bill's as the READ answers, not one frozen when the application was recorded". No test asserts anything about GetCredits' balances after a month boundary.

## Steps to Reproduce

1. Seed a credit with a balance (e.g. 100.00) whose validity period covers the current month, and record a Support-eligible bill for the CURRENT billing month with a charge (e.g. 20.00) — recording the bill runs `apply_credits_to_bills`.
2. Call GetCreditAllocationHistory: the entry is reported with `isEstimatedBill: true`; call GetCredits: `remainingAmount` is 100.00 and `estimatedAmount` is 80.00 — the in-flight application reduced only the estimated balance.
3. Let the clock cross into the next calendar month without issuing ANY further call that writes this service's store (no RedeemCredits / SplitCredit / TransferCredit / UpdateBillingPreferences credit-status write, no new charge).
4. Call GetCreditAllocationHistory again: the same entry now reports `isEstimatedBill: false` — the bill is finalized, because `SupportEligibleSpend::is_in_flight` places the month in the past.
5. Call GetCredits again: it still reports `remainingAmount` 100.00 with an `estimatedAmount` of 80.00 and no `exhaustDate`, i.e. the finalized application has never come out of the unused balance. Equivalently, seed the exact state the pass leaves after the month closes (allocation recorded with `is_estimated_bill: true` against a bill of a closed, finalized month, credit remaining untouched and estimated reduced) and observe the same contradiction between the two reads at one instant.
