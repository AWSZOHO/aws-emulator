// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the rule that a create whose input names a resource of ANOTHER service resolves
//! that resource against the owning service before it persists anything — GuardDuty's
//! `CreatePublishingDestination` resolving its `destinationArn` against Amazon S3 — and so
//! needed two of the service crates this crate's one integration-test target links, whose
//! compiled code has to stay inside the link budget.
//!
//! That rule now runs, unchanged and over the same two services on one engine, in the
//! GuardDuty crate's own test target, which links those two crates alone, at
//! `services/service-com-amazonaws-guardduty-guarddutyapiservice/tests/all/publishing_destination_resource.rs`.
