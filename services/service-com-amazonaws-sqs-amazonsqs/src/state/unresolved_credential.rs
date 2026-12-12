// SPDX-License-Identifier: CC0-1.0

//! How this endpoint names a credential that resolves to NO principal of this account.
//!
//! One vocabulary for every front-door refusal of that kind, because the names are the
//! PROTOCOL FAMILY's rather than one refusal's: the JSON request form states the class an
//! `awsJson` front door names an unusable credential by, the AWS Query form states the name
//! that family of services knows the same class by, and the sentence is AWS's own fixed
//! wording for a credential that resolves to nothing — stated once for the whole tree
//! (`service_common::authentication_refusal`).
//!
//! Both refusals this endpoint takes ahead of every operation are stated in it: a request
//! addressed to a Region the account has not turned on
//! ([`super::region_opt_in`]) and one presenting a credential the account will not accept
//! ([`crate::service::credential_admission`]). AWS answers both with the class a credential
//! that is not valid where it was presented carries, so they are named alike here rather than
//! each keeping a copy of the same two names.

/// The error class a credential that resolves to no principal is refused with on this
/// endpoint's JSON request form: the class an `awsJson` front door names a credential that is
/// not valid where it was presented by. The status it carries is that class's own — the 403
/// the protocol's refusal envelope answers an unauthenticated request with.
///
/// Not an error any operation's model declares — an unresolvable credential is an account and
/// credential fact rather than a modelled Amazon SQS failure — so it is answered as the wire
/// refusal it is.
pub const UNRESOLVED_CREDENTIAL_CLASS: &str = "UnrecognizedClientException";

/// The name the same class is known by in the AWS Query vocabulary: what the query form's
/// error document states in its `<Code>`, and what the legacy query report of a JSON answer
/// names it by.
pub const UNRESOLVED_CREDENTIAL_QUERY_CODE: &str = "InvalidClientTokenId";

/// The sentence that refusal states: AWS's own fixed wording for a credential that resolves
/// to nothing, which the tree states once
/// (`service_common::authentication_refusal::UNRESOLVED_CREDENTIAL_MESSAGE`).
///
/// Wholly fixed — neither the action, nor the credential, nor anything else of the request is
/// in it — because the layer that states it has not read the request as any operation's
/// input, and a caller presenting a credential this account will not accept learns nothing
/// about the account from it.
pub const UNRESOLVED_CREDENTIAL_MESSAGE: &str =
    ::service_common::authentication_refusal::UNRESOLVED_CREDENTIAL_MESSAGE;
