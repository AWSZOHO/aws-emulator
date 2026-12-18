// SPDX-License-Identifier: CC0-1.0

//! Where the AUTHORIZATION DETAIL of a refusal this service decided is filed, and the clause
//! that points a refused caller at it.
//!
//! An assume this service refuses on the policies in force is a DECISION — taken on the
//! documents in force on the caller and on the trust policy of the role it addressed
//! ([`crate::state::not_authorized_message`] states it) — and the refusal says it a second
//! time, in the pointer at the record of that decision: the console address it can be read
//! at, and the API to read it from, naming the authorization id it is filed under.
//! "Supported services include an authorization ID in the access denied error message. Pass
//! that ID to this operation to retrieve the details" (`GetRequestAuthorizationDetails`), so
//! the id is how a caller, or a support tool acting for it, gets from a refusal to WHICH
//! document withheld the call — which the sentence, naming only the principal, the action and
//! the role, leaves to be found out.
//!
//! Nothing of that record or of that clause is this service's own:
//!
//! * the record is filed through the IAM service's own seam
//!   (`state::authorization::details::record_denial`), into the store the service that SERVES
//!   `GetRequestAuthorizationDetails` owns — so the id this service hands out resolves
//!   through the operation the message names, and no second copy of the record exists;
//! * the clause is the tree's ONE wording of such a pointer
//!   ([`::service_common::iam_authorization::authorization_details_pointer`]), so this
//!   service's refusal reads exactly as the identity service's own does.
//!
//! What this service decides is the CONSOLE the clause names: STS answers on a regional
//! endpoint, so a call to it is decided in the Region it was signed for and the detail of that
//! decision is shown by that Region's console ([`console_region`]).
//!
//! An engine this emulator's IAM records cannot be reached through — one with no IAM mounted,
//! which holds no role to assume at all — files nothing, and such a refusal hands out no id
//! either: the id is the only way to reach a record, so a message naming one where no store was
//! reached would point at nothing. Where IAM IS mounted the record goes wherever that service's
//! own refusals file theirs, which is the store that service holds the handle to, and a
//! topology where that handle was never attached drops this record exactly as it drops IAM's
//! own ([`iam_store::authorization::details`] states what the write does).

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;

/// The Region the console address names when a request states none this service can read:
/// the Region STS's global endpoint answers in.
const DEFAULT_CONSOLE_REGION: &str = "us-east-1";

/// The Region whose console shows the detail of a decision taken on `parts`: the Region the
/// request was signed for, read out of its SigV4 credential scope, and
/// [`DEFAULT_CONSOLE_REGION`] for a request that states none.
///
/// Read from the signature rather than from anything the request body says, the same reading
/// this service takes of the Region a call is recorded in.
#[must_use]
pub fn console_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map(|scope| scope.region)
        .unwrap_or_else(|| DEFAULT_CONSOLE_REGION.to_string())
}

/// What this service decided about the assume it is refusing, as the record of that decision
/// is built from it.
///
/// Every member is a fact of the request and of the documents the decision was made from, so
/// the record filed from it is the record the identity service files for its own refusals.
#[derive(Debug)]
pub struct DeniedAssume<'a> {
    /// The ARN of the principal the request speaks for, as the refusal names it.
    pub principal: &'a str,
    /// The IAM identity whose identity-based documents were read: the ROLE behind a session,
    /// the user behind a long-term key (`crate::state::Caller::identity_policies_arn`).
    pub identity: &'a str,
    /// The IAM action the call was decided on — the assume, the session tagging or the
    /// source-identity set.
    pub action: &'a str,
    /// The ARN the decision was made against: the role the request asked to assume.
    pub resource: &'a str,
    /// The condition context the decision was made in, as this service assembled it.
    pub context: &'a [(String, String)],
    /// Whether a statement about the request explicitly denied it, as against nothing
    /// admitting it.
    pub explicit_deny: bool,
    /// How many session policy documents scoped the credential the request was signed with.
    pub session_policies: usize,
}

/// File the detail of `denied` and answer the clause the refusal closes with, or `None` where
/// this emulator's IAM records cannot be reached at all, which is where nothing can be filed
/// (see the module docs).
///
/// `console_region` is the Region whose console shows the detail ([`console_region`]).
#[must_use]
pub fn pointer_at_the_detail(
    iam: Option<&::engine::ServiceState<crate::state::IamState>>,
    console_region: &str,
    denied: &DeniedAssume<'_>,
) -> Option<String> {
    let authorization_id = {
        let store = iam?.lock();
        iam_store::authorization::details::record_denial(
            &store,
            &iam_store::authorization::details::DecidedRequest {
                principal: denied.principal,
                identity: denied.identity,
                action: denied.action,
                resource: denied.resource,
                context: denied.context,
                explicit_deny: denied.explicit_deny,
                // A trust-policy decision reads no permissions boundary: the ceiling on an
                // identity caps what its own documents grant, and what admits an assume is
                // the TARGET role's trust policy.
                boundary: None,
                session_policies: denied.session_policies,
            },
        )
    };
    Some(
        ::service_common::iam_authorization::authorization_details_pointer(
            console_region,
            &authorization_id,
        ),
    )
}
