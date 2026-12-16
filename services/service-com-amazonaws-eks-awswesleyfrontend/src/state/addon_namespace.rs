// SPDX-License-Identifier: CC0-1.0

//! The Kubernetes namespace an add-on is installed into: the form the value takes, and
//! the sentence a value that is not one is refused with.
//!
//! RULE: `namespaceConfig.namespace` is "the name of the Kubernetes namespace to install
//! the addon in. Must be a valid RFC 1123 DNS label"
//! (`smithy_query(query="shape",shape="AddonNamespaceConfigRequest")`), so the member is
//! judged against that LABEL form as a whole — its character set, its first and last
//! character, and its length — and every value outside it earns the one sentence this
//! API states for the member. The modelled `@length {min: 1, max: 63}` on the member is
//! one half of that form, which is why a value broken only on its length is refused with
//! this sentence too rather than with the validating walk's constrained-leaf report (see
//! [`crate::service::parameter_contract`]).
//!
//! It is a LABEL, not the lowercase RFC 1123 SUBDOMAIN a Kubernetes object name may be
//! ([`super::is_kubernetes_name`]): a namespace carries no dot and is bounded at 63
//! characters, which is why this form is stated separately from that one.

/// The longest an RFC 1123 DNS label is, and the maximum the model declares for the
/// member that carries one (`AddonNamespaceConfigRequest$namespace` is
/// `@length {min: 1, max: 63}`).
pub const MAX_DNS_LABEL_LEN: usize = 63;

/// The sentence a `namespaceConfig.namespace` that is not an RFC 1123 DNS label is
/// refused with.
///
/// Entirely fixed text: it states the form the member takes, and echoes neither the
/// value the request carried nor which half of that form it broke — a value too long, a
/// value carrying a character no label may carry, and one that does not start or end
/// alphanumeric are the same fault, which is that the value is not a label.
pub const NAMESPACE_NOT_A_DNS_LABEL_MESSAGE: &str =
    "Provided namespace value is not a valid RFC 1123 DNS label";

/// Whether `candidate` is an RFC 1123 DNS label: one to [`MAX_DNS_LABEL_LEN`] characters
/// of lowercase alphanumerics and `-`, starting and ending with an alphanumeric one.
#[must_use]
pub fn is_rfc_1123_dns_label(candidate: &str) -> bool {
    let bytes = candidate.as_bytes();
    let is_alphanumeric = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    !bytes.is_empty()
        && bytes.len() <= MAX_DNS_LABEL_LEN
        && is_alphanumeric(bytes[0])
        && is_alphanumeric(bytes[bytes.len() - 1])
        && bytes
            .iter()
            .all(|byte| is_alphanumeric(*byte) || *byte == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a namespace is an RFC 1123 DNS label — bounded at 63 characters, lowercase
    /// alphanumerics and `-`, alphanumeric at both ends — and nothing else is one.
    #[test]
    fn only_an_rfc_1123_dns_label_is_one() {
        // (case, the value, whether it is a label)
        let rows: [(&str, String, bool); 16] = [
            ("the shortest label", "a".to_string(), true),
            ("a digit", "9".to_string(), true),
            ("the default add-on namespace", "kube-system".to_string(), true),
            ("digits and letters", "ns9x".to_string(), true),
            (
                "the longest label the member accepts",
                "a".repeat(MAX_DNS_LABEL_LEN),
                true,
            ),
            (
                "one character past that maximum",
                "a".repeat(MAX_DNS_LABEL_LEN + 1),
                false,
            ),
            ("the empty value", String::new(), false),
            ("an uppercase letter", "Kube-System".to_string(), false),
            ("a dot, which a subdomain may carry", "kube.system".to_string(), false),
            ("an underscore", "kube_system".to_string(), false),
            ("a space", "kube system".to_string(), false),
            ("a leading hyphen", "-kube".to_string(), false),
            ("a trailing hyphen", "kube-".to_string(), false),
            ("a hyphen alone", "-".to_string(), false),
            ("a colon", "kube:system".to_string(), false),
            ("a non-ASCII letter", "kubé".to_string(), false),
        ];

        for (case, value, expected) in rows {
            assert_eq!(
                is_rfc_1123_dns_label(&value),
                expected,
                "case {case:?}: expected is_rfc_1123_dns_label({value:?}) == {expected}"
            );
        }
    }
}
