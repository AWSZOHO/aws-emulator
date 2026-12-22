// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule three
//! siblings already pin in process, kept because `automod` declares one module per `.rs` file
//! under `tests/all/`.
//!
//! What it held: a SESv2 send through a configuration set whose `Enabled` EventBridge event
//! destination matches the event's type putting one envelope on the named bus, and EventBridge
//! invoking the Lambda target of the rule whose `EventPattern` matches it — driven against the
//! built binary with every call signed and verified.
//!
//! Who holds that rule now: [`crate::ses_event_destination_reaches_an_eventbridge_rule_target`],
//! [`crate::ses_event_destination_fans_out_to_every_admitted_target`] and
//! [`crate::sesv2_eventbridge_rule_target_grant_boundary`], which span what it generalises over
//! (the recipient's reaction, the event types a destination matches, and which document
//! withholds a delivery) on routers built inside the test process.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! siblings already pin over wider tables is where that reach is bought most cheaply. It asserts
//! nothing, on purpose.
