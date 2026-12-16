// SPDX-License-Identifier: CC0-1.0

//! Retired. The rule this module held — that a call whose input declares the idempotency
//! token (`ClientToken`, `@idempotencyToken`) is served only when the request carries a value
//! in that member, and that a request stating it not at all is refused `400`
//! `InvalidInputException` for the parameter — is not a rule of this service. The model marks
//! the member optional on every input that declares it and documents "The SDK generates one
//! automatically when the field is omitted", and a request reaching the service without it is
//! served: the call is idempotent on nothing, and the create it carries mints its resource
//! once, exactly as a create under a token never seen before does.
//!
//! So the input-validation front door states the MODEL's own rules and nothing besides them
//! (`super::validation`), and `crate::state::idempotency_token_of` — the one reading of the
//! member — is reached only by the handlers, where the token a request DOES state decides
//! replay. `service.rs` no longer declares this module, and the file is left empty of code
//! rather than carrying a requirement no rule of the model supports.
