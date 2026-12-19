// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a single-service suite that MOVED.
//!
//! What it held — the two refusal sentences `CreateTokenWithIAM`'s token-exchange grant
//! answers with, each beside the modelled shape, the `error` value and the HTTP status of
//! its class, and neither quoting anything the request carried — needs that ONE service and
//! nothing else: every row dispatched a `POST /token?aws_iam=t` and read the answer. It now
//! lives in the owning crate, with its rows and its assertions unchanged, as
//! `services/service-com-amazonaws-ssooidc-awsssooidcservice/tests/all/token_exchange_refusal_sentences.rs`,
//! driven through that crate's own harness; the note that sent it here — that the crate
//! rooted its integration tests at a hand-declared `tests/all.rs` a fix may not edit — is
//! stale, because that crate now roots them at `tests/all/main.rs`, where a new suite is a
//! new file and needs no declaration.
//!
//! It is retired rather than kept because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget: a suite
//! that needs ONE service belongs in that service's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
