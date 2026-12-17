// SPDX-License-Identifier: CC0-1.0

//! What a `clientToken` STANDS FOR: the request a writer first served it with.
//!
//! Every writer of this service takes `clientToken`, modelled `@idempotencyToken` — "A
//! unique identifier that you can provide to ensure the idempotency of the request" — and
//! each of those operations is `@idempotent`. A token therefore names ONE request, not a
//! window: the writer records the arguments it served the token with alongside the token
//! itself, and a later call carrying that same token is read against what was served —
//!
//! * the SAME arguments: the very call again (the retry a token exists for), so it is
//!   answered from the record the first call wrote and writes nothing a second time —
//!   whatever status that record has since reached;
//! * OTHER arguments: a token the caller's own retry bookkeeping has reused for a
//!   different request, which AWS refuses with `ConflictException` and
//!   [`INCONSISTENT_ARGUMENTS_MESSAGE`], leaving the record exactly as the first call left
//!   it.
//!
//! The arguments are kept as a FINGERPRINT ([`request_arguments`]) rather than as a copy of
//! the request: comparing requests is all this needs, and a fingerprint of fixed size keeps
//! a record from growing with the body a caller sent. The record lives ON the resource the
//! call acted on, so it is forgotten with that resource and cannot outgrow the resources
//! this store holds — the discipline [`crate::state::RegionalState`]'s token maps follow.
//!
//! The operations wired onto this reading are the create/put/update writers that model
//! `ConflictException`, which is the refusal AWS answers a reused token with:
//! `CreateRuleGroupsNamespace`, `PutRuleGroupsNamespace`, `UpdateLoggingConfiguration`,
//! `UpdateQueryLoggingConfiguration`, `CreateAlertManagerDefinition`,
//! `PutAlertManagerDefinition`, `DeleteAlertManagerDefinition` and `PutAnomalyDetector`.
//! `CreateLoggingConfiguration` and `CreateQueryLoggingConfiguration` model no
//! `ConflictException` at all, so neither has a modelled refusal for a reused token, and
//! each keeps answering a replay from the record it created.

use sha2::Digest;

/// The `message` AWS words a reused idempotency token with — the whole sentence is fixed,
/// and nothing of the request appears in it.
pub const INCONSISTENT_ARGUMENTS_MESSAGE: &str =
    "Arguments on this idempotent request are inconsistent with arguments used in previous \
     request(s).";

/// The call a stored `clientToken` stands for: the token, and a fingerprint of the
/// arguments the call that first carried it was served with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdempotentCall {
    /// The `clientToken` the request carried. Case-sensitive, as the member documents.
    pub token: String,
    /// [`request_arguments`] of that request.
    pub arguments: String,
}

impl IdempotentCall {
    /// The call to record for a request carrying `token` and `arguments` — `None` for a
    /// request that carried no token at all, which stands for no later replay.
    pub fn served(token: Option<&str>, arguments: &str) -> Option<Self> {
        Some(Self {
            token: token?.to_string(),
            arguments: arguments.to_string(),
        })
    }
}

/// What a request carrying a `clientToken` IS, read against the call a record already
/// stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenReplay {
    /// A request this writer has not served under this token: it carries none, or none the
    /// record stands for. It is applied like any other.
    FirstRequest,
    /// The very call again — the same token with the same arguments.
    SameArguments,
    /// The same token carrying a DIFFERENT request.
    OtherArguments,
}

/// Read a request carrying `token` and `arguments` against the call `recorded` stands for.
///
/// A request with no token is never a replay: the member is what makes a call identifiable,
/// so without it there is nothing to recognise and the call is a fresh request.
pub fn token_replay(
    recorded: Option<&IdempotentCall>,
    token: Option<&str>,
    arguments: &str,
) -> TokenReplay {
    let (Some(token), Some(recorded)) = (token, recorded) else {
        return TokenReplay::FirstRequest;
    };
    if recorded.token != token {
        return TokenReplay::FirstRequest;
    }
    if recorded.arguments == arguments {
        TokenReplay::SameArguments
    } else {
        TokenReplay::OtherArguments
    }
}

