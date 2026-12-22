// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule the owning
//! crate already pins in process, kept because `automod` declares one module per `.rs` file
//! under `tests/all/`.
//!
//! What it held: what a stage of an HTTP api serves being the configuration the deployment its
//! own `DeploymentId` names froze — a stage whose `AutoDeploy` is off keeping that snapshot
//! while the api's integrations change under it, one whose `AutoDeploy` is on converging on the
//! new configuration, and a `CreateDeployment` naming a stage re-binding it to the api's current
//! configuration — served to an unsigned client of the built binary.
//!
//! Who holds that rule now: API Gateway v2's own stage-and-deployment suites, which pin what a
//! `DeploymentId` freezes and what `AutoDeploy` releases on a router assembled inside the test
//! process, and [`crate::apigatewayv2_published_jwt_audience_gate_on_a_started_emulator`], which
//! still dials a published invoke address on the started binary.
//!
//! What is knowingly given up: the snapshot read off the backends' own bodies over a real socket
//! with no credential. The emulator is still built, booted and served on every submit by the
//! merge gate's own boot-and-serve check.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
