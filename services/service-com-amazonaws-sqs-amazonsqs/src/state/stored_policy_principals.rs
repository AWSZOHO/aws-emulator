// SPDX-License-Identifier: CC0-1.0

//! WHICH PRINCIPAL a queue's stored `Policy` names, and what a read of it — and a decision taken
//! against it — reports.
//!
//! "When you save a policy that contains a principal, AWS transforms the principal's ARN into
//! the principal's underlying unique ID", and "if you delete the principal entity, the principal
//! ID in the policy is no longer valid" (IAM User Guide, *Principals*). A statement is therefore
//! bound to the ENTITY that stood at the ARN when it was written rather than to the ARN's text,
//! and the whole observable behaviour follows from that one binding:
//!
//! * while the account still holds the very entity the grant was saved for, the value is the ARN,
//!   which is what a client that wrote the document reads back, and the statement names that
//!   entity;
//! * once it does not — the entity was deleted, or an entity created at that ARN again is a
//!   DIFFERENT one, since a role created again under the same name carries a new `RoleId` — the
//!   value is the unique id the grant is held against, which names an entity that is gone and
//!   nothing else. A client reading the document can then see the statement addresses nobody, and
//!   no caller is admitted by it: that is what stops a deleted principal's permissions from being
//!   inherited by a same-named successor.
//!
//! WHICH entity a grant was saved for is this service's own record ([`bound_policy_principals`],
//! stored beside the document as [`super::Queue::policy_principal_ids`]), and WHICH entity the
//! account holds now is the identity service's
//! (`iam_store::ComAmazonawsIamAwsidentitymanagementv20100508State::stored_principal_unique_id`).
//! The stored document is left exactly as the caller wrote it — a put followed by a read returns
//! the caller's own bytes while the entity is held, and every other component that reads the
//! store sees what the caller wrote — and the rendering is applied where the document is USED.
//!
//! Both uses go through it, because they are one document:
//!
//! * the `Policy` attribute a read of a queue REPORTS (`crate::ops::get_queue_attributes`);
//! * the DECISION a request is taken against ([`policy_in_force`], the one value every gate of
//!   this service is handed), so a grant held against an entity the account no longer holds names
//!   that entity's unique id — which is no spelling of any caller — and therefore admits nobody.
//!
//! A READ of both stores: nothing here writes, so reporting or deciding changes nothing a later
//! caller sees.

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
/// A value no entity of this account answers to carries no entry — the wildcard, a bare account
/// id, an account root, a service principal, an identity of another account, and an ARN this
/// account holds nothing at — so a document naming only such principals binds nothing and is read
/// back exactly as it was stored for ever.
#[must_use]
pub fn bound_policy_principals<Eng: Send + Sync + 'static>(
    engine: &Eng,
    document: Option<&str>,
) -> BTreeMap<String, String> {
    let Some(iam) = iam_store::service_state(engine) else {
        return BTreeMap::new();
    };
    let held = iam.lock();
    bound_policy_principals_for(Some(&held), document)
}

/// The same binding for a caller that already holds the account's identity records rather than
/// a handle to the engine they live in — another component of this emulator writing a queue's
/// `Policy` through this store.
///
/// `account` is those records; `None` binds nothing, which is the position a reader that cannot
/// reach them takes and leaves the document reading back exactly as it was written.
#[must_use]
pub fn bound_policy_principals_for(
    account: Option<&IamAccount>,
    document: Option<&str>,
) -> BTreeMap<String, String> {
    let (Some(document), Some(held)) = (document, account) else {
        return BTreeMap::new();
    };
    let bound = RefCell::new(BTreeMap::new());
    // The one walk of a document's principal values this tree has, asked to rewrite nothing:
    // every value it offers is a value of the element, wherever the document carries it, which
    // is exactly the set a save binds.
    let _unchanged = rewritten_values(
        document,
        &ElementValues {
            element: ACCOUNT_PRINCIPAL_ELEMENT,
            written_as: &|value| {
                if let Some(unique_id) = held.stored_principal_unique_id(value) {
                    bound.borrow_mut().insert(value.to_string(), unique_id);
                }
                None
            },
        },
    );
    bound.into_inner()
}

/// `document` as a USE of it reads it: every account-principal value whose grant is held against
/// an entity the account no longer holds written as that entity's unique id (see the
/// [module docs](self)), and every other byte exactly as it was stored.
///
/// `bound` is the binding the save of this document took ([`bound_policy_principals`]). A document
/// that bound nothing is handed back untouched, so a policy naming only live principals costs no
/// walk at all.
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

/// The document a DECISION about `queue` is taken against: its stored `Policy` as a use of it
/// reads it ([`policy_as_read_back`]), or `None` for a queue carrying no document at all.
///
/// The one value every gate of this service is handed, so a grant held against an entity the
/// account no longer holds admits nobody whichever operation asks.
#[must_use]
pub fn policy_in_force<Eng: Send + Sync + 'static>(
    engine: &Eng,
    queue: &super::Queue,
) -> Option<String> {
    queue
        .policy()
        .map(|document| policy_as_read_back(engine, document, &queue.policy_principal_ids))
}

/// The unique id the account holds an entity under at `value` — the reading the identity service,
/// which owns those records, states once
/// ([`IamAccount::stored_principal_unique_id`](iam_store::ComAmazonawsIamAwsidentitymanagementv20100508State::stored_principal_unique_id)).
fn unique_id_at(held: &IamAccount, value: &str) -> Option<String> {
    held.stored_principal_unique_id(value)
}
