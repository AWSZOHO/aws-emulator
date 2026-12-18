// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one of five drivings of ONE rule, whose rows a sibling
//! already carries over a wider table.
//!
//! What it held: a stack-deployed, Kinesis-sourced Firehose stream whose source role may not
//! read the source — the refusal reported as a `Kinesis.AccessDenied` log event through the
//! destination's `CloudWatchLoggingOptions`, and the retrieval restored by granting the
//! missing permission IN PLACE, with nothing recreated.
//!
//! `cfn_firehose_source_grant_forms_restore_each_retrieval` drives that same rule, on the same
//! six services and the same stack shape, over a SUPERSET of these rows: every leg deploys
//! under a role one retrieval call short, reports that refusal, and is repaired in place — in
//! each FORM the later grant can take (a second inline policy beside the declared one, a
//! managed policy attached to the role, the declared inline policy restated) and under either
//! spelling of the Amazon S3 destination. So nothing this suite asserted is unasserted now,
//! and `cfn_deployed_firehose_under_permissioned_source_stack` pins the other end of it — a
//! grant taken away while the streams are live.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget:
//! a second driving of a rule a sibling pins over a wider table is the first thing to go.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
