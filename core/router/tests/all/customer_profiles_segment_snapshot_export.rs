// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! The Customer Profiles segment-snapshot export — the file a `CreateSegmentSnapshot` writes
//! into this emulator's own Amazon S3, and the refusal of a role this account's IAM answers
//! that the service cannot assume — is pinned in the owning service's own crate, at
//! `services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/tests/all/segment_snapshot_export.rs`,
//! which mounts Customer Profiles, IAM and Amazon S3 on one engine and drives them over the
//! same router.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite that needs
//! three services, all of them reachable from the owning crate's own test target, spends none
//! of that budget there.
