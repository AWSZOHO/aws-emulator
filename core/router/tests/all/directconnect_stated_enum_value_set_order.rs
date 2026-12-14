// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a single-service suite that MOVED.
//!
//! What it held — the ORDER a Direct Connect refusal lists an enumerated type's admitted
//! values in, beside the envelope, the echoed value, the member path and the requirement's
//! wording that stay the framework's — needs that ONE service and nothing else: every row
//! built a router carrying Direct Connect alone. It now lives in the owning crate, with its
//! rows and its assertions unchanged, as the last three tests of
//! `services/service-com-amazonaws-directconnect-overtureservice/tests/all/connection_and_virtual_interface_lifecycle.rs`,
//! the suite that already owns that service's wire path; it is carried there rather than in a
//! file of its own because that crate still roots its integration tests at a hand-declared
//! `tests/all.rs`, which a fix may not edit, while a new test in a suite that root already
//! declares needs no declaration at all.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite that needs
//! ONE service belongs in that service's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
