// SPDX-License-Identifier: CC0-1.0

//! Whether this service can ASSUME the IAM role a caller-owned storage location names.
//!
//! An operation handed an `S3Location` of the caller's own — `CreateBuild`, `CreateScript` and
//! `UpdateScript` — does not read those files as the caller: it reads them acting as the role
//! the location names, "an IAM role that allows Amazon GameLift Servers to access the S3
//! bucket" (`S3Location$RoleArn`). A role whose trust policy does not let this service assume
//! it is therefore a location this service can never read, which is why such a request is
//! refused where it is served rather than recorded as a resource whose files can never be
//! ingested.
//!
//! The reading itself is NOT written here: it is
//! [`::service_common::iam_role::held_role_is_unassumable`], the tree's one reading of whether
//! IAM answered that it holds a role whose stored trust document withholds the assume from a
//! service principal — so this service and every other one asked about the same document answer
//! alike, over the one in-process `iam:GetRole` that reading is grounded in. What this module
//! holds is only what is this service's own: WHICH principal the trust has to admit, WHICH
//! member carries the role, and the SENTENCE the refusal is worded with.
//!
//! The recorded behaviour this follows serves a request naming a role IAM holds nothing under,
//! so the held-role reading is the one taken: a build whose role was provisioned out of band is
//! created, while a role this account's IAM does hold is judged by the document IAM reported for
//! it — which is why a held role carrying no document, or one carrying a document that is no
//! policy, is refused as well: that document is what IAM answered about the role, and it carries
//! no grant to act on. Nothing is refused on evidence this emulator does not have — no IAM to
//! ask, a value naming no role of this account, and an answer that could not be read at all let
//! the request go ahead.

use crate::ops::types::S3Location;

/// The service principal a caller-owned storage location's role has to trust for this service
/// to read the files at that location, as a trust document names one.
pub const SERVICE_PRINCIPAL: &str = "gamelift.amazonaws.com";

/// What the service answers when the role a caller-owned storage location names cannot be
/// assumed by this service — the message of the modelled `InvalidRequestException` ("one or
/// more parameter values in the request are invalid").
///
/// Fixed text in its entirety: the refusal states that the assume failed and that it failed for
/// want of access, and names neither the role nor the principal, so it carries no request- or
/// state-derived part at all.
pub const ROLE_NOT_ASSUMABLE_MESSAGE: &str = "GameLift cannot assume the role, access denied";

/// Whether the role `location` names is one this service is held back from assuming, i.e.
/// whether a request naming that location is refused with [`ROLE_NOT_ASSUMABLE_MESSAGE`].
///
/// `true` only when IAM answered that it holds that role and the trust document it reported for
/// it does not admit [`SERVICE_PRINCIPAL`]; a role IAM holds nothing under, an emulator with no
/// IAM to ask, an answer that could not be read, and a location naming no role at all all answer
/// `false` (see the module docs).
pub async fn storage_location_role_is_unassumable(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    location: &S3Location,
) -> bool {
    let Some(role_arn) = location.role_arn.as_deref() else {
        return false;
    };
    ::service_common::iam_role::held_role_is_unassumable(ctx, region, role_arn, SERVICE_PRINCIPAL)
        .await
}
