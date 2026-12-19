// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule a sibling
//! pins in process.
//!
//! What it held: the SERVICE-level events Amazon ECS publishes reaching the Amazon SQS targets
//! of their rules, driven against the emulator a client starts (the built binary, on its own
//! port, with request authentication on, over TLS with SigV4-signed calls).
//!
//! `ecs_service_events_reach_their_per_service_queues` pins that rule — every action of the ECS
//! service scheduler is published once onto the default bus as `aws.ecs` / `ECS Service Action`,
//! its `resources` naming only the service it is about, an action the scheduler could not carry
//! out carrying the service's own failure sentence in `detail.reason`, and a rule scoped by
//! `resources` receiving that service's actions and never a sibling's — over a router assembled
//! inside the test process, and `crate::ecs_service_action_rule_patterns` pins the same family
//! over the pattern forms. So the rule itself stays asserted. The configuration this suite added,
//! the emulator as a client STARTS it, stays pinned by the many sibling suites that drive the
//! same started binary through the shared harness
//! (`crate::cfn_deployed_pipeline_on_a_started_emulator::Started`), Amazon ECS rollouts among
//! them.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate enforces: a second driving of a rule a sibling already pins is what goes first.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
