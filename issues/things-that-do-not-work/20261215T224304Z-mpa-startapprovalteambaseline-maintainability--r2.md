Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 7a0d8374249cce4a5c74563094c3517d78ea40de

# StartApprovalTeamBaseline's header claims it is "the one operation of this model that mints a session", which its own inline comment and two sibling handlers contradict

_Filed: 2026-12-15T22:43:04Z_
_Operation: StartApprovalTeamBaseline | Class: maintainability_

> _Note: this issue was identified against the code base at commit `7a0d8374249cce4a5c74563094c3517d78ea40de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The module header of `ops/start_approval_team_baseline.rs` states, as a rule of this service, that this operation is the only session minter and the only place a `crate::state::Session` is created. That is false in this crate: `UpdateApprovalTeam` and `StartActiveApprovalTeamDeletion` both mint a session through the same `crate::state::ComAmazonawsMpaAwsfluffycoreserviceState::start_session` path, which `Session::for_team` is reached from. The same file's own inline comment says exactly that two paragraphs further down ("the baseline session and the update session `UpdateApprovalTeam` starts differ only in their kind and their approvers"), and `state.rs` enumerates all three minters. The header is therefore a stated invariant the crate breaks, and it is the kind of claim a reader relies on when deciding where a session-wide rule belongs: the already-fixed session-ceiling issue on this very operation existed precisely because the session-starting rule lives in three handlers, not one. Correcting the sentence to name the three session-starting operations (as `state.rs` and this file's own inline comment already do) changes no response and no test.

## Evidence

The false claim — services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/start_approval_team_baseline.rs:4-7:
```
//! Starts a BASELINE SESSION for an ACTIVE approval team's approvers and records it in
//! [`crate::state`], where `GetSession` reads it back. This is the one operation of this
//! model that mints a session, so it is the one place a [`crate::state::Session`] comes
//! into being.
```
The same file contradicting it — start_approval_team_baseline.rs:328-332:
```
        // The one path every session of this service is recorded through
        // (`crate::state::ComAmazonawsMpaAwsfluffycoreserviceState::start_session`), so
        // the baseline session and the update session `UpdateApprovalTeam` starts differ
        // only in their kind and their approvers — and a session that cannot be built
        // writes nothing, so this refusal leaves the store as it was.
```
The state module naming all three minters — src/state.rs:2247-2252:
```
/// Three operations of this model put a request to a team's approvers:
/// `StartApprovalTeamBaseline` starts a baseline session, `UpdateApprovalTeam` puts the
/// change it was asked for to the team that has to approve it, and
/// `StartActiveApprovalTeamDeletion` puts the deletion of an active team to it
```
The two sibling handlers that really do mint a session:
- src/ops/update_approval_team.rs:490-496 — `let Some(session_arn) = state.start_session(\n                crate::state::SessionKind::Update,` …
- src/ops/start_active_approval_team_deletion.rs:314-320 — `let Some(session_arn) = state.start_session(\n                    crate::state::SessionKind::Deletion,` …
and the one construction point the header claims for itself — src/state.rs:4229-4243 `pub fn start_session(&mut self, kind: SessionKind, …)`, which calls `Session::for_team` (src/state.rs:2380) for all three kinds.

Test coverage that must stay unchanged (all three minters are exercised today): tests/all/baseline_session_minting.rs, tests/all/approval_sessions.rs, tests/all/pending_baseline_session_uniqueness.rs, tests/all/session_listing.rs and tests/all/refused_write_mints_nothing.rs. A doc-only correction leaves every response byte-identical.

## Steps to Reproduce

1. Read services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/start_approval_team_baseline.rs:4-7 — "This is the one operation of this model that mints a session, so it is the one place a [`crate::state::Session`] comes into being."
2. grep -n 'start_session(' services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops — three handlers call it: start_approval_team_baseline.rs:333, update_approval_team.rs:490, start_active_approval_team_deletion.rs:314.
3. Read src/state.rs:2245-2256 and start_approval_team_baseline.rs:328-332, both of which state that three operations put a request to a team's approvers and that `start_session` is the one path every session is recorded through.
4. Observe that the header invariant is contradicted by the same file, by the state module, and by the two sibling handlers.
