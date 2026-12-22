// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule the owning
//! crate already pins in process, kept because `automod` declares one module per `.rs` file
//! under `tests/all/`.
//!
//! What it held: `DescribeInstancesHealth` answering one `SingleInstanceHealth` per Amazon EC2
//! instance the named environment's own inventory holds, and a request whose `AttributeNames`
//! carries a value outside the modelled `InstancesHealthAttribute` set refused at the boundary
//! with AWS's standard validation sentence — driven against the built binary over TLS with
//! signed calls.
//!
//! Who holds that rule now: the Elastic Beanstalk crate's own suites, which pin the refusal's
//! wording and the report's members against a router assembled inside its own test process.
//!
//! What is knowingly given up: the same two halves driven over one launch on the started binary,
//! where every service is mounted in one process and each call's signature is verified. The
//! emulator is still built, booted and served on every submit by the merge gate's own
//! boot-and-serve check.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
