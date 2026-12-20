// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe, kept because `automod` declares one module per `.rs`
//! file under `tests/all/`.
//!
//! It drove a twenty-four child array job onto a Fargate queue to see how many of its children the
//! compute environment's published maximum admitted at once, and reported what it saw rather than
//! asserting it. The rule it probed —
//! `ComputeResource$maxvCpus` bounds the vCPUs the placed containers RESERVE, fractions included —
//! is pinned over a table of reservations and maxima by
//! [`crate::fractional_vcpu_reservations_fill_the_published_maximum`] and at that width by
//! [`crate::wide_array_drains_under_its_capacity_cap`]. It asserts nothing, on purpose.
