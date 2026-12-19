// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite whose two rules the OWNING crate pins on the same
//! assembly.
//!
//! What it held: `CreateCapacityProvider` resolves the operator role its `PermissionsConfig`
//! names against this account's IAM records before it writes and refuses the create with
//! `InvalidParameterValueException` (HTTP 400), persisting nothing, when IAM answers that the
//! role is one this service cannot manage compute as — no record under the name the ARN
//! carries, a trust policy that withholds the assume, or a policy set that withholds the EC2
//! reads of the VPC configuration — and, ahead of that, a role ARN of ANOTHER account refused
//! `AccessDeniedException` (HTTP 403) with the fixed cross-account pass sentence.
//!
//! Both rules are pinned by the owning crate's own suites, which mount IAM beside Lambda on
//! one engine exactly as `core/router/src/lib.rs` mounts them and create every role through
//! IAM's own `CreateRole`, `PutRolePolicy` and `AttachRolePolicy`:
//! `services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/capacity_provider_operator_role.rs`
//! carries the assume half and the cross-account pass (whether IAM holds the role at all, what
//! its trust policy says, whose account and which partition the ARN names, and the complement
//! with no IAM mounted), and `.../capacity_provider_operator_role_permissions.rs` the
//! permissions half over where the grant comes from and how a policy set falls short. That
//! first suite's own header names this file as the cross-service driving of the same readings.
//! So nothing this suite asserted is unasserted now.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget: a
//! second driving of a rule the owning crate pins over a wider table is the first thing to go.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
