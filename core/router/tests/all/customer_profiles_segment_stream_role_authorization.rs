// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! The destination role a Customer Profiles segment-stream association names — judged against
//! this account's own IAM records, with Amazon Kinesis holding the destination — is pinned in
//! the owning service's own crate, at
//! `services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/tests/all/segment_stream_role_authorization.rs`,
//! which mounts Customer Profiles, IAM and Amazon Kinesis on one engine and drives them over
//! the same router, row for row and assertion for assertion.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite whose
//! three services are all reachable from the owning crate's own test target spends none of
//! that budget there.
