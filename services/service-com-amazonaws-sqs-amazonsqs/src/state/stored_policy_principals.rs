// SPDX-License-Identifier: CC0-1.0

//! What a stored queue `Policy` naming an IAM entity of this account READS BACK AS once that
//! entity is no longer held at the ARN the statement was written with.
//!
//! "If you delete the principal entity, the principal ID in the policy is no longer valid"
//! (IAM User Guide, *Principals*): a resource-based policy holds an identity principal by the
//! identity's own unique id rather than by the text the caller submitted, so the value a read
//! of the policy reports FOLLOWS the entity —
//!
//! * while the account holds no entity at that ARN, the value is that entity's own unique id
//!   (a user's `UserId`, a role's `RoleId`), which names the entity that is gone and nothing
//!   else, so a client reading the document can see the statement addresses nobody;
//! * once the account holds an entity at that ARN again, the value is the ARN once more.
//!
//! WHO knows that is the identity service: it records the unique id it held a deleted entity
//! under, and forgets it when an entity is created at that ARN again
//! (`iam_store::ComAmazonawsIamAwsidentitymanagementv20100508State::deleted_entity_unique_ids`,
//! which is also what rewrites the trust policies IAM itself holds). This service is the
//! READER of that record for the documents IT holds: the stored text is left exactly as the
//! caller wrote it — a put followed by a read still returns the caller's own bytes while
//! every principal it names is held — and the rendering is applied when the attribute is
//! REPORTED, which is why an entity created again at the ARN makes the read report the ARN
//! again without the stored document having been edited.
//!
//! A READ of both stores: nothing here writes, so reporting a queue changes nothing a later
//! caller sees.

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_common::iam_policy_rendering::{rewritten_values, ElementValues};

/// The `Principal`/`NotPrincipal` element whose values name an AWS account or an identity of
/// one, which is the only element an IAM entity ARN stands in: a service principal, a
/// federated provider and a canonical user name no entity this account holds.
const ACCOUNT_PRINCIPAL_ELEMENT: &str = "AWS";

/// `document` as a read of it REPORTS it: every account-principal value naming an ARN the
/// account holds no IAM entity at written as the unique id that entity was held under (see
/// the [module docs](self)), and every other byte exactly as it was stored.
///
/// The document is handed back unchanged where there is nothing to rewrite — no identity
/// store to read, or an account that has deleted no entity — so a queue whose policy names
/// only live principals costs one map lookup and no walk at all.
#[must_use]
pub fn policy_as_read_back<Eng: Send + Sync + 'static>(engine: &Eng, document: &str) -> String {
    let Some(iam) = iam_store::service_state(engine) else {
        return document.to_string();
    };
    let held = iam.lock();
    if held.deleted_entity_unique_ids.is_empty() {
        return document.to_string();
    }
    rewritten_values(
        document,
        &ElementValues {
            element: ACCOUNT_PRINCIPAL_ELEMENT,
            // A value the account remembers a deleted entity for is written as that
            // entity's unique id; every other value — a live ARN, an account root, the
            // wildcard, another account's identity — is left as it stands, which also makes
            // the rendering a fixed point, since no unique id is an ARN the map is keyed by.
            written_as: &|value| held.deleted_entity_unique_ids.get(value).cloned(),
        },
    )
}
