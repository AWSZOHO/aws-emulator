Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.ssmguiconnect#SSMGuiConnect
Issue-Commit: b4f8cec595ad59c16e5d1b279f7ee175d2c3c528

# Two contradictory statements of what the authorization gate does to the stores it reads: one paragraph says it writes nothing, the next describes the write it makes

_Filed: 2026-12-13T08:40:10Z_
_Operation: GetConnectionRecordingPreferences | Class: maintainability_

> _Note: this issue was identified against the code base at commit `b4f8cec595ad59c16e5d1b279f7ee175d2c3c528`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::authorization`'s module documentation states what the IAM decision every operation of this service takes does to the two cross-service stores it reads (IAM's and STS's) TWICE, and the two statements contradict each other three lines apart:

* the "What one decision costs, and what it reads" paragraph says the decision "writes nothing to either store it reads" — i.e. neither the IAM store nor the STS store;
* the very next paragraph says the opposite and explains why it is acceptable: resolving the caller "goes through STS's own `resolve_caller`, which materialises the session expiries the clock has already made due before it answers: that write is owed at the same instant whether or not anybody called".

The code implements the second statement: `caller()` takes a MUTABLE guard on the STS store and hands it to `sts_store::resolve_caller`, whose own signature takes `state: &mut StsState` and whose doc says "Expiries the clock has made due are materialised first". So the first sentence describes behaviour this crate does not have.

This matters because the sentence is load-bearing for the one operation that must not write: `GetConnectionRecordingPreferences` is `@readonly` and takes this same decision before it reads the singleton (its handler doc leans on the module for that), and the contradicting second paragraph is precisely the justification for why "a REPORTING operation of this service may take this decision too". A fixer reading only the first sentence would conclude the gate is write-free and could, for example, drop the justification paragraph, re-order the gate relative to a store guard, or re-assert the write-free claim elsewhere — the two sentences cannot both be maintained.

The defect is confined to the stale sentence: the implemented behaviour, every response, and every existing test stay exactly as they are (the write itself is a clock-due materialisation and is correct).

## Evidence

Side 1 — the claim that nothing is written, `services/service-com-amazonaws-ssmguiconnect-ssmguiconnect/src/state/authorization.rs:80-83`:
```
//! here reads the host's environment or filesystem, opens a socket, or spawns anything. The
//! decision is taken with NO store guard of this service held and writes nothing to either
//! store it reads, and every lookup answers an `Option`, so a value no store holds leaves
//! the caller unauthorized instead of panicking.
```
("either store it reads" is defined two lines above as "the two in-process stores", `src/state/authorization.rs:79`, which are IAM's and STS's — `src/state/authorization.rs:92-94`.)

Side 2 — the same module doc describing the write, `src/state/authorization.rs:85-88`:
```
//! Resolving the caller goes through STS's own `resolve_caller`, which materialises the
//! session expiries the clock has already made due before it answers: that write is owed at
//! the same instant whether or not anybody called, which is why a REPORTING operation of
//! this service may take this decision too.
```

The code that settles which statement is true, `src/state/authorization.rs:279-286`:
```
    let access_key_id = ::emulator_server::extract_akid(&ctx.parts().headers);
    let identity = match sts_store::service_state(engine) {
        Some(sts) => sts_store::resolve_caller(
            &mut sts.lock(),
            &access_key_id,
            SystemTime::now(),
            ctx.credential_store(),
        ),
```
and the callee it hands a mutable guard to, `services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/src/state.rs:1210-1217`:
```
/// Expiries the clock has made due are materialised first, so an expired session is
/// refused rather than answered.
pub fn resolve_caller(
    state: &mut StsState,
    access_key_id: &str,
    now: SystemTime,
    store: &CredentialStore,
) -> Result<Identity, ExpiredSession> {
```

The `@readonly` operation that reaches it, `src/ops/get_connection_recording_preferences.rs:173-175`:
```
        if let Some(message) =
            crate::state::authorization::refusal(&*self.engine, ctx, Self::NAME)
        {
```

Test coverage that must stay unchanged (behaviour is correct; only the stale sentence is wrong): `tests/all/identity_authorization.rs:529` `a_principal_with_no_policy_is_refused_every_operation`, `:668` `the_grant_restores_each_operations_own_outcome`, `:773` `a_refused_call_discloses_nothing_and_changes_nothing`, and `:840` `a_region_scoped_grant_serves_only_that_regions_calls` all drive this gate over the wire for all three operations; `tests/all/connection_recording_preferences.rs:877` `reads_do_not_change_what_a_later_caller_sees` pins that a Get leaves this service's own state untouched.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-ssmguiconnect-ssmguiconnect/src/state/authorization.rs:79-83` — the decision "writes nothing to either store it reads", where "either store" is the IAM store and the STS store.
2. Read the next paragraph, `src/state/authorization.rs:85-88` — the same decision makes a write to STS ("that write is owed at the same instant whether or not anybody called").
3. Follow the code: `src/state/authorization.rs:281-282` passes `&mut sts.lock()` to `sts_store::resolve_caller`, whose signature (`services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/src/state.rs:1212-1217`) takes `state: &mut StsState` and whose doc (`:1210-1211`) states the expiry materialisation — so the write happens and the first sentence is false.
4. Note that `GetConnectionRecordingPreferences`, the `@readonly` operation, reaches that decision at `src/ops/get_connection_recording_preferences.rs:173-175`, so the false sentence is the one a reader checks the read-only claim against.
