// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of one rule, kept because `automod` declares
//! one module per `.rs` file under `tests/all/` and this target refuses a file it cannot
//! declare.
//!
//! The rule it drove — the two `AWS/ECS` series a running service publishes on its
//! `ClusterName` + `ServiceName` pair MEASURE that service's own containers, so a service
//! whose container's program keeps working reports `CPUUtilization` above zero while one whose
//! program only waits does not, a service whose containers occupy memory reports
//! `MemoryUtilization` above zero, and neither figure is ever negative or past 100 — is
//! pinned, over a WIDER table, by [`crate::ecs_service_utilization_metrics`]: its rows cross
//! the same two container programs (one that computes without pausing and one that waits) with
//! how many tasks the service runs and which capacity runs them, assert both metric names and
//! their bounds on each row, and go on to the metric listing and the alarms over the series.
//! [`crate::ecs_service_utilization_follows_its_running_count`] and
//! [`crate::ecs_service_utilization_setting_independence`] drive that same harness over the
//! running count and the Container Insights setting. So nothing this file asserted is
//! unasserted now.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace, and the x86-64 release refuses to link a binary whose
//! code reaches further than the limit the merge gate measures — a binary that does not link
//! blocks every release. A second driving of a rule a sibling pins over a wider table is where
//! that reach is bought most cheaply, and a suite that performs containers and polls for their
//! series carries one of the largest bodies in this target. The next change that can delete a
//! path should remove this file.
