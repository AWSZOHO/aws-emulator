// SPDX-License-Identifier: CC0-1.0

//! What a stored RESOURCE POLICY of this service naming an IAM entity of this account READS
//! BACK AS — and is DECIDED as — once that entity is no longer the one the grant was written
//! for.
//!
//! "If you delete the principal entity, the principal ID in the policy is no longer valid"
//! (IAM User Guide, *Principals*). A resource-based policy does not hold an identity principal
//! as the text the caller submitted: the save RESOLVES the ARN to the identity's own unique id
//! (a role's `RoleId`, a user's `UserId`) and the grant is held against THAT entity, so what a
//! later read reports follows the entity rather than the name —
//!
//! * while the account still holds the very entity the grant was saved for, the value is the
//!   ARN, which is what a client that put the document reads back;
//! * once it does not — the entity was deleted, or an entity created at that ARN again is a
//!   DIFFERENT one, since "IAM doesn't reuse" a unique id and a role created again under the
//!   same name carries a new `RoleId` — the value is the unique id the grant is held against,
//!   which names an entity that is gone and nothing else. A client reading the document can
//!   then see the statement addresses nobody, and no caller is admitted by it: that is what
//!   stops a deleted principal's permissions from being inherited by a same-named successor.
//!
//! WHICH entity a grant was saved for is this service's own record ([`bound_policy_principals`],
//! stored beside the document as [`super::RestApiEntry::policy_principal_ids`] and captured
//! into the deployment that snapshots it), and WHICH entity the account holds now is the
//! identity service's ([`iam_store`]). The stored document is left exactly as the caller wrote
//! it — a put followed by a read returns the caller's own bytes while the entity is held — and
//! the rendering is applied where the document is USED.
//!
//! Both uses go through it, because they are one document:
//!
//! * the `policy` member a read of an api REPORTS ([`reported_policy`]), which is that
//!   rendering encoded as the stringified member ([`super::stringified_policy`]);
//! * the DECISION a request is taken against (`crate::service::resource_policy`), so a grant
//!   held against an entity the account no longer holds names that entity's unique id — which
//!   is no spelling of any caller — and therefore admits nobody.
//!
//! A READ of both stores: nothing here writes, so reporting or deciding changes nothing a
//! later caller sees.

use ::std::cell::RefCell;
use ::std::collections::BTreeMap;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ComAmazonawsIamAwsidentitymanagementv20100508State as IamAccount;
use ::service_common::iam_policy_rendering::{rewritten_values, ElementValues};

/// The `Principal`/`NotPrincipal` element whose values name an AWS account or an identity of
/// one, which is the only element an IAM entity ARN stands in: a service principal, a
/// federated provider and a canonical user name no entity this account holds.
const ACCOUNT_PRINCIPAL_ELEMENT: &str = "AWS";

/// The identity each account-principal value of `document` names, bound to the unique id the
/// account holds an entity under at it RIGHT NOW: the binding a save of the document takes.
///
/// A value no entity of this account answers to carries no entry — the wildcard, a bare
/// account id, an account root, a service principal, an identity of another account, and an
/// ARN this account holds nothing at — so a document naming only such principals binds
/// nothing and is read back exactly as it was stored for ever.
#[must_use]
pub fn bound_policy_principals<Eng: Send + Sync + 'static>(
    engine: &Eng,
    document: Option<&str>,
) -> BTreeMap<String, String> {
    let Some(document) = document else {
        return BTreeMap::new();
    };
    let Some(iam) = iam_store::service_state(engine) else {
        return BTreeMap::new();
    };
    let held = iam.lock();
    let bound = RefCell::new(BTreeMap::new());
    // The one walk of a document's principal values this tree has, asked to rewrite nothing:
    // every value it offers is a value of the element, wherever the document carries it, which
    // is exactly the set a save binds.
    let _unchanged = rewritten_values(
        document,
        &ElementValues {
            element: ACCOUNT_PRINCIPAL_ELEMENT,
            written_as: &|value| {
                if let Some(unique_id) = unique_id_at(&held, value) {
                    bound.borrow_mut().insert(value.to_string(), unique_id);
                }
                None
            },
        },
    );
    bound.into_inner()
}

/// `document` as a USE of it reads it: every account-principal value whose grant is held
/// against an entity the account no longer holds written as that entity's unique id (see the
/// [module docs](self)), and every other byte exactly as it was stored.
///
/// `bound` is the binding the save of this document took ([`bound_policy_principals`]). A
/// document that bound nothing is handed back untouched, so a policy naming only live
/// principals costs no walk at all.
#[must_use]
pub fn policy_as_read_back<Eng: Send + Sync + 'static>(
    engine: &Eng,
    document: &str,
    bound: &BTreeMap<String, String>,
) -> String {
    if bound.is_empty() {
        return document.to_string();
    }
    let Some(iam) = iam_store::service_state(engine) else {
        return document.to_string();
    };
    let held = iam.lock();
    rewritten_values(
        document,
        &ElementValues {
            element: ACCOUNT_PRINCIPAL_ELEMENT,
            // The grant is held against the entity the ARN named when it was saved: while the
            // account still holds that entity there the value stands, and otherwise it is the
            // unique id. The rendering is a fixed point, since no unique id is a value the
            // binding is keyed by.
            written_as: &|value| {
                let unique_id = bound.get(value)?;
                (unique_id_at(&held, value).as_deref() != Some(unique_id.as_str()))
                    .then(|| unique_id.clone())
            },
        },
    )
}

