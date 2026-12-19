// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule a sibling
//! pins in process over a wider table.
//!
//! What it held: a cache cluster's events reaching the queue subscribed to its notification
//! topic, driven against the emulator a client starts (the built binary, on its own port, with
//! request authentication on, over TLS with SigV4-signed calls).
//!
//! `elasticache_cluster_event_reaches_its_subscribed_queue` pins that rule — while a cluster's
//! `NotificationConfiguration` names a topic and its `TopicStatus` is `active` every recorded
//! cluster event is also published to it, a configuration moved to `inactive` keeps its
//! `TopicArn` and is published nothing, and moving it back resumes delivery with no ARN
//! re-supplied — over a router assembled inside the test process, across a WIDER table of
//! Regions, engines, node counts and queue grants. So the rule itself stays asserted. The
//! configuration this suite added, the emulator as a client STARTS it, stays pinned by the many
//! sibling suites that drive the same started binary through the shared harness
//! (`crate::cfn_deployed_pipeline_on_a_started_emulator::Started`).
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate enforces: a second driving of a rule a sibling already pins over a wider table is
//! what goes first.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
