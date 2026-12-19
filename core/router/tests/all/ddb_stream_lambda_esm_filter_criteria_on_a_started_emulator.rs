// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule two siblings
//! pin in process over wider tables.
//!
//! What it held: a `FilterCriteria`-filtered DynamoDB-stream event source mapping, driven
//! against the emulator a client starts (the built binary, on its own port, with request
//! authentication on, over TLS with SigV4-signed calls) — ONE wiring.
//!
//! The rule — of the records such a mapping polls, exactly those matching at least one of its
//! `FilterCriteria` patterns are handed to its function, a record no pattern matches being
//! discarded by the poller without an invocation while the position still advances past it — is
//! pinned by `crate::ddb_stream_lambda_esm_filter_criteria` over a router assembled inside the
//! test process, and by the owning crate's own `dynamodb_stream_event_source_filter_criteria`
//! over Lambda, DynamoDB, DynamoDB Streams, Amazon SQS and IAM alone. So the rule itself stays
//! asserted. The configuration this suite added, the emulator as a client STARTS it, stays
//! pinned by the many sibling suites that drive the same started binary through the shared
//! harness (`crate::started_emulator::Started`), Lambda event source mappings among them
//! (`crate::lambda_sqs_mapping_enabled_gate_on_a_started_emulator`).
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate enforces: a second driving of a rule a sibling already pins over a wider table is
//! what goes first.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