/// The `policy` member a read of an api carrying `stored` REPORTS: the document as a use of it
/// reads it ([`policy_as_read_back`]), encoded as the stringified member every reader of a
/// `RestApi` reports it in ([`super::stringified_policy`]).
///
/// `None` for an api carrying no document, which reports no member.
#[must_use]
pub fn reported_policy<Eng: Send + Sync + 'static>(
    engine: &Eng,
    stored: Option<&str>,
    bound: &BTreeMap<String, String>,
) -> Option<String> {
    stored
        .map(|document| super::stringified_policy(&policy_as_read_back(engine, document, bound)))
}

/// The unique id the account holds an entity under at `arn` — a role's `RoleId`, a user's
/// `UserId` — or `None` for an ARN it holds no entity at.
///
/// Read off the identity store's own records, the way every other reader in this crate
/// resolves an entity of this account by its ARN (`crate::state::log_delivery_role`): the ARN
/// a role or user is HELD under carries its path, so a value naming the same name under
/// another path answers nothing.
fn unique_id_at(held: &IamAccount, arn: &str) -> Option<String> {
    held.roles
        .values()
        .find(|role| role.arn == arn)
        .map(|role| role.role_id.clone())
        .or_else(|| {
            held.users
                .values()
                .find(|user| user.arn == arn)
                .map(|user| user.user_id.clone())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The account every ARN below names, which is the account this emulator serves.
    fn account() -> String {
        ::engine::emulator_account_id().to_string()
    }

    /// A resource policy granting the invoke to `principal`, as a caller writes one.
    fn granting(principal: &str) -> String {
        format!(
            "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
             \"Principal\":{{\"AWS\":\"{principal}\"}},\"Action\":\"execute-api:Invoke\",\
             \"Resource\":\"*\"}}]}}"
        )
    }

    /// The ARN of a role of this account, under the default path.
    fn role_arn(name: &str) -> String {
        format!("arn:aws:iam::{}:role/{name}", account())
    }

    /// The ARN of a user of this account, under the default path.
    fn user_arn(name: &str) -> String {
        format!("arn:aws:iam::{}:user/{name}", account())
    }

    /// Hold a role named `name` under `unique_id` in the identity store of `engine`, as
    /// `iam:CreateRole` records one.
    fn given_role(engine: &::engine::InMemoryEngine, name: &str, unique_id: &str) {
        use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role;
        let iam = iam_store::service_state(engine).expect("the IAM store");
        iam.lock().roles.insert(
            iam_store::name_key(name),
            Role {
                path: "/".to_string(),
                role_name: name.to_string(),
                role_id: unique_id.to_string(),
                arn: role_arn(name),
                create_date: ::aws_smithy_types::DateTime::from_secs(0),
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
    }

    /// Hold a user named `name` under `unique_id`, as `iam:CreateUser` records one.
    fn given_user(engine: &::engine::InMemoryEngine, name: &str, unique_id: &str) {
        use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::User;
        let iam = iam_store::service_state(engine).expect("the IAM store");
        iam.lock().users.insert(
            iam_store::name_key(name),
            User {
                path: "/".to_string(),
                user_name: name.to_string(),
                user_id: unique_id.to_string(),
                arn: user_arn(name),
                create_date: ::aws_smithy_types::DateTime::from_secs(0),
                password_last_used: None,
                permissions_boundary: None,
                tags: None,
            },
        );
    }

    /// Take the role `name` out of the identity store, as `iam:DeleteRole` does.
    fn role_deleted(engine: &::engine::InMemoryEngine, name: &str) {
        let iam = iam_store::service_state(engine).expect("the IAM store");
        iam.lock().roles.remove(&iam_store::name_key(name));
    }

    /// RULE: a save binds the identity ARNs the document names to the entities the account
    /// holds at them, and nothing else.
    #[test]
    fn a_save_binds_the_identities_the_document_names() {
        let engine = ::engine::InMemoryEngine::new();
        given_role(&engine, "deployer", "AROAEXAMPLEROLEID001");
        given_user(&engine, "analyst", "AIDAEXAMPLEUSERID001");

        // Rows differ along the FORM the principal is written in: the two IAM entity ARNs of
        // this account, an entity ARN it holds nothing at, the same role name under another
        // path, the account's own root, a bare account id, the wildcard, a service principal
        // and an entity of another account.
        let rows: Vec<(&str, String, Option<&str>)> = vec![
            (
                "a role of this account",
                role_arn("deployer"),
                Some("AROAEXAMPLEROLEID001"),
            ),
            (
                "a user of this account",
                user_arn("analyst"),
                Some("AIDAEXAMPLEUSERID001"),
            ),
            ("an ARN nothing is held at", role_arn("absent"), None),
            (
                "the role's name under another path",
                format!("arn:aws:iam::{}:role/team/deployer", account()),
                None,
            ),
            (
                "the account's own root",
                format!("arn:aws:iam::{}:root", account()),
                None,
            ),
            ("a bare account id", account(), None),
            ("the wildcard", "*".to_string(), None),
            (
                "a service principal",
                "apigateway.amazonaws.com".to_string(),
                None,
            ),
            (
                "a role of another account",
                "arn:aws:iam::111122223333:role/deployer".to_string(),
                None,
            ),
        ];
        for (case, written, expected) in &rows {
            let bound = bound_policy_principals(&engine, Some(&granting(written)));
            let held = bound.get(written).map(String::as_str);
            assert_eq!(
                held, *expected,
                "case {case:?}: expected {expected:?} bound for {written:?}, got {held:?}"
            );
            assert_eq!(
                bound.len(),
                usize::from(expected.is_some()),
                "case {case:?}: expected only the identities the document names to be bound, \
                 got {bound:?}"
            );
        }

        // A document naming SEVERAL principals binds each of them, wherever the element
        // carries them — alone or in a list.
        let several = format!(
            "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
             \"Principal\":{{\"AWS\":[\"{role}\",\"{user}\",\"*\"]}},\
             \"Action\":\"execute-api:Invoke\",\"Resource\":\"*\"}}]}}",
            role = role_arn("deployer"),
            user = user_arn("analyst"),
        );
        let bound = bound_policy_principals(&engine, Some(&several));
        assert_eq!(
            bound,
            BTreeMap::from([
                (role_arn("deployer"), "AROAEXAMPLEROLEID001".to_string()),
                (user_arn("analyst"), "AIDAEXAMPLEUSERID001".to_string()),
            ]),
            "case \"a list of principals\": got {bound:?}"
        );
        assert!(
            bound_policy_principals(&engine, None).is_empty(),
            "case \"no document at all\": expected nothing bound"
        );
    }

    /// RULE: a grant reads back as the ARN while the account holds the entity it was saved
    /// for, and as that entity's unique id once it does not — including where an entity
    /// created again at the ARN is a different one.
    #[test]
    fn a_grant_reads_back_as_the_unique_id_once_its_entity_is_gone() {
        let engine = ::engine::InMemoryEngine::new();
        let first = "AROAEXAMPLEROLEID001";
        given_role(&engine, "deployer", first);
        let document = granting(&role_arn("deployer"));
        let bound = bound_policy_principals(&engine, Some(&document));

        // (case, what the account holds at the ARN now, what the grant reads back as)
        let rows: Vec<(&str, Option<&str>, String)> = vec![
            (
                "the entity the grant was saved for",
                Some(first),
                granting(&role_arn("deployer")),
            ),
            ("no entity at all", None, granting(first)),
            (
                "an entity created again under the same name",
                Some("AROAEXAMPLEROLEID002"),
                granting(first),
            ),
        ];
        for (case, holds, expected) in &rows {
            role_deleted(&engine, "deployer");
            if let Some(unique_id) = holds {
                given_role(&engine, "deployer", unique_id);
            }
            let read_back = policy_as_read_back(&engine, &document, &bound);
            assert_eq!(
                &read_back, expected,
                "case {case:?}: expected {expected:?}, got {read_back:?}"
            );
            // The rendering is a FIXED POINT: reading back what was read back changes nothing,
            // so a caller that puts the document it read sees the same value again.
            let again = policy_as_read_back(&engine, &read_back, &bound);
            assert_eq!(
                again, read_back,
                "case {case:?}: expected the rendering to be a fixed point, got {again:?}"
            );
        }

        // A document that bound nothing is read back exactly as it was stored, whatever the
        // account holds.
        let wildcard = granting("*");
        let unbound = bound_policy_principals(&engine, Some(&wildcard));
        let read_back = policy_as_read_back(&engine, &wildcard, &unbound);
        assert_eq!(
            read_back, wildcard,
            "case \"a document binding nothing\": got {read_back:?}"
        );
    }

    /// RULE: the reported member is that rendering encoded as a JSON string, and an api
    /// carrying no document reports no member at all.
    #[test]
    fn the_reported_member_carries_the_rendering_as_a_stringified_document() {
        let engine = ::engine::InMemoryEngine::new();
        let unique_id = "AROAEXAMPLEROLEID003";
        given_role(&engine, "deployer", unique_id);
        let document = granting(&role_arn("deployer"));
        let bound = bound_policy_principals(&engine, Some(&document));
        role_deleted(&engine, "deployer");

        let reported = reported_policy(&engine, Some(&document), &bound)
            .unwrap_or_else(|| panic!("an api carrying a document reports the member"));
        let decoded: String = ::serde_json::from_str(&format!("\"{reported}\""))
            .unwrap_or_else(|error| panic!("the member decodes as a JSON string: {error}"));
        assert_eq!(
            decoded,
            granting(unique_id),
            "case \"a deleted role's grant\": expected the unique id in the reported document, \
             got {decoded:?}"
        );
        assert_eq!(
            reported_policy(&engine, None, &bound),
            None,
            "case \"an api carrying no document\": expected no member"
        );
    }
}
