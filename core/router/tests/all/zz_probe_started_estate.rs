// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe, kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove the publisher a stack deploys on the emulator a client STARTS — the built binary on
//! its own port, with request authentication on — to read the side effects the container's own
//! program has: the service converging on its task, the `awslogs` stream the driver creates, and
//! the series `aws cloudwatch put-metric-data` publishes, read once per flag the program reads
//! and once more over a window filled twice. The rule all of those rows are rows of — a
//! stack-deployed Fargate service's container RUNS, so its side effects are there to be read — is
//! stated and spanned by [`crate::cloudwatch_latency_breach_diagnose_estate`], which pins the same
//! estate's reads over a router assembled inside the test process, so what this file held was a
//! second driving of that rule on the started binary.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. The probes of this directory
//! are where that reach is bought most cheaply. It asserts nothing, on purpose.
