// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule three
//! siblings pin in process.
//!
//! What it held: a CloudWatch Logs subscription filter with a Kinesis data stream destination,
//! driven against the emulator a client starts (the built binary, on its own port, with request
//! authentication on, over TLS with SigV4-signed calls) — ONE wiring.
//!
//! The rule — real-time delivery is outside the subset of features a log group class other than
//! Standard supports, so `PutSubscriptionFilter` on a Standard-class group is served and every
//! batch ingested into it is delivered to the filter's destination under the role the filter
//! names, while the identical put on a group of any other class is refused with that class's
//! fixed sentence, stores no filter and leaves the destination with nothing of that group on it
//! — is pinned by `crate::logs_subscription_delivery_role` over a router assembled inside the
//! test process and by the CloudWatch Logs crate's own `subscription_filter_log_class_delivery`
//! and `subscription_delivery_signed_requests` over the envelope's own members. So the rule
//! itself stays asserted. The configuration this suite added, the emulator as a client STARTS
//! it, stays pinned by the many sibling suites that drive the same started binary through the
//! shared harness (`crate::started_emulator::Started`).
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate enforces: a second driving of a rule a sibling already pins is what goes first.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
