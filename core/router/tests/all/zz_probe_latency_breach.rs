// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe, kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and nothing in this checkout can remove a file.
//!
//! It drove a stack-deployed Fargate publisher's END-TO-END latency and the two rules its own
//! header stated: that a window's statistics are the statistics of the frames published into it
//! (so an end-to-end reading decomposes into the parts it was composed from), and that the flag
//! the workload reads decides the reading it publishes (so the alarmed series stands above its
//! declared threshold while that flag says the workload is degraded and under it once it says
//! the workload is healthy again).
//!
//! Both rules are stated and spanned elsewhere, over sets of inputs rather than over the one
//! estate a single pass deploys: [`crate::cloudwatch_latency_breach_diagnose_estate`] owns the
//! deployed trajectory in this directory — the declared alarm's configuration, the accumulating
//! publishes, the flag that drives the workload and the alarm's verdict over the datapoints its
//! series holds — and the fold a window is read by is spanned inside the service that owns it by
//! `services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/tests/all/latency_breach_diagnose_reads.rs`,
//! `.../tests/all/metric_window_decomposition.rs`, which reads the decomposition identity itself
//! over one, four and ten frames at three periods, and the window-statistics suites beside them.
//! So what this file held was a second driving of rules those suites already assert.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. The probes of this
//! directory are where that reach is bought most cheaply. It asserts nothing, on purpose.
