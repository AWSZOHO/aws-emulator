// SPDX-License-Identifier: CC0-1.0

//! WHICH ENTITY a policy `Principal` naming an identity of this account names, held as that
//! entity's own UNIQUE ID.
//!
//! "When you save a policy that contains a principal, AWS transforms the principal's ARN into
//! the principal's underlying unique ID" (IAM User Guide, *Principals*): a saved statement is
//! bound to the ENTITY that stood at the ARN when it was written, not to the ARN's text. So a
//! service holding such a document asks this account, at the save, which entity a `Principal`
//! value names — a role's `RoleId`, a user's `UserId`, or `<RoleId>:<session name>` for an
//! assumed-role session of a role this account holds, which is the same spelling `aws:userid`
//! carries for such a session — and compares that binding against this same reading later: an
//! ARN the account holds no entity at, or holds a DIFFERENT entity at, no longer names the
//! entity the grant was saved for, and the grant then names that entity's unique id and nobody
//! else.
//!
//! A READ of this account's own records of its entities, so a service holding such a document
//! resolves a principal exactly as the identity service does, and resolving one changes nothing
//! a later caller sees.
//!
//! Two private readings of the ROLE and USER ARN forms predate this one and are NOT migrated
//! onto it here — `unique_id_at` in the Amazon API Gateway crate's `state::stored_policy_principals`
//! and `identity_unique_id` in the Amazon DynamoDB crate's `state::policy_principals`. Each is to
//! be migrated in the change that owns its service, because this reading also binds an
//! assumed-role SESSION ARN, which neither of those binds today: adopting it there changes what
//! those two services' stored policies name, which is their own recorded behaviour to establish.

use super::*;

impl ComAmazonawsIamAwsidentitymanagementv20100508State {
    /// The unique id a stored `Principal` holds the value `value` as, or `None` when the value
    /// names no IAM entity of this account — the wildcard, an account id, an account root, a
    /// service principal, another account's identity, and an ARN this account holds no entity
    /// at.
    ///
    /// A GROUP is never one: "you cannot identify a user group as a principal in a policy", so
    /// a group ARN names no principal to bind.
    ///
    /// The ARN has to be the entity's OWN — the stored record's `arn` — so a name held under
    /// another path binds nothing. A unique id is not an ARN, so asking this of what it
    /// answered answers `None`.
    #[must_use]
    pub fn stored_principal_unique_id(&self, value: &str) -> Option<String> {
        if let Some(entity) = parse_entity_arn(value) {
            let key = name_key(&entity.name);
            return match entity.kind {
                EntityKind::Role => self
                    .roles
                    .get(&key)
                    .filter(|role| role.arn == value)
                    .map(|role| role.role_id.clone()),
                EntityKind::User => self
                    .users
                    .get(&key)
                    .filter(|user| user.arn == value)
                    .map(|user| user.user_id.clone()),
                EntityKind::Group => None,
            };
        }
        // An assumed-role session is named by the role it is a session of, so the id it binds
        // to is that role's with the session's own name after it.
        let role_name = ::service_common::iam_role::assumed_role_session_role_name(value)?;
        let session_name = ::service_common::iam_role::assumed_role_session_name(value)?;
        let role = self.roles.get(&name_key(role_name))?;
        // Only the session ARN the role's own sessions carry binds: a value spelled with
        // another case or another partition names a session of no role this account holds.
        let held = ::service_common::iam_role::assumed_role_session_arn(&role.arn, session_name);
        (held == value).then(|| format!("{}:{session_name}", role.role_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a `Principal` value binds to the unique id of the entity this account holds at that
    /// ARN, and to nothing at all for a value this account is not the authority on or holds no
    /// entity at.
    #[test]
    fn a_principal_binds_to_the_entity_held_at_its_arn() {
        let mut account = ComAmazonawsIamAwsidentitymanagementv20100508State::default();
        let role_name = "Bound";
        let arn = role_arn(DEFAULT_PATH, role_name);
        let role_id = "AROABOUND000000000001";
        account.roles.insert(
            name_key(role_name),
            Role {
                path: DEFAULT_PATH.to_string(),
                role_name: role_name.to_string(),
                role_id: role_id.to_string(),
                arn: arn.clone(),
                create_date: now(),
                assume_role_policy_document: None,
                description: None,
                max_session_duration: None,
                max_signin_session_duration: None,
                permissions_boundary: None,
                tags: None,
                role_last_used: None,
                source_role_template: None,
            },
        );
        // The rows span what the rule generalises over: a role ARN, a session ARN of that role,
        // a session ARN of a role nothing is held at, the same name under another path, and the
        // values this account is not the authority on.
        let session = ::service_common::iam_role::assumed_role_session_arn(&arn, "probe");
        let elsewhere = ::service_common::iam_role::assumed_role_session_arn(
            &role_arn(DEFAULT_PATH, "Absent"),
            "probe",
        );
        let rows: Vec<(&str, String, Option<String>)> = vec![
            ("the role's own ARN", arn.clone(), Some(role_id.to_string())),
            (
                "a session of that role",
                session.clone(),
                Some(format!("{role_id}:probe")),
            ),
            ("a session of a role nothing is held at", elsewhere, None),
            (
                "the same name under another path",
                role_arn("/team/", role_name),
                None,
            ),
            ("an ARN nothing is held at", role_arn(DEFAULT_PATH, "Absent"), None),
            ("the wildcard", "*".to_string(), None),
            ("a bare account id", "000000000000".to_string(), None),
            (
                "a service principal",
                "sqs.amazonaws.com".to_string(),
                None,
            ),
        ];
        for (case, value, expected) in &rows {
            let bound = account.stored_principal_unique_id(value);
            assert_eq!(
                bound.as_deref(),
                expected.as_deref(),
                "case {case:?}: expected the bound id {expected:?} for {value:?}, got {bound:?}"
            );
            // The reading is a fixed point: a unique id names no entity ARN, so asking it of
            // what it answered binds nothing.
            if let Some(bound) = bound {
                let again = account.stored_principal_unique_id(&bound);
                assert_eq!(
                    again, None,
                    "case {case:?}: a unique id must bind nothing, got {again:?}"
                );
            }
        }
        // The entity gone, every value it bound binds nothing — which is what tells a grant
        // saved for it from one saved for whatever stands there now.
        account.roles.remove(&name_key(role_name));
        for value in [arn.as_str(), session.as_str()] {
            let bound = account.stored_principal_unique_id(value);
            assert_eq!(
                bound, None,
                "case {value:?}: an ARN the account holds no entity at binds nothing, got \
                 {bound:?}"
            );
        }
    }
}