/// The fingerprint of ONE request's arguments: the operation it was sent to, and the value
/// of each member that decides what the request does, in a fixed order.
///
/// Each part is written with its own length before it, so no two different argument lists
/// render as one string (a name ending where the next part begins cannot imitate another
/// request), and the result is the digest of that rendering — fixed size, whatever the
/// request carried. The operation is part of it because a token is scoped to the request it
/// served: the same string sent to two operations names two requests, and neither may be
/// answered with the other's result.
#[must_use]
pub fn request_arguments(operation: &str, parts: &[&[u8]]) -> String {
    let mut digest = sha2::Sha256::new();
    digest.update((operation.len() as u64).to_be_bytes());
    digest.update(operation.as_bytes());
    for part in parts {
        digest.update((part.len() as u64).to_be_bytes());
        digest.update(part);
    }
    hex::encode(digest.finalize())
}

/// The arguments a `tags` map stands for: its entries in one stable order, each key and
/// each value written with its own length before it.
///
/// A map's iteration order is not part of the request, so one map has to render one way
/// however it was built — otherwise the same call fingerprints differently from one request
/// to the next.
#[must_use]
pub fn tag_arguments(tags: Option<&::std::collections::HashMap<String, String>>) -> Vec<u8> {
    let sorted: ::std::collections::BTreeMap<&str, &str> = tags
        .into_iter()
        .flatten()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    let mut rendered: Vec<u8> = Vec::new();
    for (key, value) in sorted {
        rendered.extend_from_slice(&(key.len() as u64).to_be_bytes());
        rendered.extend_from_slice(key.as_bytes());
        rendered.extend_from_slice(&(value.len() as u64).to_be_bytes());
        rendered.extend_from_slice(value.as_bytes());
    }
    rendered
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a token is read against the arguments it was served with — the same arguments
    /// are the same call, other arguments are a reuse, and a call carrying no token or a
    /// token nothing was served under is a fresh request.
    ///
    /// The rows span what the reading generalises over: the token (present and absent, the
    /// same and a different one), the record (present and absent), and the arguments (the
    /// same and different ones).
    #[test]
    fn a_token_is_read_against_the_arguments_it_was_served_with() {
        let served = request_arguments("PutRuleGroupsNamespace", &[b"ws-1", b"rules", b"groups:"]);
        let other = request_arguments("PutRuleGroupsNamespace", &[b"ws-1", b"rules", b"groups: []"]);
        let recorded = IdempotentCall::served(Some("tok"), &served);
        let rows: &[(&str, Option<&str>, &str, TokenReplay)] = &[
            (
                "the same token with the same arguments",
                Some("tok"),
                &served,
                TokenReplay::SameArguments,
            ),
            (
                "the same token with other arguments",
                Some("tok"),
                &other,
                TokenReplay::OtherArguments,
            ),
            (
                "another token",
                Some("other-tok"),
                &served,
                TokenReplay::FirstRequest,
            ),
            ("no token at all", None, &served, TokenReplay::FirstRequest),
        ];
        for (case, token, arguments, expected) in rows {
            let read = token_replay(recorded.as_ref(), *token, arguments);
            assert_eq!(
                &read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
            let unrecorded = token_replay(None, *token, arguments);
            assert_eq!(
                unrecorded,
                TokenReplay::FirstRequest,
                "case {case:?}: a record standing for no call is no replay, got {unrecorded:?}"
            );
        }
    }

    /// RULE: a fingerprint identifies the request it was taken of — two requests differing
    /// in any argument, in the operation they were sent to, or in where one argument ends
    /// and the next begins, fingerprint differently, and one request fingerprints the same
    /// way every time.
    #[test]
    fn a_fingerprint_identifies_the_request_it_was_taken_of() {
        let base = request_arguments("PutRuleGroupsNamespace", &[b"ws-1", b"rules", b"groups:"]);
        let rows: &[(&str, String)] = &[
            (
                "the same request again",
                request_arguments("PutRuleGroupsNamespace", &[b"ws-1", b"rules", b"groups:"]),
            ),
            (
                "another operation",
                request_arguments("CreateRuleGroupsNamespace", &[b"ws-1", b"rules", b"groups:"]),
            ),
            (
                "another workspace",
                request_arguments("PutRuleGroupsNamespace", &[b"ws-2", b"rules", b"groups:"]),
            ),
            (
                "the same bytes split differently",
                request_arguments("PutRuleGroupsNamespace", &[b"ws-1rules", b"", b"groups:"]),
            ),
            (
                "one argument changed",
                request_arguments("PutRuleGroupsNamespace", &[b"ws-1", b"rules", b"groups: []"]),
            ),
        ];
        for (case, fingerprint) in rows {
            let same = *case == "the same request again";
            assert_eq!(
                &base == fingerprint,
                same,
                "case {case:?}: expected the fingerprints to {} {base}, got {fingerprint}",
                if same { "match" } else { "differ from" }
            );
        }
    }
}
