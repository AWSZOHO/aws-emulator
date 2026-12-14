// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, kept because `automod` declares one module
//! per `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove a Savings Plan's tag map — every key class a caller may write, through both write
//! paths and both readers, and across the states a queued purchase and its cancellation reach —
//! on the emulator a client STARTS. That rule is stated and spanned in process by the Savings
//! Plans crate's own
//! `services/service-com-amazonaws-savingsplans-awssavingsplan/tests/all/tag_key_round_trip.rs`,
//! `tests/all/tag_key_removal_round_trip.rs` and `tests/all/plan_tag_map_across_states.rs`,
//! whose rows carry the same key classes and the same lifecycle, so what this file held was
//! that rule driven a second time through the heaviest harness in this target — over ONE
//! service, which is the shape of suite that belongs in that service's own test binary rather
//! than in this one.
//!
//! What the STARTED binary's own front door adds — a stock client reading answers off a socket
//! of a process no test is inside, with request authentication on and the process certificate
//! presented — stays driven by [`crate::boot_serve`] and by the started suites whose rule is
//! about that configuration itself (a published address dialled as published, a credential the
//! process verifies), which a stored tag map is not.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! started-binary suite is the most expensive shape of suite in this directory, so it is where
//! that reach is bought most cheaply. It asserts nothing, on purpose; the next change that can
//! delete a path should remove the file.
