// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It read how an action-scoped identity-based policy decides every `ecr-public` call signed
//! with the key it was written for: a principal granted everything but one action is refused
//! that one action with the AWS-common `AccessDeniedException`, the refused call changes
//! nothing the registry holds, and the identical call succeeds once the same inline policy
//! carries the missing `Allow`.
//!
//! Every service that rule turns on — `ecr-public` beside IAM, which holds the policy
//! documents, and STS, which answers which principal a key speaks for — is mounted on ONE
//! engine by the ecr-public crate's own suite, which depends on both of those crates
//! directly, so the rule is read there instead and over a wider table:
//! `services/service-com-amazonaws-ecrpublic-spencerfrontendservice/tests/all/identity_authorization.rs`
//! drives every one of this service's operations with its own action and its own resource,
//! crossed with what the caller's policies say (nothing, an `Allow` of this action on this
//! resource, a wildcard `Allow`, an `Allow` of another action or another repository, a prefix
//! pattern, an explicit `Deny` beside a wildcard `Allow`), where those documents live (inline
//! on the principal, in an attached managed policy) and which kind of principal signs (the
//! account's own credential, an IAM user, an assumed-role session, a key no store holds) —
//! the four rows this suite held among them. The cross-service half that cannot move, that
//! the ADDRESS a repository is published at is the same for every principal reading it, stays
//! with `ecr_public_published_repository_uri_is_principal_independent`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
