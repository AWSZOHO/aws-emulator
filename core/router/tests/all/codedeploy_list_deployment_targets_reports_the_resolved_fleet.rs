// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED, kept because `automod` declares one module
//! per `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held — that `ListDeploymentTargets` answers the fleet a `Server` deployment
//! resolved at every instant from its start onwards, that `DeploymentNotStartedException`
//! covers only the window before that start, and that a `TargetStatus` filter narrows the
//! fleet (an unheld status being an empty page rather than a refusal) — now lives in the
//! CodeDeploy crate's own target, beside the rest of that platform's suites and beside the
//! sibling harness it was always driven through, as
//! `services/service-com-amazonaws-codedeploy-codedeploy-20141006/tests/all/\
//! server_platform_fleet_pacing_and_target_listing.rs`. That target already mounts Amazon EC2
//! and Amazon S3 beside CodeDeploy on one engine, so every host is still launched through
//! Amazon EC2's own `RunInstances`.
//!
//! Why it moved: see the sibling husk
//! `codedeploy_minimum_healthy_hosts_paces_instance_targets.rs` — this one test target links
//! every service crate and every router suite and is at the limit the x86-64 release can link,
//! and a suite the owning crate's own target can carry adds nothing to it.
