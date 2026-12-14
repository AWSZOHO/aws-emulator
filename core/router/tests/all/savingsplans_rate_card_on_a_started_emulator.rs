// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, kept because `automod` declares one module
//! per `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove a Savings Plan's rate card — the catalog rows `DescribeSavingsPlanRates` answers
//! for a plan, filter set and page window, their stable order across page sizes, and the
//! pricing relations between platforms, usage types, payment options and terms — on the
//! emulator a client STARTS. That rule is stated and spanned in process by the Savings Plans
//! crate's own
//! `services/service-com-amazonaws-savingsplans-awssavingsplan/tests/all/plan_rate_card.rs`,
//! `tests/all/rate_card_quoted_prices.rs`, `tests/all/plan_rate_card_combination_pricing.rs`,
//! `tests/all/ec2_platform_rate_card.rs` and `tests/all/shared_catalog_paging.rs`, whose rows
//! carry the same card and the same page windows, so what this file held was that rule driven a
//! second time through the heaviest harness in this target — over ONE service, which is the
//! shape of suite that belongs in that service's own test binary rather than in this one.
//!
//! What the STARTED binary's own front door adds — a stock client reading answers off a socket
//! of a process no test is inside, with request authentication on and the process certificate
//! presented — stays driven by [`crate::boot_serve`] and by the started suites whose rule is
//! about that configuration itself, which a stored catalog read is not.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! started-binary suite is the most expensive shape of suite in this directory, so it is where
//! that reach is bought most cheaply. It asserts nothing, on purpose; the next change that can
//! delete a path should remove the file.
