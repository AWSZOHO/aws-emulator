Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: ffd8b8e27e13d686376f367170d8846af0fd3d03

# The "you cannot specify both" AdminScope rule is implemented twice in admin_scope_error, once per scope member

_Filed: 2026-12-20T06:53:43Z_
_Operation: PutAdminAccount | Class: maintainability_

> _Note: this issue was identified against the code base at commit `ffd8b8e27e13d686376f367170d8846af0fd3d03`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::admin_scope_error` is this crate's single validator of a caller-supplied `AdminScope` (called only from `PutAdminAccount`). Inside it, the SAME two-part rule — "an all-X-enabled flag cannot be combined with a list of X" and "an all-X-enabled flag cannot be combined with an exclusion of X" — is written out twice: once over `AccountScope` (`all_accounts_enabled` / `accounts` / `exclude_specified_accounts`) and once over `OrganizationalUnitScope` (`all_organizational_units_enabled` / `organizational_units` / `exclude_specified_organizational_units`). The function's own doc already states the two are one rule ("the identical pair for organizational units"), so the duplication is acknowledged rather than motivated, and the two copies can drift: a change to how "specified" is judged (today `!listed.is_empty()`) has to be made twice, and the copies already differ in what follows them — the account arm also weighs each listed entry's shape, the organizational-unit arm weighs none.

The rule is the same branch shape with only the member names differing, and those names only travel into the refusal text. Lifting it into one helper parameterised by the three member names reproduces the current messages verbatim, so no response and no existing test changes.

## Evidence

Both copies are in `services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs`, inside one function:

Account arm — state.rs:3266-3283:
```
    if let Some(account_scope) = scope.account_scope.as_ref() {
        let listed = account_scope.accounts.as_deref().unwrap_or_default();
        if account_scope.all_accounts_enabled && !listed.is_empty() {
            return Some(
                "AccountScope$AllAccountsEnabled and AccountScope$Accounts cannot both be \
                 specified: either enable management of all accounts or list the accounts to \
                 manage"
                    .to_string(),
            );
        }
        if account_scope.all_accounts_enabled && account_scope.exclude_specified_accounts {
```

Organizational-unit arm — state.rs:3291-3311:
```
    if let Some(ou_scope) = scope.organizational_unit_scope.as_ref() {
        let listed = ou_scope.organizational_units.as_deref().unwrap_or_default();
        if ou_scope.all_organizational_units_enabled && !listed.is_empty() {
            return Some(
                "OrganizationalUnitScope$AllOrganizationalUnitsEnabled and \
                 OrganizationalUnitScope$OrganizationalUnits cannot both be specified: either \
                 enable management of all organizational units or list the ones to manage"
                    .to_string(),
            );
        }
        if ou_scope.all_organizational_units_enabled
            && ou_scope.exclude_specified_organizational_units
```

The function's own doc names them as one rule — state.rs:3249-3256:
```
/// * "You can either enable management of all accounts through this operation,
///   or you can specify a list of accounts to manage in
///   `AccountScope$Accounts`. You cannot specify both."
///   (`AccountScope$AllAccountsEnabled`), and the same sentence for excluding
///   accounts (`AccountScope$ExcludeSpecifiedAccounts`);
/// * the identical pair for organizational units
///   (`OrganizationalUnitScope$AllOrganizationalUnitsEnabled` /
///   `$ExcludeSpecifiedOrganizationalUnits`);
```

The one call site is `src/ops/put_admin_account.rs:347-358`:
```
        if let Some(reason) = input
            .admin_scope
            .as_ref()
            .and_then(crate::state::admin_scope_error)
```

Test coverage that pins the behaviour (status + error code only, not the message text), `tests/all/admin_account_scopes.rs:639-747` — `an_admin_scope_that_breaks_a_documented_constraint_is_refused_and_writes_nothing`, whose rows are "all accounts and a list of accounts", "all accounts and an exclusion", "all organizational units and a list of them" and "all organizational units and an exclusion", each asserted as `(400, "InvalidInputException")`.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs` lines 3265-3312 and compare the `account_scope` block with the `organizational_unit_scope` block: the same two conditions (`all_*_enabled && !listed.is_empty()`, `all_*_enabled && exclude_specified_*`) appear once each per block.
2. Read the function's doc at state.rs:3249-3256, which calls the second block "the identical pair for organizational units".
3. Note the copies have already diverged in what follows them: state.rs:3284-3289 validates each `AccountScope$Accounts` entry, while the organizational-unit block weighs no entry at all.
4. Run `tests/all/admin_account_scopes.rs::an_admin_scope_that_breaks_a_documented_constraint_is_refused_and_writes_nothing` — all four rows assert only (400, InvalidInputException), so collapsing the two copies into one helper parameterised by the member names keeps every response and this test unchanged.
