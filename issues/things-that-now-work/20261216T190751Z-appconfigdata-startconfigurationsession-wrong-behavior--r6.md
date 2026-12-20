Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.appconfigdata#AppConfigData
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# The session mint is recorded with an instant read BEFORE the store guard was released and the control plane read, so the token's minted_at/expires_at predate the mint and the store's sweep is decided at an instant the clock has moved past

_Filed: 2026-12-16T19:07:51Z_
_Operation: StartConfigurationSession | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StartConfigurationSession::handle` reads the clock ONCE per resolution pass, at the TOP of the pass (`let now = std::time::SystemTime::now();`), uses it to read the name bindings and the rollout bucket under a first, short-lived guard of this service's store, then RELEASES that guard and reads two other stores with no guard of its own held — the AppConfig control plane (`resolve_deployed_triple`, which also calls `alarm_monitors::settle`) and, for a configuration profile whose bytes live at an external source, that source's own store (`source_content`). It then re-takes this store's guard and performs the whole WRITE of the call with that same, now-stale instant: `store.bind_names(binding.learned_names, now)` and `store.start_session(..., now)` -> `store_session(session, now)` -> `reclaim_sessions(now)` plus `minted_at = now` / `expires_at = expiry(now)`.

Two things in this crate are therefore untrue of the entry the mint writes:

* `Session::minted_at` is documented as "When the token this entry is keyed by was minted" and `expiry(now)` as "When a token minted at `now` stops being usable" — but the token is minted inside the SECOND guard, strictly after the control-plane (and external-source) read that `now` precedes. So the 24-hour lifetime the model documents on `InitialConfigurationToken` is measured from an instant before the token existed, shortened by the whole duration of that read.
* `reclaim_sessions(now)` — the store's own housekeeping sweep, which drops "the session entries that can no longer serve a poll" — is decided at an instant the clock has already moved past, so an entry whose lifetime ran out DURING the window survives the sweep; when the store is at `MAX_SESSIONS` the cap branch then evicts by `last_touched_at` instead, which can give up a still-live entry (whose token is afterwards refused the `Corrupted` verdict, per `lookup_token`'s `None => TokenLookup::Unrecognised` arm) while the dead entry stays.

The sibling handler in this same crate does the opposite, deliberately and with the rule spelled out: `GetLatestConfiguration` re-reads the clock AFTER taking the guard each decision is recorded under, and states that "EVERY decision below reads the clock where that decision is TAKEN — under the guard it is taken under ... and never carries an instant read before a guard this handler has since released". `state.rs`'s own `lookup_token` doc states the same discipline for this store. `StartConfigurationSession` is the one path that carries a pre-release instant into the guard it writes under.

## Evidence

CODE — the instant is read at the top of the pass, before the guard is released and the other stores are read, services/service-com-amazonaws-appconfigdata-appconfigdata/src/ops/start_configuration_session.rs:450-467:
```
        let token = loop {
            let now = std::time::SystemTime::now();
            let (bindings, rollout_bucket) = {
                let store = state.lock();
                (store.name_bindings(), store.mint_rollout_bucket(now))
            };
            let Some(resolution) = crate::state::resolve_deployed_triple(
                &*self.engine,
                &bindings,
                ...
                now,
            ) else {
```

CODE — the same stale instant is what the WRITE is recorded with, after the guard is re-taken, src/ops/start_configuration_session.rs:521-560:
```
            let mut store = state.lock();
            attempts_left -= 1;
            ...
            store.bind_names(binding.learned_names, now);
            break store.start_session(
                &input.application_identifier,
                &input.environment_identifier,
                &input.configuration_profile_identifier,
                binding.resolved,
                input.required_minimum_poll_interval_in_seconds,
                binding.configuration,
                rollout_bucket,
                now,
            );
```

REPO SELF-CONTRADICTION (1) — the sibling handler states the rule as a rule of this service and obeys it, src/ops/get_latest_configuration.rs:312-323:
```
        // This poll takes several decisions against the clock, and it takes them one at a
        // time: it reads two stores and takes their guards one after another, releasing
        // each before the next is taken. So there is no single instant "the poll" happens
        // at, and this handler reads none: EVERY decision below reads the clock where that
        // decision is TAKEN — under the guard it is taken under, where it is taken under
        // one — and never carries an instant read before a guard this handler has since
        // released.
```
and its own write block, src/ops/get_latest_configuration.rs:617-619:
```
        let next_poll_configuration_token = {
            let mut state = state.lock();
            let rotation_at = std::time::SystemTime::now();
```

REPO SELF-CONTRADICTION (2) — the store states the same discipline for itself, src/state.rs:762-765:
```
    /// `now` is the instant the decision is TAKEN, which is why a caller that asks again
    /// after releasing and re-taking the guard reads the clock again rather than passing an
    /// instant the clock has moved past: between two such lookups the token can only have
    /// moved further along its OWN lifetime, ...
```

REPO SELF-CONTRADICTION (3) — what the fields the stale instant fills are documented to mean, src/state.rs:255-260:
```
    /// When the token this entry is keyed by was minted: the poll that rotated it, or —
    /// for a session's first token — when the session was started. ...
    pub minted_at: SystemTime,
    /// When THIS token stops being usable ([`TOKEN_LIFETIME`] after it was minted).
    pub expires_at: SystemTime,
```
and src/state.rs:150-157:
```
/// When a token minted at `now` stops being usable.
...
fn expiry(now: SystemTime) -> SystemTime {
    now.checked_add(TOKEN_LIFETIME).unwrap_or(now)
}
```
with the write that fills them, src/state.rs:727-734:
```
    pub fn store_session(&mut self, mut session: Session, now: SystemTime) -> String {
        self.reclaim_sessions(now);
        let token = self.mint_token(now);
        session.minted_at = now;
        session.expires_at = expiry(now);
```
and the sweep that is decided with it, src/state.rs:843-851:
```
    fn reclaim_sessions(&mut self, now: SystemTime) {
        let mut reclaimed: Vec<(String, SystemTime)> = Vec::new();
        self.sessions.retain(|token, session| {
            let usable = now < session.expires_at;
```

TEST COVERAGE — the suite pins the clock discipline only for the POLL: tests/all/token_validation_and_lifetime.rs:36-40 ("a poll reads other services' stores and takes them one at a time, so it resolves the token it was given again under each guard of its own store that it takes, asking the clock as it stands under THAT guard") and `a_token_swept_while_its_own_poll_is_in_flight_is_still_expired`. No test parks a MINT between its clock reading and its write, so nothing covers the instant `start_session` is recorded with.

## Steps to Reproduce

1. Boot AppConfigData with the AppConfig control plane over one shared engine (as tests/all/configuration_session_poll.rs::Emulator does) and deploy a configuration into an (application, environment, profile) triple whose profile points at an EXTERNAL source (an SSM parameter or an S3 object), so the mint's control-plane read is followed by a second store read in `source_content`.
2. Park the mint in that window: take the AppConfig control-plane store's lock on the test thread, then dispatch POST /configurationsessions for the triple on another thread. The handler has already read `now` (start_configuration_session.rs:451) and released this service's guard; it now blocks inside `resolve_deployed_triple`.
3. Hold the lock for a measurable span (say 2 seconds), then release it and let the call finish.
4. Read the minted entry out of the session store (`ComAmazonawsAppconfigdataAppconfigdataState::session(token)`). Observed: `minted_at` is the instant from BEFORE the parked read, and `expires_at == minted_at + TOKEN_LIFETIME`, i.e. the token's documented 24-hour life is already ~2 seconds spent at the moment the response is written. Expected, per get_latest_configuration.rs:312-323 and state.rs:255-260/762-765: the instant is read under the guard the mint is recorded under, as the sibling handler's `rotation_at` is.
5. For the sweep half: before releasing the control-plane lock, insert (or move) another session entry whose `expires_at` falls strictly between the parked call's `now` and the release instant. Observed: when the parked call's `store_session` runs, `reclaim_sessions(now)` keeps that dead entry because `now < expires_at` under the stale instant; with the store at MAX_SESSIONS the cap branch then gives up a still-live entry by `last_touched_at` instead, and that live token is afterwards answered `TokenLookup::Unrecognised` -> `Corrupted` (state.rs:786-790).
