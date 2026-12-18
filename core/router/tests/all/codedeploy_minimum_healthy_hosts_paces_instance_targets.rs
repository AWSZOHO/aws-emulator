// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of two suites that MOVED, kept because `automod` declares one
//! module per `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held — that a `Server` deployment's targets are the running Amazon EC2 instances
//! its deployment group's selectors identify, that `minimumHealthyHosts` bounds how many of
//! them are out of service at one instant, and that the deployment is held open longer when it
//! has to pace them — now lives in the CodeDeploy crate's own target, beside the rest of that
//! platform's suites, as
//! `services/service-com-amazonaws-codedeploy-codedeploy-20141006/tests/all/\
//! server_platform_fleet_pacing_and_target_listing.rs`. That target already mounts Amazon EC2
//! and Amazon S3 beside CodeDeploy on one engine (its `Fleet` harness), so the fleet is still
//! launched through Amazon EC2's own `RunInstances` and every id asserted is one that service
//! handed out.
//!
//! Why it moved: this one test target links every service crate of the workspace AND every
//! router suite, and the x86-64 release refuses to link a binary whose code reaches further
//! than the limit the merge gate measures — a binary that does not link blocks every release.
//! A suite the owning crate's own target can carry adds nothing to it. This file is kept as
//! the pointer to that home, so the next reader looking for the suite under this name finds
//! it.
