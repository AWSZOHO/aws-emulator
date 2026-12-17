// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It read ONE service's own surface — what a refused User Notifications Contacts call leaves
//! behind — so it needed none of the other service crates this crate's single
//! integration-test target links, whose compiled code has to stay inside the x86-64 link
//! budget.
//!
//! The rule is now read over the same operations, beside the instant-timeline rules it was
//! always about, in the crate that owns them: the `every_refusal_records_nothing` module of
//! `services/service-com-amazonaws-notificationscontacts-notificationscontacts/tests/all/
//! recorded_instants_are_monotonic.rs`, whose test target links that crate alone. Every
//! refusal it drove moved with it — the two `SendActivationCode` refusals were already rows of
//! that file's own table — and so did the repetition count, the whole-store snapshot
//! comparison and the probe that holds the next recorded instant to the clock.
