// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a single-service suite that MOVED.
//!
//! What it held — Cost Explorer's forecast `Metric` member admitting on the wire exactly the
//! value set its modelled enum declares, every value outside that set refused 400
//! `ValidationException` against the whole set, and the catalog the crate renders from the
//! model being that same set — needs that ONE service and nothing else. It now lives in the
//! owning crate, with its rows and its assertions unchanged, as the last three tests of
//! `services/service-com-amazonaws-costexplorer-awsinsightsindexservice/tests/all/granularity_refusal.rs`,
//! the suite that already owns how that service words a request it refuses at its boundary;
//! it is carried there rather than in a file of its own because that crate still roots its
//! integration tests at a hand-declared `tests/all.rs`, which a fix may not edit, while a new
//! test in a suite that root already declares needs no declaration at all.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite that needs
//! ONE service belongs in that service's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
