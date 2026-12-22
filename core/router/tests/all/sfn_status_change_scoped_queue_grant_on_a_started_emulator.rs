// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule its
//! in-process siblings already pin, kept because `automod` declares one module per `.rs` file
//! under `tests/all/`.
//!
//! What it held: a status an execution of a STANDARD state machine moves into published onto the
//! account's default EventBridge bus and delivered to the SQS target of every rule whose pattern
//! matches it, however the queue's own policy scopes the grant it gives EventBridge
//! (unconditional, by the invoking rule's ARN, by the rule's account), with the envelope's
//! `resources` and millisecond `startDate`/`stopDate` read back.
//!
//! Who holds that rule now: [`crate::sfn_status_change_owed_until_the_bus_takes_it`] and
//! [`crate::sfn_status_change_without_a_further_step_functions_call`] for the publication the
//! clock owes, [`crate::sfn_published_event_names_its_execution`] for the envelope, and
//! [`crate::sfn_execution_status_change_on_an_authenticating_router`] for the same chain on a
//! router that verifies every signature — all inside the test process.
//!
//! What is knowingly given up: the delivery made by the built binary over its own socket. The
//! emulator is still built, booted and served on every submit by the merge gate's own
//! boot-and-serve check, and the signature-verifying configuration is still driven in process by
//! the suite named above.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
