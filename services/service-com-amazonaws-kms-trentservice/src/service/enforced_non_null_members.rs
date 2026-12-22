// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a request that OMITTED a member it enforces the presence of,
//! though its model does not declare that member `@required`.
//!
//! # The rule
//!
//! A member a request must carry is refused when it is absent with the same aggregate
//! constraint refusal every other broken constraint earns — `<n> validation error(s)
//! detected: ` and one clause per violation — and the clause for an absent member is the
//! framework's own `Value null at '<member>' failed to satisfy constraint: Member must not be
//! null`: the literal token `Value null`, with no quotes because there is no value to quote,
//! and the member named by the path the validating walk spells
//! (`aws_smithy_schema_server::constraints::path::member`, lowerCamel). That holds whether
//! the requirement came from the model's `@required` — which the framework's own walk
//! reports before any handler runs — or from a member the SERVICE enforces and the model
//! leaves optional, because a client parses one envelope either way: a body of an
//! emulator-authored sentence carries no clause a refusal parser can read, and a
//! shape-cased member name is not the name a client maps back to its request.
//!
//! # Which members
//!
//! The ones this model leaves optional while the service enforces them: the CIPHERTEXT of
//! the two operations that open one. `Decrypt$CiphertextBlob` and `ReEncrypt$CiphertextBlob`
//! both target `com.amazonaws.kms#CiphertextType` and neither is `@required`
//! (`smithy_query(query="operation",operation="Decrypt,ReEncrypt")`), yet neither call means
//! anything without it, so a request that omits one is refused rather than served. Each of
//! the two handlers states its refusal through [`stated_as_null`], naming the member the
//! model names.
//!
//! # Evidence
//!
//! The recorded refusal of a `Decrypt` carrying no ciphertext
//! (`kms-decrypt-dry-run-ignore-ciphertext-omitted-blob#task#3` of the
//! `simparity-wire-aws-v1` corpus) reads `1 validation error detected: Value null at
//! 'ciphertextBlob' failed to satisfy constraint: Member must not be null`.
//!
//! # Where it is applied
//!
//! In the handler, which is the only layer that can tell an omitted member from one the
//! deserializer never reached: the framework's walk reports an absent member only where the
//! model declares it `@required`. The handler states the refusal through
//! [`stated_as_null`], so the envelope, the count and the clause stay the shared renderer's
//! and the framework's — the same words this service's every other constraint refusal is
//! stated in ([`super::submitted_collections::stated_refusal`]).

use aws_smithy_schema_server::constraints::path;
use smithy_server_runtime::{Refusal, Violation, ViolationKind};

/// The whole refusal message a request that omitted `member` is refused with: the aggregate
/// envelope around the one clause stating that member must not be null.
///
/// `member` is the member name as the MODEL spells it (`CiphertextBlob`); the path the clause
/// names is derived from it by the framework's own spelling of a member path, so a clause
/// cannot name a member differently from the way every other clause of this service names
/// one.
pub(crate) fn stated_as_null(member: &str) -> String {
    let violation = Violation {
        path: path::member(member),
        kind: ViolationKind::MissingRequiredMember,
        value: None,
        sensitive: false,
    };
    let refusal = Refusal::Invalid(vec![violation.clone()]);
    super::submitted_collections::stated_refusal(&refusal)
        .map(|refused| refused.message)
        // Unreachable: the shared renderer states every refusal carrying a violation. The
        // clause itself is the framework's either way.
        .unwrap_or_else(|| violation.message())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every enforced member is refused with the aggregate envelope, the `Value null` token
    /// and its own lowerCamel member path — and nothing about the clause is written here.
    #[test]
    fn an_omitted_member_is_stated_in_the_validation_envelope() {
        // (case, the member as the model names it, the path a clause names it by)
        let cases: [(&str, &str, &str); 3] = [
            (
                "the ciphertext a decrypt opens",
                "CiphertextBlob",
                "ciphertextBlob",
            ),
            (
                "a member whose name is one word",
                "Signature",
                "signature",
            ),
            (
                "a member whose name holds three words",
                "EncryptedKeyMaterial",
                "encryptedKeyMaterial",
            ),
        ];

        for (case, member, at) in cases {
            let stated = stated_as_null(member);
            let expected = format!(
                "1 validation error detected: Value null at '{at}' failed to satisfy \
                 constraint: Member must not be null"
            );
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
