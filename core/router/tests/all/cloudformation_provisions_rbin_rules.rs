// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the ROUTER's smoke test of an `AWS::Rbin::Rule` declaration,
//! whose every row the OWNING crate already carries.
//!
//! What it held: one retention rule declared by a stack, deployed into Recycle Bin's own
//! control plane, published by the stack and taken away with it. It mounted CloudFormation and
//! Recycle Bin on one engine itself rather than through `core/router/src/lib.rs`, which is the
//! same assembly the CloudFormation crate's own harness makes — and that crate's suite
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/\
//! rbin_rule_provisioning.rs` drives the same rule over a SUPERSET of these rows: the resource
//! types a rule may name, each type's published retention bound, the selections a rule may
//! carry, every published return value, both template spellings, the declared and propagated
//! tags, a changed declaration reaching the rule in place, the delete that releases it, and the
//! refusal the owning service answers for a period a type does not support. So nothing this file
//! asserted is unasserted now.
//!
//! It is retired because this crate's one integration-test target links every service crate of
//! the workspace, and the x86-64 release refuses to link a binary whose code reaches further
//! than the limit the merge gate measures — a binary that does not link blocks every release. A
//! second driving of a rule the owning crate pins over a wider table is the first thing to go.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change able to delete a file should delete it.
