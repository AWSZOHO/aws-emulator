// SPDX-License-Identifier: CC0-1.0

//! The TOKEN a caller gives an operation to make a repeat of its request idempotent, and the
//! length such a token may have.
//!
//! AWS documents the token's PURPOSE on every operation that takes one — "a unique, case
//! sensitive identifier you provide to ensure the idempotency of the StartBuild request" —
//! and types it as a plain string, so any text reaches a handler and the ceiling is the
//! service's to apply ([`idempotency_token_violation`]). The window such a token stays in
//! force is [`super::IDEMPOTENCY_TOKEN_TTL_MILLIS`]; this module is about the value itself.

/// The longest idempotency token this service accepts, in characters.
///
/// Recorded behaviour: the model states no `@length` on the member, and the service refuses a
/// longer token, naming this ceiling. It is the enforced bound rather than a value of any one
/// request.
pub const MAX_IDEMPOTENCY_TOKEN_LENGTH: usize = 64;

/// Why `token` is not an idempotency token, as the message the modelled
/// `InvalidInputException` carries — or `None` when it is one, and for a request that carries
/// none at all (a request without a token asks for no idempotency and is served).
///
/// One rule: a token longer than the ceiling is refused, naming the ceiling
/// ([`MAX_IDEMPOTENCY_TOKEN_LENGTH`]) and quoting nothing of the request. The length is
/// counted in CHARACTERS, which is what a caller writing the token counts.
///
/// Asked wherever a request carries such a token, before the work the request asks for is
/// started, so a refused request leaves nothing behind.
#[must_use]
pub fn idempotency_token_violation(token: Option<&str>) -> Option<String> {
    let token = token?;
    (token.chars().count() > MAX_IDEMPOTENCY_TOKEN_LENGTH)
        .then(|| format!("Max idempotency token length is {MAX_IDEMPOTENCY_TOKEN_LENGTH}"))
}

#[cfg(test)]
mod tests {
    use super::{idempotency_token_violation, MAX_IDEMPOTENCY_TOKEN_LENGTH};

    /// RULE: a token is accepted up to the ceiling and refused past it, and a request carrying
    /// none is served.
    #[test]
    fn a_token_is_judged_by_its_length() {
        // (case, the token, whether it is accepted)
        let rows: Vec<(&str, Option<String>, bool)> = vec![
            ("no token at all", None, true),
            ("an empty token", Some(String::new()), true),
            ("a short token", Some("token-1".to_string()), true),
            (
                "a token one character below the ceiling",
                Some("t".repeat(MAX_IDEMPOTENCY_TOKEN_LENGTH - 1)),
                true,
            ),
            (
                "a token exactly at the ceiling",
                Some("t".repeat(MAX_IDEMPOTENCY_TOKEN_LENGTH)),
                true,
            ),
            (
                "a token one character past the ceiling",
                Some("t".repeat(MAX_IDEMPOTENCY_TOKEN_LENGTH + 1)),
                false,
            ),
            (
                "a token far past the ceiling",
                Some("t".repeat(MAX_IDEMPOTENCY_TOKEN_LENGTH * 4)),
                false,
            ),
            (
                // Counted in characters: a token of multi-byte characters is as long as the
                // caller wrote it, not as long as its bytes.
                "a multi-byte token at the ceiling",
                Some("é".repeat(MAX_IDEMPOTENCY_TOKEN_LENGTH)),
                true,
            ),
            (
                "a multi-byte token past the ceiling",
                Some("é".repeat(MAX_IDEMPOTENCY_TOKEN_LENGTH + 1)),
                false,
            ),
        ];

        for (case, token, accepted) in rows {
            let stated = idempotency_token_violation(token.as_deref());
            assert_eq!(
                stated.is_none(),
                accepted,
                "case {case:?}: expected the token to be {}, got {stated:?}",
                if accepted { "served" } else { "refused" }
            );
            if !accepted {
                assert_eq!(
                    stated.as_deref(),
                    Some("Max idempotency token length is 64"),
                    "case {case:?}: expected CodeBuild's own sentence, got {stated:?}"
                );
            }
        }
    }
}
