Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.eksauth#EKSAuthFrontend
Issue-Commit: e6f51d02568624dcaa3b613cc52998bc685f428a

# Hand-rolled assumed-role session ARN duplicates service_common::iam_role::assumed_role_session_arn

_Filed: 2026-12-15T16:46:22Z_
_Operation: AssumeRoleForPodIdentity | Class: maintainability_

> _Note: this issue was identified against the code base at commit `e6f51d02568624dcaa3b613cc52998bc685f428a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The session-vending path of this operation spells the STS assumed-role session ARN (`arn:<partition>:sts::<account>:assumed-role/<role name>/<session name>`) with its own `format!` in `state/role_session.rs`, although `service_common` — a crate this service crate already depends on and already calls the READING half of in the same crate — carries the one WRITING of exactly that shaping, `::service_common::iam_role::assumed_role_session_arn(role_arn, session_name)`, whose own documentation names the other private copies of the shaping as copies "to be MIGRATED onto it". Two call sites in this crate (`chained_role`'s trust-policy principal spelling and `mint`'s answer/identity value) go through the private copy, so the ARN this operation reports and the principal spelling its chain is judged by can drift from every other service's rendering of the same identity.

The substitution is response-identical for every input this crate can reach: `resolved_role` builds `partition`, `account` and `name` from `::service_common::arn::parse(role_arn)` of the very same role ARN (and refuses with `None` when the value is not an ARN), which is the same derivation the shared helper performs, and this crate's own test composes its expectation that same way. Responses and existing tests therefore stay unchanged.

## Evidence

THIS CRATE's private copy — services/service-com-amazonaws-eksauth-eksauthfrontend/src/state/role_session.rs:331-338:
```
/// The ARN of the session `session_name` of `role`, which is what AWS reports for an
/// assumed-role identity.
fn assumed_role_user_arn(role: &ResolvedRole, session_name: &str) -> String {
    format!(
        "arn:{}:sts::{}:assumed-role/{}/{session_name}",
        role.partition, role.account, role.name
    )
}
```
(called twice: role_session.rs:210 `let session_arn = assumed_role_user_arn(association_role, &plan.session_name);` and role_session.rs:276 `let assumed_role_user_arn = assumed_role_user_arn(role, &plan.session_name);`)

THE CRATE API THAT REPLACES IT — services/common/src/iam_role.rs:152-189:
```
/// The ARN of the SESSION a service acts as while it performs a call under the role
/// `role_arn`, opened under the session name `session_name`:
/// `arn:<partition>:sts::<account>:assumed-role/<role name>/<session name>`.
...
/// `session_name` is the caller's: the name of the session the acting service opens, which
/// each such service states once for itself. Two private copies of this shaping predate this
/// function — `assumed_role_principal` in the AppSync crate's
/// `service::graphql_api::data_source_role` and `session_principal` in its
/// `service::graphql_api::lambda` — and both are to be MIGRATED onto it in the change that owns
/// that service.
#[must_use]
pub fn assumed_role_session_arn(role_arn: &str, session_name: &str) -> String {
    let parsed = crate::arn::parse(role_arn);
    ...
    format!("arn:{partition}:sts::{account}:assumed-role/{role}/{session_name}")
}
```

THE SAME MODULE IS ALREADY A DEPENDENCY OF THIS CRATE — services/service-com-amazonaws-eksauth-eksauthfrontend/src/service/identity_authorization.rs:448:
```
    if let Some(role_name) = ::service_common::iam_role::assumed_role_session_role_name(&caller.arn)
```

EQUIVALENCE — the private copy's three fields come from the same ARN parse the helper performs, services/service-com-amazonaws-eksauth-eksauthfrontend/src/state/role_session.rs:387-396 and 409-416:
```
    let parsed = ::service_common::arn::parse(role_arn)?;
    let name = parsed
        .resource
        .strip_prefix("role/")
        .filter(|name| !name.is_empty())?
        .rsplit('/')
        .next()?
        .to_string();
...
        account: parsed.account.to_string(),
        partition: parsed.partition.to_string(),
```

TEST COVERAGE that pins the value and composes it by that same derivation — services/service-com-amazonaws-eksauth-eksauthfrontend/tests/all/assumed_role_user_is_the_session_identity.rs:56-68:
```
pub(crate) fn assumed_role_user_arn_of(role_arn: &str, session_name: &str) -> String {
    let fields: Vec<&str> = role_arn.splitn(6, ':').collect();
    ...
    format!("arn:{partition}:sts::{account}:assumed-role/{name}/{session_name}")
}
```
plus `tests/all/assumed_role_user_id.rs` and `tests/all/vended_session_principal.rs`, which read the same member through the shared harness.

## Steps to Reproduce

1. Open services/service-com-amazonaws-eksauth-eksauthfrontend/src/state/role_session.rs:331-338 and read the private `assumed_role_user_arn` format string.
2. Open services/common/src/iam_role.rs:152-189 and read `assumed_role_session_arn`, the workspace's one writing of the same ARN form, whose doc lists the private copies that are to be migrated onto it.
3. Confirm this crate already depends on that module: services/service-com-amazonaws-eksauth-eksauthfrontend/src/service/identity_authorization.rs:448 calls `::service_common::iam_role::assumed_role_session_role_name`.
4. Confirm equivalence: role_session.rs:387-396 derives partition/account/name from `::service_common::arn::parse` of the same role ARN that the helper parses, and tests/all/assumed_role_user_is_the_session_identity.rs:56-68 builds its expectation by the identical derivation.
5. Note that the shaping is therefore implemented twice for the same identity, so the two copies can drift while every existing test keeps passing.
