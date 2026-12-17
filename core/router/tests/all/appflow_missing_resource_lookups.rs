// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests,
//! `services/service-com-amazonaws-appflow-sandstoneconfigurationservicelambda/tests/all/missing_resource_lookups.rs`.
//!
//! What it read is Amazon AppFlow's own rule — every resource name a request carries is
//! resolved against the account's store before the request is served — with the one object
//! store standing only as the fixture a flow definition's Amazon S3 locations are resolved
//! against, which that crate's own test target already mounts beside this service. Every row,
//! and the wire each of them drives, moved across unchanged.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
