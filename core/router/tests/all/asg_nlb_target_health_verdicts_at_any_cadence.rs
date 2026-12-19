// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a leg, kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove the health verdicts of an Auto Scaling group's registrations behind an internal
//! Network Load Balancer over a health-check schedule whose verdict is many checks away. The
//! rule all of its rows are rows of (a registration reaches the verdict its own health checks
//! decide — `unhealthy` / `Target.FailedHealthChecks` while nothing answers the checks, and
//! `healthy` with no reason once they are admitted and answered) is stated and spanned by
//! [`crate::asg_registered_target_health_verdicts`], which asserts which verdict the checks
//! reach, and by [`crate::asg_unreachable_instance_replacement_until_the_subnet_is_admitted`],
//! which asserts what an `ELB`-health-checked group does while its instances answer nothing.
//! What this file held was that same loop driven again over a longer configured cadence.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling pins over a wider table is the first thing to go.
//!
//! It asserts nothing, on purpose.
