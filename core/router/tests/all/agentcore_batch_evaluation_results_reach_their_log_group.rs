// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove a started batch evaluation end to end — the sessions its source log groups hold read
//! out of CloudWatch Logs, one result event per session written where its `outputConfig`
//! resolved to, one CloudWatch datapoint per score published where it says the metrics go, the
//! per-evaluator summary of those scores reported in `evaluationResults`, and the job settling —
//! over a table of the source, destination, filter and ground-truth shapes that rule generalises
//! over.
//!
//! All of it now runs, row for row, in the crate that owns the job:
//! `services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/tests/all/batch_evaluation_results_reach_their_log_group.rs`,
//! whose test target mounts the same three services on one engine — the AgentCore data plane,
//! CloudWatch Logs and CloudWatch, the first two of which that crate already depends on for this
//! very delivery — so nothing it asserted is asserted anywhere less.
//!
//! Why it moved rather than stayed: this crate's one integration-test target links every service
//! crate of the workspace, and the x86-64 release refuses to link a binary whose code reaches
//! further than the limit the merge gate measures — a binary that does not link blocks every
//! release. A suite that needs three of those crates belongs in a test target that links three.
