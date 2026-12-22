// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a chain its siblings
//! already pin, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: an evaluation-driven metric alarm — one no caller forces, moved by the
//! datapoints a client published — reaching the queue subscribed to the topic its `AlarmActions`
//! names, with the alarm's history recording the execution as a `Succeeded` `Action` item and a
//! warm-up window withholding it, driven against the built binary over TLS with signed calls.
//!
//! Who holds that chain now:
//! [`crate::alarm_state_change_reaches_its_queue_on_the_assembled_router`] and
//! [`crate::alarm_transition_rounds_reach_only_the_granted_queues`], which pin the evaluation,
//! the transition and the grant that admits the publish on a router assembled inside the test
//! process; the same delivery chain on the STARTED binary stays pinned beside this file by
//! [`crate::cloudwatch_client_forced_alarm_action_on_a_started_emulator`].
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
