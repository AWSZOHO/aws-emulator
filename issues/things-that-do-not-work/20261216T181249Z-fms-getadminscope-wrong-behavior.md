Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: 15731d5f1c731544b14279ca6ec0c56073ac53a9

# GetAdminScope reports the default administrator's PolicyTypeScope with the one flag this crate reads as "all policy types EXCEPT third-party"

_Filed: 2026-12-16T18:12:49Z_
_Operation: GetAdminScope | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `15731d5f1c731544b14279ca6ec0c56073ac53a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

For the organization's DEFAULT administrator, `GetAdminScope` answers the derived `crate::state::default_admin_scope()`, whose `PolicyTypeScope` sets `AllPolicyTypesEnabled: true` and lists no `PolicyTypes`.

This crate's own reader of that member — `admin_scope_manages_policy_type` — interprets `AllPolicyTypesEnabled: true` as "every `SecurityServiceType` EXCEPT `THIRD_PARTY_FIREWALL`", quoting the model sentence for it. So the `AdminScope` document `GetAdminScope` serves for the default administrator states, in this service's own vocabulary, that the default administrator may NOT manage third-party firewall policies — while the very sentence that defines the flag says third-party policy types can ONLY be managed by the Firewall Manager default administrator, and the crate's own doc for `default_admin_scope` claims the scope it builds is "administration of all policy types".

The two readings of one flag live in the same file and disagree: `default_admin_scope()` writes the flag meaning "everything", `admin_scope_manages_policy_type()` reads the same flag meaning "everything but third-party". A client that resolves the reported scope the way this crate resolves a delegated administrator's scope concludes the default administrator is barred from the one policy type only it may manage.

(The disagreement is currently latent inside the service because `policy_status` short-circuits to ACTIVE when no delegated scope is in force and never runs the default scope through that reader — but the wrong document still reaches the wire from `GetAdminScope`.)

## Evidence

Smithy model, `PolicyTypeScope$AllPolicyTypesEnabled` (smithy_query shape=PolicyTypeScope): "Allows the specified Firewall Manager administrator to manage all Firewall Manager policy types, except for third-party policy types. Third-party policy types can only be managed by the Firewall Ma…" (truncated by the tool; the crate quotes the rest of the sentence itself, below).

The crate's reader of that flag — services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs:3162-3166:
```
/// The `SecurityServiceType` of a THIRD-PARTY firewall policy: the policy type
/// `PolicyTypeScope$AllPolicyTypesEnabled` excepts, because "third-party policy
/// types can only be managed by the Firewall Manager default administrator".
pub const SECURITY_SERVICE_THIRD_PARTY_FIREWALL: &str = "THIRD_PARTY_FIREWALL";
```
and state.rs:3181-3187:
```
pub fn admin_scope_manages_policy_type(scope: &AdminScope, security_service_type: &str) -> bool {
    let Some(policy_type_scope) = scope.policy_type_scope.as_ref() else {
        return false;
    };
    if policy_type_scope.all_policy_types_enabled {
        return security_service_type != SECURITY_SERVICE_THIRD_PARTY_FIREWALL;
    }
```

The writer of the same flag for the default administrator — state.rs:3086-3111:
```
/// Derived rather than stored, because it follows from the role: the default
/// administrator "has full administrative scope that allows administration of
/// all policy types, accounts, organizational units, and Regions"
/// (`AssociateAdminAccount`), which is exactly every "all … enabled" member of
/// `AdminScope`'s four scopes set.
pub fn default_admin_scope() -> AdminScope {
    ...
        policy_type_scope: Some(PolicyTypeScope {
            policy_types: None,
            all_policy_types_enabled: true,
        }),
```

That document is what the operation returns — src/ops/get_admin_scope.rs:229-235:
```
        if let Some(admin) = default_admin.filter(|admin| input.admin_account == admin.account_id) {
            return Ok(GetAdminScopeOutput {
                admin_scope: Some(crate::state::default_admin_scope()),
```

Test coverage: tests/all/admin_account_scopes.rs:197-204 (`full_admin_scope()`, which pins `"PolicyTypeScope": { "AllPolicyTypesEnabled": true }`) asserted by `the_default_administrator_has_full_scope_and_cannot_be_rescoped` (admin_account_scopes.rs:518-537) with the stated reason "the default administrator has full administrative scope" — the reason the model sentence above contradicts for this one member. The sibling suite tests/all/policy_status_derivation.rs:252-255 pins the opposite reading of the same flag for a delegated administrator: `manages_policy_type: |policy_type| policy_type != THIRD_PARTY_FIREWALL`.

## Steps to Reproduce

1. Boot the fms emulator with an organization whose management account is the emulator account
2. Call AssociateAdminAccount with AdminAccount = the emulator account id
3. Call GetAdminScope with AdminAccount = that same account (the organization's default administrator)
4. Observe the response's AdminScope.PolicyTypeScope is `{"AllPolicyTypesEnabled": true}` with no PolicyTypes
5. Resolve that scope the way crate::state::admin_scope_manages_policy_type (state.rs:3185-3186) resolves it: THIRD_PARTY_FIREWALL is excluded, i.e. the response says the default administrator may not manage third-party firewall policies — the one policy type the member's own documentation says only the default administrator may manage
