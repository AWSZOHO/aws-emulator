// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule a sibling
//! pins in process over a wider table.
//!
//! What it held: a backup job that cannot be performed reaching `FAILED` and its terminal
//! transition reaching the rule scoped to that state, driven against the emulator a client
//! starts (the built binary, on its own port, with request authentication on, over TLS with
//! SigV4-signed calls).
//!
//! `backup_job_failure_events_reach_their_rule` pins that rule — AWS Backup publishes every
//! state a job moves into onto the default bus as `aws.backup` / `Backup Job State Change`,
//! carrying the job's own stored members as the event `detail`, and a rule scoping
//! `detail.state` receives the transitions into the states it names and no others, delivered to
//! its Amazon SQS target under that queue's own policy — over a router assembled inside the test
//! process, across the WIDER table of what makes a job fail; `crate::backup_vault_scoped_rule_on_a_started_emulator`
//! keeps a vault-scoped rule of the same chain on the started binary. So the rule itself stays
//! asserted, on both configurations.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate enforces: a second driving of a rule a sibling already pins over a wider table is
//! what goes first.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
