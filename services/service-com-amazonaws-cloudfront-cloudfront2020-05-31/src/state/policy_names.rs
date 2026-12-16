// SPDX-License-Identifier: CC0-1.0

//! The NAME a CloudFront policy is identified by, and the character set one is written in.
//!
//! The three policy kinds a cache behaviour attaches — a cache policy, an origin request policy
//! and a response headers policy — each carry a `Name` their configuration identifies them by
//! ("A unique name to identify the cache policy", "A unique name to identify the origin request
//! policy", "A name to identify the response headers policy … unique for response headers
//! policies in this Amazon Web Services account"). CloudFront writes such a name in ASCII
//! letters, digits, dashes and underscores and refuses one carrying anything else, naming the
//! parameter it arrived in.
//!
//! The name is a property of the CONFIGURATION, so the character set is judged here, once, for
//! every payload that states one — the call that creates a policy and the call that replaces
//! one's configuration alike — and a name outside it is refused before anything is minted or
//! written, so a refused request leaves the stored policy, its name, its version token and its
//! last-modified instant exactly as they were.

/// Whether `name` is a name a CloudFront policy can be identified by: a name built from the
/// characters the service admits in one — ASCII letters, digits, `-` and `_`.
///
/// None of the three policy configurations' `Name` members carries a `@pattern` in the model, so
/// the alphabet is not enforced before a handler runs. Recorded behaviour on both sides of it:
/// CloudFront refuses a name carrying a character outside the alphabet
/// ([`policy_name_illegal_characters`]), and every policy name the service itself publishes —
/// each entry of [`super::MANAGED_CACHE_POLICIES`],
/// [`super::MANAGED_ORIGIN_REQUEST_POLICIES`] and
/// [`super::MANAGED_RESPONSE_HEADERS_POLICIES`] — is written from exactly those characters. It
/// is the SAME alphabet this service's other admitted names are held to
/// ([`super::is_key_group_name`]), which those refuse in their own recorded words rather than
/// these.
///
/// The rule is about the CHARACTERS a name carries, so the empty name is not refused here, for
/// the reason [`super::is_key_group_name`] does not refuse it either: the member is `@required`,
/// which is what refuses a name that is absent, and a name no policy is identified by is left to
/// the uniqueness rule the policy holding it then owns.
pub fn is_policy_name(name: &str) -> bool {
    name.bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// The name the WIRE reports the offending member under when a policy name carries a character
/// CloudFront does not admit: the member's own name, as the payload spells it.
pub const POLICY_NAME_PARAMETER: &str = "Name";

/// The sentence a policy write naming a name outside [`is_policy_name`] is refused with.
///
/// Fixed text naming the PARAMETER the value arrived in and nothing of the value itself, so the
/// refusal reads the same for every such name, and it states the admitted character set rather
/// than the character that was rejected.
pub const POLICY_NAME_ILLEGAL_CHARACTERS_MESSAGE: &str = "The parameter Name contains characters \
                                                          other than alphanumericals, dashes, \
                                                          and underscores.";

/// The modelled `InvalidArgument` (HTTP 400) for a policy name carrying a character CloudFront
/// does not admit in one ([`is_policy_name`]).
pub fn policy_name_illegal_characters() -> crate::ops::types::InvalidArgument {
    crate::ops::types::InvalidArgument {
        message: Some(POLICY_NAME_ILLEGAL_CHARACTERS_MESSAGE.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The alphabet a policy name is written in, and the refusal of everything outside it.
    ///
    /// The rows span what the rule generalises over: the admitted classes (letters of both
    /// cases, digits, dash, underscore, and the empty name the member's `@required` owns), and
    /// characters outside it taken one class at a time — whitespace, punctuation, ASCII symbols,
    /// and non-ASCII letters — at the start, in the middle and at the end of a name.
    #[test]
    fn a_policy_name_is_alphanumerics_dashes_and_underscores() {
        let admitted = [
            ("the empty name", ""),
            ("lowercase letters", "policy"),
            ("uppercase letters", "POLICY"),
            ("mixed case", "MyPolicy"),
            ("digits alone", "2020"),
            ("a dash", "my-policy"),
            ("an underscore", "my_policy"),
            ("dashes and underscores together", "a-b_c-1_2"),
            ("a dash first and last", "-policy-"),
            ("every admitted class at once", "Ab9-_"),
            ("a published policy name", "Managed-AllViewerExceptHostHeader"),
        ];
        for (case, name) in admitted {
            assert!(
                is_policy_name(name),
                "case {case:?}: expected {name:?} to be an admitted policy name, got refused"
            );
        }

        let refused = [
            ("a space in the middle", "my policy"),
            ("a trailing exclamation mark", "policy!"),
            ("a leading dot", ".policy"),
            ("a dot in the middle", "my.policy"),
            ("a slash", "my/policy"),
            ("a colon", "my:policy"),
            ("a plus sign", "my+policy"),
            ("an at sign", "my@policy"),
            ("a tab", "my\tpolicy"),
            ("a non-ASCII letter", "política"),
            ("an XML metacharacter", "my<policy>"),
            ("an ampersand", "a&b"),
            ("a name that is whitespace alone", " "),
        ];
        for (case, name) in refused {
            assert!(
                !is_policy_name(name),
                "case {case:?}: expected {name:?} to be refused as a policy name, got admitted"
            );
        }
    }

    /// The refusal names the parameter and carries nothing of the value, so every name outside
    /// the alphabet is refused in the same words.
    #[test]
    fn the_refusal_names_the_parameter_and_nothing_of_the_value() {
        let error = policy_name_illegal_characters();
        let message = error.message.clone().unwrap_or_default();
        assert_eq!(
            message, POLICY_NAME_ILLEGAL_CHARACTERS_MESSAGE,
            "expected the modelled sentence, got {message:?}"
        );
        assert!(
            message.contains(POLICY_NAME_PARAMETER),
            "expected the sentence to name the parameter {POLICY_NAME_PARAMETER:?}, got \
             {message:?}"
        );
        for name in ["my policy", "policy!", "política"] {
            assert!(
                !message.contains(name),
                "expected the sentence to carry nothing of the submitted name {name:?}, got \
                 {message:?}"
            );
        }
    }

    /// Every policy name the service itself publishes is written in the admitted alphabet —
    /// which is where the alphabet is read from, so a published catalogue entry can never be a
    /// name a create or an update of the same policy kind would refuse.
    #[test]
    fn every_published_policy_name_is_admitted() {
        for policy in crate::state::MANAGED_CACHE_POLICIES {
            assert!(
                is_policy_name(policy.name),
                "case published cache policy {:?}: expected an admitted name",
                policy.name
            );
        }
        for policy in crate::state::MANAGED_ORIGIN_REQUEST_POLICIES {
            assert!(
                is_policy_name(policy.name),
                "case published origin request policy {:?}: expected an admitted name",
                policy.name
            );
        }
        for policy in crate::state::MANAGED_RESPONSE_HEADERS_POLICIES {
            assert!(
                is_policy_name(policy.name),
                "case published response headers policy {:?}: expected an admitted name",
                policy.name
            );
        }
    }
}
