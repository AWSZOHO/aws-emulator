// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of a rule the OWNING crate pins, kept because
//! `automod` declares one module per `.rs` file under `tests/all/` and this target refuses a
//! file it cannot declare.
//!
//! It drove `StartExportTask` over WHERE an export role's grant lives (an inline policy, an
//! attached managed policy, no policy at all) crossed with WHICH destination the request names,
//! and with the spellings `KmsKeyId` publishes. That table is pinned by the crate that OWNS the
//! operation, over the same four services on ONE engine — it mounts Amazon S3, IAM and AWS KMS
//! beside Amazon RDS "exactly as the assembled router mounts them":
//!
//! * `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/export_role_bucket_scope.rs` —
//!   the same axis, named there as its own: the grant written in an inline policy, in an
//!   attached managed policy and absent altogether, against another bucket that exists and
//!   against the one the role is granted on, with the granted export as the control.
//! * `.../tests/all/export_key_reference_forms_precede_the_source.rs` and
//!   `.../tests/all/export_destination_access.rs` — the spellings `KmsKeyId` admits, which one
//!   key is selected by and which one sentence names identically.
//! * `.../tests/all/export_destination_access.rs` — the destination's own policy, and the roles
//!   IAM resolves nothing for.
//!
//! The axis that is NOT the owning crate's stays where it belongs:
//! `crate::rds_s3_export_grant_on_an_authenticating_router` drives the same decision on a router
//! that VERIFIES every signature, which is the configuration the emulator serves traffic in and
//! which no crate-local suite reaches.
//!
//! Why it is empty: this one integration-test target links every service crate of the workspace,
//! and the x86-64 release refuses to link a binary whose code reaches further than the limit the
//! merge gate measures — a binary that does not link blocks every release. A second driving of a
//! rule the owning crate already pins, needing only services that crate's own tests mount, is the
//! first thing to go. The file is left without items because this fixer's tool set can write a
//! file but not remove one; the next change to touch this directory should delete it.
