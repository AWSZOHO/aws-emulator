Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.appconfigdata#AppConfigData
Issue-Commit: bc9c830d5a5a13ea2f6a54f39db5e3e22e2681de

# The poll's verdict lookup re-takes the store guard with the instant read before the identity gate, so a token that expires during authorization is refused 'Corrupted' instead of 'Expired'

_Filed: 2026-12-15T06:58:53Z_
_Operation: GetLatestConfiguration | Class: error-response_

> _Note: this issue was identified against the code base at commit `bc9c830d5a5a13ea2f6a54f39db5e3e22e2681de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetLatestConfiguration` takes this service's session-store guard three separate times: STEP 0 (to name the configuration the authorization decision is taken against), STEP 1 (the verdict about the presented token), and STEP 4 (the rotation). Between STEP 0 and STEP 1 the guard is RELEASED and `crate::state::identity_authorization::refusal` runs, which takes the STS store's guard and the IAM store's guard and evaluates the caller's policy documents — a window of real duration during which any other caller's `store_session` can run `reclaim_sessions` and sweep this token's entry.

STEP 4 reads the clock again under the guard it records the rotation under (`rotation_at`). STEP 1 does not: it re-takes the guard and asks `lookup_token(&token, now)` with the instant read at the very top of the handler, before STEP 0 ever took the guard. The crate states the discipline STEP 1 breaks in two places — `lookup_token`'s own doc and the handler's own comment above `let now = ...` — and the consequence it states must never follow does follow:

* STEP 0 answers `Usable` (entry held, `now < expires_at`).
* During the identity gate another caller sweeps the entry, because ITS reading of the clock had already passed `expires_at`.
* STEP 1, asked with the stale `now`, finds no entry and asks `reclaimed_token_has_expired(token, now)`, which is `now >= expires_at` — still `false`, because `now` was read before the token ran out. So `lookup_token` answers `Unrecognised`, and the handler refuses the poll with `bad_configuration_token("Corrupted")`.

The client is therefore told its token "was corrupted and could not be understood by the service" for a token this service minted and whose lifetime merely ran out mid-call — exactly the verdict flip `lookup_token`'s contract forbids ("WHICH verdict an unusable one earns is a property of the TOKEN rather than of what the store still happens to hold ... two of them asked for the same instant cannot disagree about it"). The same flip also occurs when the concurrent caller evicts the entry at `MAX_SESSIONS` while the token is still live: STEP 0 says `Usable`, STEP 1 says `Corrupted`.

The fix is the one STEP 4 already applies: read the clock under the guard STEP 1 takes, instead of carrying the pre-gate instant across the release.

## Evidence

CODE — the instant is read once, before any guard is taken, services/service-com-amazonaws-appconfigdata-appconfigdata/src/ops/get_latest_configuration.rs:307-314:
```
        // The instant this poll was received, which the verdict about the presented token
        // and the resolution of the configuration it is over are decided at. It is the
        // instant THOSE decisions are taken; a decision this handler takes later, after it
        // has released a store it took the guard of, reads the clock again (STEP 4), because
        // what a token is worth is its own lifetime against the clock and the clock does not
        // stop while a store is being read.
        let now = std::time::SystemTime::now();
        let token = input.configuration_token;
```
The stated criterion — "a decision this handler takes later, after it has released a store it took the guard of, reads the clock again" — is exactly STEP 1's position, yet only STEP 4 obeys it.

CODE — STEP 0 takes the guard, uses `now`, and releases it, get_latest_configuration.rs:349-364:
```
        let addressed = {
            let store = state.lock();
            match store.lookup_token(&token, now) {
                crate::state::TokenLookup::Usable(session) => {
...
        };
```

CODE — the gate that runs with NO guard of this store held, reading two OTHER services' stores, get_latest_configuration.rs:365-372:
```
        if let Some(denial) = crate::state::identity_authorization::refusal(
            &*self.engine,
            ctx,
            <Self as smithy_server_runtime::Operation>::NAME,
            addressed
                .as_deref()
                .unwrap_or(crate::state::identity_authorization::ANY_RESOURCE),
        ) {
```
and what it does inside, src/state/identity_authorization.rs:292-298:
```
    let identity = match sts_store::service_state(engine) {
        Some(sts) => sts_store::resolve_caller(
            &mut sts.lock(),
            &access_key_id,
            SystemTime::now(),
            ctx.credential_store(),
        ),
```

CODE — STEP 1 re-takes the guard and passes the PRE-GATE instant, get_latest_configuration.rs:395-415:
```
        let session = {
            let state = state.lock();
...
            let session = match state.lookup_token(&token, now) {
                crate::state::TokenLookup::Usable(session) => session.clone(),
                crate::state::TokenLookup::Expired => {
                    return Err(bad_configuration_token("Expired"))
                }
                crate::state::TokenLookup::Unrecognised => {
                    return Err(bad_configuration_token("Corrupted"))
                }
            };
```

