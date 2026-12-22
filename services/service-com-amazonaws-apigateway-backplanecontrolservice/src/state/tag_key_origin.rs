// SPDX-License-Identifier: CC0-1.0

//! Who is naming the tag keys one request carries.
//!
//! The namespace [`super::RESERVED_TAG_KEY_PREFIX`] names belongs to AWS: a caller may not
//! write a tag whose key sits in it, which is what the `tags` member's own documentation
//! states ("The tag key can be up to 128 characters and must not start with aws:") and what
//! this service answers [`super::reserved_tag_key_prefix`] for. But the tags in that namespace
//! EXIST on resources of this service — AWS's own services write them, through no public API
//! at all, which is how an api, a stage, a key, a plan or a client certificate a
//! CloudFormation stack provisioned carries the records that service keeps about every
//! resource it manages. So the reservation is a rule about WHO states the key, not about the
//! key alone, and the one thing a tag write needs to know beside the tags themselves is which
//! of the two it is.
//!
//! In this emulator one service reaches another ONLY through the in-process callback
//! ([`::smithy_server_runtime::OperationContext::callback`]), so that callback is the inside
//! path, and the signal is the [`::smithy_server_runtime::CallbackRecursionDepth`] request
//! EXTENSION the framework's callback transport stamps on every in-process call. An extension
//! never travels over the wire: nothing a client can send — on any socket, signed with any
//! credential — sets it, so a client's reserved key is refused whatever it carries. It is the
//! same framework signal other service crates read to tell an in-process call from a client's
//! request, so nothing about the transport is reconstructed here.
//!
//! The allowance is on the PATH and not on which key is named: this service cannot tell which
//! service is calling, so a service that takes tags from its own caller and forwards them has
//! to drop the reserved ones itself.

/// Which path a tag write arrived on, which is what decides whether a key in the reserved
/// namespace may be written ([`reserved_key_refused`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagKeyOrigin {
    /// A request a CLIENT made, arriving from a socket. A key in the reserved namespace is
    /// AWS's own, so such a request may neither set nor remove one.
    Caller,
    /// A request another emulated service made in-process, while provisioning or managing a
    /// resource of its own — the path the tags AWS sets from inside itself arrive on, which no
    /// client's request can be. A key in the reserved namespace travels on it.
    Service,
}

/// Where the tag keys this request names came from: see this module's own documentation for
/// why the extension is the signal and why a client cannot forge it.
#[must_use]
pub fn tag_key_origin(ctx: &::smithy_server_runtime::OperationContext<'_>) -> TagKeyOrigin {
    match ctx
        .parts()
        .extensions
        .get::<::smithy_server_runtime::CallbackRecursionDepth>()
    {
        Some(_) => TagKeyOrigin::Service,
        None => TagKeyOrigin::Caller,
    }
}

/// Whether `key` lies in the reserved namespace — the prefix matched case-insensitively, since
/// the namespace is AWS's however a request spells it.
#[must_use]
pub fn is_reserved_tag_key(key: &str) -> bool {
    key.to_ascii_lowercase()
        .starts_with(super::RESERVED_TAG_KEY_PREFIX)
}

/// The first key of `keys` a request from `origin` may not name, or `None` when every key is
/// one the request may write.
///
/// The ONE reading of the reserved-namespace rule for every tag-writing path of this service —
/// the `tags` map a create carries, `TagResource`, and the keys `UntagResource` removes — so no
/// two of them come to read it differently. The namespace is AWS's whichever way a caller
/// reaches for a key in it, so a request asking for one to be REMOVED is refused exactly as one
/// asking for it to be set is.
pub fn reserved_key_refused<'a, I>(keys: I, origin: TagKeyOrigin) -> Option<&'a str>
where
    I: IntoIterator<Item = &'a str>,
{
    if origin == TagKeyOrigin::Service {
        return None;
    }
    keys.into_iter().find(|key| is_reserved_tag_key(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a key in the reserved namespace is refused to a CALLER whatever case it spells the
    /// prefix in, and travels on the in-process provisioning path; a key that merely CONTAINS
    /// the prefix is nobody's reserved key.
    ///
    /// The rows span the case of the prefix, the key the prefix opens, a key carrying the
    /// prefix elsewhere and a key with none of it.
    #[test]
    fn the_reserved_namespace_is_refused_to_a_caller_and_travels_on_the_service_path() {
        // (case, the key, whether it is in the reserved namespace)
        let rows: &[(&str, &str, bool)] = &[
            ("a lower-case prefix", "aws:cloudformation:stack-name", true),
            ("an upper-case prefix", "AWS:CloudFormation:StackId", true),
            ("a mixed-case prefix", "Aws:cloudformation:logical-id", true),
            ("the prefix alone", "aws:", true),
            ("the prefix elsewhere in the key", "team:aws:owned", false),
            ("a key of the caller's own", "team", false),
        ];
        for (case, key, reserved) in rows {
            assert_eq!(
                is_reserved_tag_key(key),
                *reserved,
                "case {case:?}: expected the key to be reserved: {reserved}, got {key:?}"
            );
            let refused = reserved_key_refused([*key], TagKeyOrigin::Caller);
            assert_eq!(
                refused.is_some(),
                *reserved,
                "case {case:?}: expected a caller's key to be refused: {reserved}, got \
                 {refused:?}"
            );
            let on_the_service_path = reserved_key_refused([*key], TagKeyOrigin::Service);
            assert!(
                on_the_service_path.is_none(),
                "case {case:?}: expected the in-process path to admit the key, got \
                 {on_the_service_path:?}"
            );
        }
    }

    /// RULE: a request mixing a reserved key with keys of the caller's own is refused naming
    /// the reserved one, whichever position it holds.
    #[test]
    fn a_request_mixing_a_reserved_key_with_its_own_is_refused_by_that_key() {
        let rows: &[(&str, &[&str], Option<&str>)] = &[
            ("the reserved key first", &["aws:cloudformation:stack-id", "team"], Some("aws:cloudformation:stack-id")),
            ("the reserved key last", &["team", "aws:cloudformation:stack-id"], Some("aws:cloudformation:stack-id")),
            ("no reserved key at all", &["team", "estate"], None),
            ("no key at all", &[], None),
        ];
        for (case, keys, expected) in rows {
            let refused = reserved_key_refused(keys.iter().copied(), TagKeyOrigin::Caller);
            assert_eq!(
                refused, *expected,
                "case {case:?}: expected {expected:?}, got {refused:?}"
            );
        }
    }
}
