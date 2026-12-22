// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It read Cloud Control API over a bucket Amazon S3's own API had created — that a resource
//! of a registry type resolves by the primary identifier the OWNING service holds it under,
//! whichever API created it, and is refused with the modelled `ResourceNotFoundException`
//! once that service no longer holds it. It needed no service the Cloud Control crate does not
//! already hold, and that crate's test target is rooted at an `automod` list a suite is added
//! to by adding a file, so the whole table now sits beside the sibling it overlapped:
//! `services/service-com-amazonaws-cloudcontrol-cloudapiservice/tests/all/live_s3_bucket_reads.rs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