SIBLING PATH IN THE SAME FILE that does it correctly — STEP 4, get_latest_configuration.rs:584-595:
```
        let next_poll_configuration_token = {
            let mut state = state.lock();
            let rotation_at = std::time::SystemTime::now();
            match state.lookup_token(&token, rotation_at) {
                crate::state::TokenLookup::Usable(_) => {}
                crate::state::TokenLookup::Expired => {
                    return Err(bad_configuration_token("Expired"))
                }
```
with its own comment stating the rule, get_latest_configuration.rs:573-583:
```
        // That re-check — and every instant this rotation records — is asked of the clock
        // as it stands when the rotation is TAKEN, read under the guard the rotation is
        // recorded under, and not at the instant this handler read before it released the
        // store: what a token is worth is its own lifetime against the clock, so asking
        // about an instant the clock has already moved past asks a question no caller
        // presented.
```

REPO SELF-CONTRADICTION — the store declares the invariant STEP 1 breaks, src/state.rs:736-751 (`lookup_token`'s doc):
```
    /// A token is bounded by TIME and by nothing else, and WHICH verdict an unusable one
    /// earns is a property of the TOKEN rather than of what the store still happens to
    /// hold ([`MAX_RECLAIMED_TOKENS`], [`Self::reclaimed_token_has_expired`]) — so every
    /// lookup that decides what to answer a presented token ... resolves it through
    /// this one function and two of them asked for the same instant cannot disagree about
    /// it: a token whose entry is reclaimed between them is answered exactly as it was by
    /// the first.
    ///
    /// `now` is the instant the decision is TAKEN, which is why a caller that asks again
    /// after releasing and re-taking the guard reads the clock again rather than passing an
    /// instant the clock has moved past
```

CODE — why the stale instant produces `Unrecognised` rather than `Expired`, src/state.rs:759-772 and 785-789:
```
    pub fn lookup_token(&self, token: &str, now: SystemTime) -> TokenLookup<'_> {
        match self.sessions.get(token) {
            Some(session) if now < session.expires_at => TokenLookup::Usable(session),
            Some(_) => TokenLookup::Expired,
            None if self.reclaimed_token_has_expired(token, now) => TokenLookup::Expired,
            None => TokenLookup::Unrecognised,
        }
    }
```
```
    pub fn reclaimed_token_has_expired(&self, token: &str, now: SystemTime) -> bool {
        self.reclaimed_tokens
            .get(token)
            .is_some_and(|expires_at| now >= *expires_at)
    }
```

SMITHY — the two modelled problems the flip swaps, `InvalidParameterProblem` (smithy_query query="shape" shape="InvalidParameterProblem"): `Corrupted` — "The parameter was corrupted and could not be understood by the service."; `Expired` — "The parameter was expired and can no longer be used." A token this service minted whose 24-hour lifetime ran out is the second, never the first.

TEST COVERAGE — tests/all/token_validation_and_lifetime.rs covers the sweep window only around the ROTATION lookup (its note at line 1143: "assertions rest on — they hold whichever side of the window the sweep lands on"); nothing exercises a sweep landing between STEP 0 and STEP 1, so the two lookups' disagreement is unpinned. Prior FIXED issues 20261202T200843Z and 20261209T172925Z both name "the second token lookup"/"the rotation's second token lookup" (STEP 4) and left STEP 1 reading the pre-gate instant.

## Steps to Reproduce

1. Boot the emulator with AppConfigData and the AppConfig control plane over one shared engine (as tests/all/configuration_session_poll.rs::Emulator does) and deploy a hosted configuration into an (application, environment, profile) triple.
2. StartConfigurationSession over that triple and keep the InitialConfigurationToken T.
3. Age T so that its `expires_at` falls a few milliseconds in the future (set `Session::expires_at` on the stored entry, the way tests/all/token_validation_and_lifetime.rs reaches into the store).
4. Call GetLatestConfiguration?configuration_token=T, arranging for an IAM/STS-backed caller so that `identity_authorization::refusal` takes the STS and IAM guards and takes long enough for `expires_at` to pass during it.
5. While that gate runs, have a second caller complete a StartConfigurationSession (or any served poll), which runs `store_session` -> `reclaim_sessions` with its own, later, reading of the clock and sweeps T's entry into `reclaimed_tokens`.
6. Observed: the first poll answers 400 BadRequestException with `Message: "Token not valid"`, `Reason: "InvalidParameters"` and `Details.InvalidParameters.ConfigurationToken.Problem = "Corrupted"` — STEP 1 asked `lookup_token` with the pre-gate `now`, found no entry, and `reclaimed_token_has_expired(T, now)` was still false. Expected, per src/state.rs:736-751 and the STEP-4 path: `Problem = "Expired"`, the verdict T's own lifetime earns it.
7. Repeat with the entry evicted at MAX_SESSIONS instead of by expiry to see the same flip for a token that is still live: STEP 0 resolves it Usable, STEP 1 answers Corrupted.
