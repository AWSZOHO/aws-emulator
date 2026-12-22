// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a gate its siblings
//! already pin, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: an EventBridge rule handing its event to its Lambda target only while the
//! function's own resource-based policy admits `events.amazonaws.com`
//! `lambda:InvokeFunction` for the matching rule, read at the handler's own side effect, over
//! the forms the grant can take (unscoped, scoped to the invoking rule, scoped to another rule).
//!
//! Who holds that gate now: [`crate::events_lambda_target_resource_policy`], which tables the
//! policy shapes a handover is decided by, and
//! `service-com-amazonaws-eventbridge-awsevents/tests/all/lambda_target_invoke_permission_gate.rs`,
//! which drives the same gate on a router assembled inside the test process.
//!
//! What is knowingly given up: the STARTED configuration of that gate — verified credentials, a
//! TLS connection per call, and the invocation dispatched by the binary's own runtime through the
//! emulator's callback. The emulator is still built, booted and served on every submit by the
//! merge gate's own boot-and-serve check, and the started-binary legs of the EventBridge delivery
//! path that remain beside this file still cross that configuration.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
