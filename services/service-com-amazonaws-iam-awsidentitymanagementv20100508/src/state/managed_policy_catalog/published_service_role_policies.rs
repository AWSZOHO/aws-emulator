// SPDX-License-Identifier: CC0-1.0

//! The table AWS-managed policies filed under the two paths AWS keeps a service's own role
//! policies at — `/aws-service-role/` and `/service-role/` — are added to once their published
//! data is known, kept beside [`super::published_policies`] because one source file may not
//! hold the whole catalog and these two paths are what the catalog grows along.
//!
//! It is EMPTY today, and that is the point of it being separate and documented: AWS publishes
//! policies under both paths that [`PUBLISHED_POLICIES`] does not carry, and an entry belongs
//! here only WITH the data AWS publishes for that ARN — its `PolicyId`, the version it is
//! currently published at, and the instants it was published and last revised. Those are
//! account-independent facts of the ARN that a client resolves a policy by, pins a version
//! from, or correlates an inventory against; a value this project has not read, written into
//! an entry to make the ARN resolve, answers every one of those reads with a wrong id or a
//! wrong version under a 200 — which is worse for that client than the `NoSuchEntityException`
//! an ARN the catalog does not carry is answered with today, and is why no such entry is
//! carried here.
//!
//! Filling it is therefore one policy at a time, as the published data for that policy becomes
//! available: add the entry in its ARN's place in the table, and the merge in [`super`] puts it
//! into the catalog's own ascending run of ARNs.

use super::*;

/// The AWS-managed policies carried here: the ones AWS files under `/aws-service-role/` and
/// `/service-role/` whose published data this project holds and
/// [`PUBLISHED_POLICIES`] does not already carry, ordered by ARN.
///
/// SOURCE for an entry added here: the AWS Managed Policy Reference ("AWS managed policies",
/// IAM User Guide) and the per-service pages it links, which publish each policy's path,
/// friendly name, id, current default version and publication history. What an entry carries
/// and why is documented once, on [`PUBLISHED_POLICIES`]; nothing is carried here on any other
/// terms. See this module's header for why it is empty.
pub(super) const PUBLISHED_SERVICE_ROLE_POLICIES: &[AwsManagedPolicy] = &[];
