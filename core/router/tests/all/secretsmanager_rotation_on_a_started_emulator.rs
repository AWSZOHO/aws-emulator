// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule a sibling
//! pins in process over a wider table.
//!
//! What it held: the four-step rotation protocol driven against the emulator a client starts
//! (the built binary, on its own port, with request authentication on, over TLS with
//! SigV4-signed calls) — ONE rotation, stopping at the step its function could not complete.
//!
//! `secretsmanager_rotation_stops_at_the_step_its_function_raises_in` pins that rule — a
//! `RotateSecret` with `RotateImmediately` drives the rotation function through the documented
//! steps and stops at the one it could not complete, so the function's own log group holds the
//! steps that ran and not the ones after it, exactly one version keeps `AWSCURRENT` and the
//! untested candidate keeps `AWSPENDING` alone — over a router assembled inside the test
//! process, across the WIDER table of WHICH step the function stops at, and with the reader of
//! the staging map this crate owns one of. So the rule itself stays asserted. The configuration
//! this suite added, the emulator as a client STARTS it, stays pinned by the many sibling suites
//! that drive the same started binary through the shared harness
//! (`crate::cfn_deployed_pipeline_on_a_started_emulator::Started`), function invocation and log
//! delivery among them.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate enforces: a second driving of a rule a sibling already pins over a wider table is
//! what goes first.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
