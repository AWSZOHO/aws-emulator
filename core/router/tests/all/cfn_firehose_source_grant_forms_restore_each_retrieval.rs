// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one of five drivings of ONE rule, whose rows its siblings
//! carry.
//!
//! What it held: a CloudFormation-deployed estate of Kinesis-sourced Firehose streams whose
//! source roles are all one retrieval call short, each repaired afterwards in a different SHAPE
//! of grant — a second inline policy beside the declared one, a managed policy attached to the
//! role, the declared inline policy restated — under either spelling of the Amazon S3
//! destination.
//!
//! The rule it drove is pinned by the siblings it names itself:
//! `firehose_source_grant_is_every_policy_the_role_carries` holds that the permissions in force
//! on a source role are what its policies say TOGETHER, read at each attempt, over a row per
//! Kinesis call the role may be short of, with the repair put BESIDE the role's existing policy
//! and nothing recreated; and `cfn_firehose_declared_source_grant_decides_the_retrieval` holds
//! the stack-deployed end of it — a template that declares the narrow role, a stack that still
//! reaches `CREATE_COMPLETE`, the `Kinesis.AccessDenied` event under the destination's
//! `CloudWatchLoggingOptions`, and the retrieval repaired in place. That a MANAGED policy of the
//! account grants what an embedded one grants is IAM's own rule, held by that service's suites
//! rather than by a sixth driving of this one.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a further driving
//! of a rule its siblings already pin is the first thing to go.
