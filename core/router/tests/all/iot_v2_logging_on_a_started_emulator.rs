// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a started-binary leg, kept because `automod` declares one
//! module per `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove AWS IoT V2 logging on the emulator a customer STARTS: a device session opened on
//! the address `DescribeEndpoint` published, and the entries the message broker delivered into
//! the service-owned CloudWatch Logs group. The rule every one of its rows is a row of — that
//! from the moment `SetV2LoggingOptions` is accepted each event the broker serves is delivered
//! as one entry naming the session's client id, the outcome, the certificate the account
//! identifies the device by and the topic, while `disableAllLogs` suppresses every entry
//! whatever level is configured — is stated and spanned, over the whole table of levels, events
//! and identities, by [`crate::iot_v2_logging_delivers_broker_session_entries`], as this file's
//! own header said; what it added was that same delivery re-driven on the started process.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A leg that re-drives a
//! rule its named in-process sibling already pins is where that reach is bought most cheaply,
//! so it asserts nothing, on purpose. The started-binary axis itself — the published TLS
//! certificate, the front door's own request authentication and the sockets the core opens
//! inside the process — stays pinned by the started-emulator suites beside this one, including
//! [`crate::iot_v2_logging_delivery_beside_the_session`] for this service's own broker plane.
