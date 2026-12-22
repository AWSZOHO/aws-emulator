// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a scratch probe, kept only because `automod` declares one module
//! per `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: a throwaway measurement of what one capacity change costs as a store fills with
//! groups, written while tracing where a recorded cross-service check spends its wall clock. It
//! asserted nothing about this service's behaviour and printed what it measured, so it is no test
//! at all; the rule the investigation was about is pinned by
//! [`crate::a_waiting_consumer_is_handed_the_launch`].
//!
//! It asserts nothing, on purpose.
