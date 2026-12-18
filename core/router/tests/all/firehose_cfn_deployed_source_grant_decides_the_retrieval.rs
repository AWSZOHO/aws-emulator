// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one of five drivings of ONE rule, whose rows a sibling
//! already carries over a wider table.
//!
//! What it held: a CloudFormation-deployed estate of Kinesis-sourced Firehose streams whose
//! source roles are narrowed ONCE THE STREAMS ARE LIVE, with three legs differing in which
//! Kinesis Data Streams call the role is short of — each stream deploying, becoming `ACTIVE`,
//! delivering nothing and reporting `Kinesis.AccessDenied` through its destination's
//! `CloudWatchLoggingOptions`, and delivering once the grant is in force with nothing
//! recreated.
//!
//! `cfn_deployed_firehose_under_permissioned_source_stack` drives that same rule, on the same
//! six services and the same stack shape, over a SUPERSET of these legs: a role left able to
//! make the whole read, and roles narrowed to lose the records read, the shard iterator, the
//! describe, every Kinesis grant at all, and one whose grant is moved to another stream. So
//! nothing this suite asserted is unasserted now; the other members of the family pin the
//! remaining axes — `cfn_firehose_declared_source_grant_decides_the_retrieval` the role
//! declared narrow in the template, and `cfn_firehose_source_grant_forms_restore_each_retrieval`
//! the FORM the later grant takes.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget:
//! a second driving of a rule a sibling pins over a wider table is the first thing to go.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
