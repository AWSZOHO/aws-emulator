Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.appconfigdata#AppConfigData
Issue-Commit: efe7f4e5f908162d3493af76769b5e64369f8b8d

# A poll whose control-plane read predates another poll's withdrawal clears the whole chain's refusal deadline, so overlapping polls postpone the ResourceNotFoundException the crate guarantees they cannot

_Filed: 2026-12-13T18:15:33Z_
_Operation: GetLatestConfiguration | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `efe7f4e5f908162d3493af76769b5e64369f8b8d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

In the rotation block of `GetLatestConfiguration` the two legs of `next_session.withdrawal_due_at` treat the SAME pre-guard value with opposite trust.

The control plane is read with no guard of the session store held (STEP 2), the store's guard is then re-taken for the rotation (STEP 4), and the `Resolution` the match branches on was computed in between. The `FromBinding` leg deliberately does NOT trust that window: it asks `withdraw_chain` for the deadline the chain *now* carries, precisely because "a deadline read before that release may already have been recorded by another poll of the same chain in flight, and minting from it would push the refusal out by the length of every overlapping window". The `Live` leg does the opposite: it calls `restore_chain(&session.chain)`, which writes `None` over `withdrawal_due_at` on EVERY entry of the chain, from a verdict read in exactly that window, without asking the store what it now holds.

Consequence: poll B reads the control plane while the triple still resolves; the environment (or profile, or application) is then deleted; poll A polls, finds the triple withdrawn and records the chain's deadline on every token entry; poll B finally takes the store guard and clears it. The next poll of the chain is again the "first" poll to find the triple withdrawn and mints a FRESH deadline one WITHDRAWAL_SPAN out. The refusal a withdrawn triple owes the chain is therefore postponed by the length of the overlapping window, and repeatedly so while polls keep overlapping — a client keeps being served a configuration whose control-plane records are gone, instead of converging on the modelled `ResourceNotFoundException`.

This is the exact outcome the crate states cannot happen (`withdraw_chain`'s own doc: "So polling faster, however many polls of one chain are in flight at once, cannot postpone the refusal"), and the exact outcome the suite's own test NAME claims (`overlapping_polls_of_one_chain_cannot_postpone_the_refusal`). That test parks its overlapping poll AFTER the removal, so the parked poll always resolves `FromBinding` and the `Live` leg is never exercised against a deadline another poll recorded.

## Evidence

CODE — the asymmetric match, services/service-com-amazonaws-appconfigdata-appconfigdata/src/ops/get_latest_configuration.rs:607-613:
```
            next_session.withdrawal_due_at = match resolution {
                Resolution::Live(_) => {
                    state.restore_chain(&session.chain);
                    None
                }
                Resolution::FromBinding(_) => Some(state.withdraw_chain(&token, rotation_at)),
            };
```

REPO SELF-CONTRADICTION (1) — the comment directly above those lines, src/ops/get_latest_configuration.rs:594-600: "WHICH of the two it is is decided by the store itself, from the entry the presented token resolves to and under the guard this rotation is recorded under: the control plane above was read with no guard of this store held, so a deadline read before that release may already have been recorded by another poll of the same chain in flight, and minting from it would push the refusal out by the length of every overlapping window". The `Live` leg above is decided by neither the store nor the guard: it is decided by the pre-release control-plane read alone, and it WRITES over the deadline such a poll may already have recorded.

REPO SELF-CONTRADICTION (2) — the helper the other leg exists for, src/state.rs:622-628: "Deciding that from the store rather than from a value a caller read earlier is what holds the invariant while polls OVERLAP: a poll reads the control plane with no guard of this store held, so a value read before that release may already have been superseded by another poll of the same chain, and minting from it would move the deadline forward by the length of every in-flight window. So polling faster, however many polls of one chain are in flight at once, cannot postpone the refusal."

CODE — what the cleared value is, src/state.rs:648-659:
```
    pub fn restore_chain(&mut self, chain: &str) {
        self.write_chain_withdrawal(chain, None);
    }

    /// Write `due` as the withdrawal deadline of every entry belonging to `chain`.
    fn write_chain_withdrawal(&mut self, chain: &str, due: Option<SystemTime>) {
        for session in self.sessions.values_mut() {
            if session.chain == chain {
                session.withdrawal_due_at = due;
            }
        }
    }
```
and what a cleared deadline means for the poll that follows, src/state.rs:288-292 (`binding_in_force` serves the binding again while `withdrawal_due_at.is_none()`).

TEST COVERAGE — the rule is asserted only for the leg that honours it: tests/all/deletion_does_not_break_a_bound_session.rs:1255-1263 "RULE: the instant a withdrawn chain's refusal falls due is recorded ONCE — by the first poll of the chain to find the triple withdrawn — and every later poll of that chain carries the instant the chain already holds, so no number of polls can move it" / `async fn overlapping_polls_of_one_chain_cannot_postpone_the_refusal()`. The row removes the environment at line 1305 BEFORE the parked poll is dispatched (line 1317), so the parked poll's control-plane read fails and it takes the `FromBinding` leg; no row parks a poll whose read HELD and lets a withdrawal be recorded while it is parked, which is the case the `Live` leg answers.

## Steps to Reproduce

1. Boot AppConfigData with the AppConfig control plane over one shared engine (as tests/all/deletion_does_not_break_a_bound_session.rs::Emulator does) and deploy a hosted configuration into an (application, environment, profile) triple.
2. StartConfigurationSession over the triple and poll once, so the chain holds two live tokens T0 (initial) and T1 (successor).
3. Take the AppConfig control-plane store's lock from the test thread and dispatch a poll of T1 on another thread so it parks on the control-plane read while the triple STILL resolves (the mirror of the existing test, which removes the environment first).
4. Release the control-plane lock just long enough for the parked poll to complete its read (so its Resolution is `Live`), then re-park it before the session-store guard is taken — or equivalently, delete the environment and call `store.withdraw_chain(&T0, now)` under the session store's guard, as the existing test does at lines 1355-1364, while the Live poll is still in flight.
5. Let the in-flight poll finish. Observed: `restore_chain` runs and `withdrawal_deadline(token)` is `None` for EVERY token of the chain — the deadline the withdrawn poll recorded is gone, so the next poll records a fresh deadline one WITHDRAWAL_SPAN later and keeps serving the configuration of a deleted environment. Expected per src/state.rs:622-628 and the test rule at lines 1255-1261: the deadline the chain already carries stands, and no number of in-flight polls moves it.
