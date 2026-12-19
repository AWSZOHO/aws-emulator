// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It drove a read-then-write Step Functions workflow against DynamoDB on the assembled
//! emulator — a SECOND driving of a rule whose own table of shapes is the Step Functions
//! crate's suite at
//! `services/service-com-amazonaws-sfn-awsstepfunctions/tests/all/dynamodb_read_then_write_workflow.rs`,
//! which spans the wait forms this file drove exactly one of.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of
//! the workspace, and the x86-64 release refuses to link a binary whose code reaches further
//! than the limit the merge gate measures — a binary that does not link blocks every
//! release. The file stays because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
