// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one of five drivings of ONE rule, whose rows its siblings
//! carry.
//!
//! What it held: a CloudFormation stack of Kinesis-sourced Firehose streams whose source roles
//! are narrowed once the streams are live — legs losing the records read, the shard iterator,
//! the describe, every Kinesis grant at all, and one whose grant is moved to another stream —
//! each stream deploying and stabilizing, then reporting `Kinesis.AccessDenied` through its
//! destination's `CloudWatchLoggingOptions` at its next attempt.
//!
//! The rule it drove is pinned by the siblings it names itself:
//! `firehose_source_grant_is_every_policy_the_role_carries` narrows a live stream's role to one
//! call short of the read, a row per Kinesis call, and holds that what a retrieval may do is
//! decided by the permissions in force AT THE ATTEMPT, with the refusal reported as that fixed
//! error code in the destination's log stream and the records it never took still in the source;
//! `cfn_firehose_declared_source_grant_decides_the_retrieval` holds the stack-deployed end — the
//! estate deploys to `CREATE_COMPLETE` with its outputs resolved while a role withholds a later
//! call, and delivers once the grant is in force with nothing recreated; and
//! `firehose_create_resolves_its_configuration` tables what the create itself resolves.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a further driving
//! of a rule its siblings already pin is the first thing to go.
