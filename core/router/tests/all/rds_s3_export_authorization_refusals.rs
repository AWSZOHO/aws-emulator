// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of rules the OWNING crate pins, kept because
//! `automod` declares one module per `.rs` file under `tests/all/` and this target refuses a
//! file it cannot declare.
//!
//! It drove `StartExportTask` for each way an export's destination or its IAM role can stop it,
//! and read what a permitted export leaves in the bucket. Every rule it read is pinned, over a
//! table at least as wide, by the crate that OWNS the operation — and over the same four
//! services on ONE engine, because that crate mounts Amazon S3, IAM and AWS KMS beside Amazon
//! RDS "exactly as the assembled router mounts them":
//!
//! * `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/rds_s3_integration.rs` —
//!   `each_documented_export_refusal_is_answered_with_its_own_code` (one row per documented
//!   refusal, each with the code AND the sentence), `a_denying_bucket_policy_refuses_the_export`,
//!   `the_missing_permissions_refusal_carries_the_service_s_own_sentence`, and
//!   `an_export_writes_its_objects_and_completes`, which reads the objects a permitted export
//!   wrote back through Amazon S3's own `ListObjectsV2`/`GetObject` and the Parquet reader.
//! * `.../tests/all/export_destination_access.rs` — the role a request names that IAM resolves
//!   NOTHING for, over the shapes such a value takes, crossed with the key spellings; and the
//!   destination's own policy deny, over the principal spellings, the call each deny covers and
//!   the resource it is scoped to, with two controls that must still be accepted.
//! * `.../tests/all/export_destination_resolution_order.rs` and
//!   `.../tests/all/export_source_resolution_order.rs` — the ORDER the conditions are answered
//!   in, which is what this suite's "first answer that stops the export" was about.
//! * `.../tests/all/export_unresolved_role_refusals.rs` and
//!   `.../tests/all/export_role_grant_refusals.rs` — the role the export principal cannot
//!   assume, and the role granted nothing on the destination.
//!
//! Why it is empty: this one integration-test target links every service crate of the workspace,
//! and the x86-64 release refuses to link a binary whose code reaches further than the limit the
//! merge gate measures — a binary that does not link blocks every release. A second driving of
//! rules the owning crate already pins, needing only services that crate's own tests mount, is
//! the first thing to go. The file is left without items because this fixer's tool set can write
//! a file but not remove one; the next change to touch this directory should delete it.
