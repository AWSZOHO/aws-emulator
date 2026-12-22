// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a further driving of rules its siblings pin.
//!
//! What it held: a managed workflow's `CUSTOM` step reporting its outcome from inside the
//! Lambda function it invoked, with the whole emulator assembled — the step target deployed by
//! a CloudFormation stack, the handler reaching Transfer Family through the AWS SDK its
//! runtime supplies (a create, a read of what it created, a listing and the callback itself),
//! and the answer the service gave each call, including a replayed token, an execution the
//! workflow is not running and a workflow the account does not hold.
//!
//! Every rule it drove is pinned by the siblings it named itself:
//!
//! * that a handler reaches Transfer Family through the SDK its runtime puts on the import
//!   path, and reports a `CUSTOM` step's outcome with the token that step handed it, is driven
//!   over the whole invocation path by the Transfer crate's own
//!   `services/service-com-amazonaws-transfer-transferservice/tests/all/connector_gated_workflow.rs`,
//!   whose step target calls `send_workflow_step_state` (and Amazon S3) through `boto3` from a
//!   function that crate deploys and mounts beside the service;
//! * what each callback RESOLVES against — a `WorkflowId` the account does not hold, an
//!   `ExecutionId` the resolved workflow is not running, a token already consumed, and the
//!   status the accepted callback records — is driven over a wider table by that crate's
//!   `resource_resolution_refusals.rs` (its rules 2 to 4) and `not_found_errors.rs`, over the
//!   same wire, with each answer read back through the service's own readers;
//! * that a `CUSTOM` step's `Target` is a real function the service invokes, and what a run
//!   reports once its steps have answered, is driven by that crate's
//!   `workflow_custom_step_function.rs` and `workflow_execution_listing.rs`;
//! * that a CloudFormation stack deploys a function and its execution role, and that a handler
//!   signed as that role reaches the services its grants admit, is driven by the
//!   CloudFormation and Lambda suites that remain in this directory.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a further driving
//! of rules its siblings pin is the first thing to go.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
