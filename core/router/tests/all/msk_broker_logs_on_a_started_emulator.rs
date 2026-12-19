// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a started-binary leg, kept because `automod` declares one
//! module per `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It brought an Amazon MSK provisioned cluster up on the emulator a customer STARTS and read
//! back what its `LoggingInfo.BrokerLogs` delivered. Every leg of that rule — the cluster
//! reaching `ACTIVE` and echoing the `LoggingInfo` it was created with, the bootstrap address
//! its brokers answer the Apache Kafka wire protocol at, and the lines they write reaching
//! exactly the destinations `BrokerLogs` enables and naming — is pinned, over the whole table
//! each generalises over, by [`crate::msk_broker_logs_reach_the_declared_destinations`] and
//! [`crate::msk_bootstrap_reached_from_an_in_vpc_function`], as this file's own header said;
//! what it added was re-driving those legs on the started process.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A leg that re-drives a
//! rule its named in-process siblings already pin is where that reach is bought most cheaply,
//! so it asserts nothing, on purpose. The started-binary axis itself — the front door
//! verifying a SigV4 signature over TLS, per-resource listeners opened inside the process, and
//! a function's handler run by it — stays pinned by the started-emulator suites beside this
//! one, which drive it on the shared harness
//! ([`crate::cfn_deployed_pipeline_on_a_started_emulator::Started`]).
