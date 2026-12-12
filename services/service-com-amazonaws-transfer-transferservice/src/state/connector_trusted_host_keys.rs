// SPDX-License-Identifier: CC0-1.0

//! Which host key algorithms an SFTP connector's `TrustedHostKeys` may pin.
//!
//! `TrustedHostKeys` is "the public portion of the host key, or keys, that are used to
//! identify the external server to which you are connecting" — the key the connector
//! compares against what the remote server presents. Which kinds of key it may hold is not
//! open-ended: that member's own documentation states "for the trusted host key, Transfer
//! Family accepts RSA and ECDSA keys", and names the `<key type>` string of each —
//! `ssh-rsa` for an RSA key, and `ecdsa-sha2-nistp256`, `ecdsa-sha2-nistp384` or
//! `ecdsa-sha2-nistp521` for an ECDSA key, "depending on the size of the key you
//! generated" ([`ACCEPTED_TRUSTED_HOST_KEY_ALGORITHMS`]). A key of any other algorithm is
//! one the service will not hold, so a write pinning one is refused with the fixed sentence
//! [`INVALID_HOST_KEY_ALGORITHM`] rather than stored on a connector that could never use
//! it.
//!
//! The algorithm is the KEY's own, read off the parsed key by the crate that implements the
//! OpenSSH formats, not the leading word of the text: the rule is about what kind of key
//! the material holds.
//!
//! This is a different set from a security policy's `SshHostKeyAlgorithms`
//! ([`super::SECURITY_POLICIES`]), which is what the connector will NEGOTIATE with the
//! remote server — the signature algorithms of a session, not the kinds of key a pinned
//! trusted host key may be.
//!
//! Both `CreateConnector` and `UpdateConnector` judge the configuration they would leave
//! behind through [`super::ConnectorConfig::cross_member_violation`], which is where this
//! check is applied — after the requirements that decide whether the connector may carry an
//! `SftpConfig` at all — so neither operation can store a connector the other would refuse.

use super::*;

/// The service's sentence for a `TrustedHostKeys` entry whose algorithm it does not accept.
///
/// Fixed text, with no variable part: the refusal names the condition and nothing about the
/// key, which is the same form [`super::INVALID_HOST_KEY_FORMAT`] reports an unreadable one
/// in.
pub const INVALID_HOST_KEY_ALGORITHM: &str = "Invalid host key algorithm.";

/// The `<key type>` strings `TrustedHostKeys` accepts, from that member's own documentation
/// ("for the trusted host key, Transfer Family accepts RSA and ECDSA keys": `ssh-rsa`, and
/// `ecdsa-sha2-nistp256`/`384`/`521` "depending on the size of the key you generated").
///
/// These are OpenSSH KEY TYPES, which is what a public key's own algorithm name is — an RSA
/// key is `ssh-rsa` whichever `rsa-sha2-*` signature algorithm a session later negotiates
/// with it.
pub const ACCEPTED_TRUSTED_HOST_KEY_ALGORITHMS: &[&str] = &[
    "ecdsa-sha2-nistp256",
    "ecdsa-sha2-nistp384",
    "ecdsa-sha2-nistp521",
    "ssh-rsa",
];

/// The algorithm name of one `TrustedHostKeys` entry, as the OpenSSH key formats name it
/// (`ssh-rsa`, `ssh-ed25519`, `ecdsa-sha2-nistp256` and the rest).
///
/// Read off the parsed key by the crate that implements those formats, so the algorithm is
/// the key's own rather than the leading word of the text — and `None` for material that is
/// no readable SSH public key at all, which is a different defect
/// ([`super::sftp_configuration_defect`] diagnoses that one).
fn host_key_algorithm(material: &str) -> Option<String> {
    ::ssh_key::PublicKey::from_openssh(material)
        .ok()
        .map(|key| key.algorithm().as_str().to_string())
}

/// Whether `config` pins a trusted host key of an algorithm this service does not accept.
///
/// Only a READABLE key is judged here: unreadable material carries no algorithm to compare,
/// and the service has its own verdict for it.
pub fn trusted_host_key_algorithm_refused(config: &SftpConnectorConfig) -> bool {
    config
        .trusted_host_keys
        .as_deref()
        .unwrap_or_default()
        .iter()
        .filter_map(|key| host_key_algorithm(key))
        .any(|algorithm| !ACCEPTED_TRUSTED_HOST_KEY_ALGORITHMS.contains(&algorithm.as_str()))
}
