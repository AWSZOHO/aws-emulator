Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: f48e07101865412b421c5c51236934c28e53b4f3

# An UpdateActions-only request moves the live VersionId of a team that is still awaiting approval of a change, so the team's version later goes BACKWARD at activation

_Filed: 2026-12-13T15:06:18Z_
_Operation: UpdateApprovalTeam | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f48e07101865412b421c5c51236934c28e53b4f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateApprovalTeam` has two branches. The ACTIVE-team branch records a requested change and deliberately leaves the live `VersionId` / `LastUpdateTime` alone, because the version the response announces is the REQUESTED one and the live configuration is still the approved one. The other branch applies the request IN PLACE and calls `ApprovalTeam::bump_version`, which moves the live `VersionId` and `LastUpdateTime`.

The in-place branch is selected whenever `status != Active || !changes_configuration`. A team that is still awaiting its approvers' answer to a requested change has `status == PENDING` (set by `ApprovalTeam::request_update`), so an `UpdateActions`-only request (`SYNCHRONIZE_MFA_DEVICES`, which asks for no configuration member to change and is therefore deliberately NOT refused with the 409) lands in the in-place branch and bumps the LIVE version of a team whose live configuration its approvers already approved and whose requested version is still outstanding.

Two consequences:

1. The branch's own justification is false in this state. It says the team "has no approved configuration to protect" — but this team does: it was ACTIVE when the change was requested, and the sibling branch twenty lines above says in so many words that the live version id must stay where the approvers left it while the requested configuration is awaiting approval.
2. The team's live version then goes BACKWARD. Create mints version 1; a configuration change mints the requested version 2 (`mint_version`, documented "A fresh, never-reused version number"); the `UpdateActions`-only call mints 3 and makes it LIVE, and the response announces `VersionId: "3"`; when the outstanding change is finally activated, `activate_pending_update` installs the requested version, so `GetApprovalTeam` reports the team's live `VersionId` as "2" again. Version "3", which this service announced as the team's version and which `GetApprovalTeam` reported as live, exists nowhere afterwards, and `LastUpdateTime` moves twice for one approved change.

## Evidence

The in-place branch's stated precondition — services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/update_approval_team.rs:550-552:
```
// A team whose configuration has never been activated — and one that is no longer
// active — has no approved configuration to protect, so the change is applied
// where it was asked for.
```
but the branch is reached for a team that DOES have one, because the ACTIVE-branch guard is `status == TeamStatus::Active && changes_configuration` (update_approval_team.rs:432) while a team awaiting approval of a change is `PENDING` — state.rs:1744-1748:
```
    pub fn request_update(&mut self, requested: PendingTeamUpdate) {
        self.status = TeamStatus::Pending;
```
and an `UpdateActions`-only request is deliberately let through that state — update_approval_team.rs:372-381:
```
        let changes_configuration = input.description.is_some()
            || input.approval_strategy.is_some()
            || input.approvers.is_some();
...
        if let Some(version_id) = outstanding_update.filter(|_| changes_configuration) {
```
The rule the sibling branch states for exactly this situation — update_approval_team.rs:524-529:
```
            // The live version id and `LastUpdateTime` stay where the approvers left
            // them: the ONE version id this request answers with is the REQUESTED one
            // (`version` below), so moving the live one here would make a version no
            // response ever announced the team's live one, while the configuration it
            // names is still the one awaiting the team's approval.
```
what the in-place branch does instead — update_approval_team.rs:578-584:
```
        if synchronize_mfa_devices {
            team.synchronize_mfa_devices();
            applied = true;
        }
        if applied {
            team.bump_version(now);
        }
```
with state.rs:1708-1712:
```
    pub fn bump_version(&mut self, now: SystemTime) {
        self.version = self.mint_version();
        self.version_id = self.version.to_string();
        self.last_update_time = Some(now);
```
and the regression at activation — state.rs:1834 inside `activate_pending_update`:
```
        self.version_id = update.version_id;
```
against `mint_version`'s own doc, state.rs:1689-1693:
```
    /// A fresh, never-reused version number for this team.
    pub fn mint_version(&mut self) -> u64 {
```
Test coverage: `tests/all/pending_team_update.rs`, `tests/all/update_while_a_version_is_outstanding.rs` and `tests/all/approver_mfa_synchronization.rs` cover the pending-update handshake and the synchronization action; none of them pins the live `VersionId` of a team that receives an `UpdateActions`-only request WHILE a requested version is outstanding, which is why the two branches can disagree here.

## Steps to Reproduce

1. CreateApprovalTeam with a valid approver set; wait for the invitation responses to come due so GetApprovalTeam reports Status ACTIVE and VersionId "1".
2. UpdateApprovalTeam with only `Description` changed. The response announces the REQUESTED version ("2"); GetApprovalTeam reports Status PENDING / UPDATE_PENDING_APPROVAL, live VersionId "1" and PendingUpdate.VersionId "2".
3. UpdateApprovalTeam again with ONLY `UpdateActions: ["SYNCHRONIZE_MFA_DEVICES"]` (no Description, ApprovalStrategy or Approvers). It is not refused, and the response announces VersionId "3".
4. GetApprovalTeam: the team's live VersionId is now "3" and LastUpdateTime has moved, although the configuration its approvers approved has not changed and version "2" is still awaiting approval.
5. Let the requested change's approval and activation come due, then GetApprovalTeam again: the live VersionId is "2" — lower than the "3" the previous call announced — and version "3" is reported by nothing.
