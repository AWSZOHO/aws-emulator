// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule a sibling
//! pins in process over a wider table.
//!
//! What it held: the RDS -> EventBridge -> SQS near-miss routing scenario, driven against the
//! emulator a client starts (the built binary, on its own port, with request authentication on,
//! over TLS with SigV4-signed calls).
//!
//! `rds_reboot_event_near_miss_rules` pins that rule — a lifecycle change Amazon RDS records is
//! published once onto the default bus of the instance's Region, EventBridge delivers that one
//! envelope to every rule whose pattern agrees with each field it pins and to no rule differing
//! in any one field, and the pattern a rule is matched by is the one it holds NOW — over a
//! router assembled inside the test process, across the WIDER table of fields a near-miss rule
//! can differ in, repair leg included. So the rule itself stays asserted. The configuration this
//! suite added, the emulator as a client STARTS it, stays pinned by the many sibling suites that
//! drive the same started binary through the shared harness
//! (`crate::cfn_deployed_pipeline_on_a_started_emulator::Started`), EventBridge delivery among
//! them.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate enforces: a second driving of a rule a sibling already pins over a wider table is
//! what goes first.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
