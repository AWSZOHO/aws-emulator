// SPDX-License-Identifier: CC0-1.0

//! The shapes more than one operation reaches that carry a `@timestampFormat("date-time")`
//! member, whose schema and codec the vendored derive cannot express.
//!
//! WHY THIS MODULE EXISTS. `#[smithy_macros::smithy(shape = ...)]` never puts
//! `@timestampFormat` on a member schema, and the member schema's own format is the single
//! thing the JSON codec reads to decide a timestamp's rendering, so a derived `date-time`
//! member goes onto this service's restJson1 wire as a bare epoch NUMBER instead of the
//! modelled RFC 3339 string — see `crate::service::types_local::date_time_wire`, which
//! holds the macros that emit what the derive emits plus that one chain call. The three
//! shapes below are the shapes of [`super`] that have such a member, so each is declared
//! here against those macros rather than against the derive.
//!
//! A part of [`super`], which holds the shapes more than one operation reaches: the parent
//! re-exports everything declared here, so every path that named one of these still
//! resolves. `tests/all/timestamp_wire_form.rs` pins the wire form these declarations
//! carry, on the wire and on the schema, so it fails if a regeneration of the parent
//! re-emits one of them from the derive.

#![allow(unused_imports)]

use super::*;

/// `ConfigurationPolicyAssociationSummary`. Its schema and codec come from
/// [`crate::securityhub_schema_and_codec!`] rather than
/// `#[smithy_macros::smithy(shape = ...)]` because `UpdatedAt` targets `Timestamp`, which
/// carries `@timestampFormat("date-time")` (`smithy_query(query="shape",
/// shape="ConfigurationPolicyAssociationSummary")`), and the derive does not put that trait
/// on a member schema.
///
/// The member list below is the model's, member for member: same shape ids, same wire
/// names, same order, same shape types.
#[derive(Debug, Clone, Default)]
pub struct ConfigurationPolicyAssociationSummary {
    pub configuration_policy_id: Option<String>,
    pub target_id: Option<String>,
    pub target_type: Option<String>,
    pub association_type: Option<String>,
    pub updated_at: Option<::aws_smithy_types::DateTime>,
    pub association_status: Option<String>,
    pub association_status_message: Option<String>,
}

crate::securityhub_schema_and_codec!(
    ConfigurationPolicyAssociationSummary,
    CONFIGURATION_POLICY_ASSOCIATION_SUMMARY_SCHEMA,
    "com.amazonaws.securityhub#ConfigurationPolicyAssociationSummary",
    "com.amazonaws.securityhub",
    "ConfigurationPolicyAssociationSummary",
    (
        M_CONFIGURATION_POLICY_ID,
        configuration_policy_id,
        "ConfigurationPolicyId",
        0,
        opt,
        string
    ),
    (M_TARGET_ID, target_id, "TargetId", 1, opt, string),
    (M_TARGET_TYPE, target_type, "TargetType", 2, opt, string),
    (
        M_ASSOCIATION_TYPE,
        association_type,
        "AssociationType",
        3,
        opt,
        string
    ),
    (M_UPDATED_AT, updated_at, "UpdatedAt", 4, opt, date_time),
    (
        M_ASSOCIATION_STATUS,
        association_status,
        "AssociationStatus",
        5,
        opt,
        string
    ),
    (
        M_ASSOCIATION_STATUS_MESSAGE,
        association_status_message,
        "AssociationStatusMessage",
        6,
        opt,
        string
    ),
);

/// `Invitation`. Its schema and codec come from [`crate::securityhub_schema_and_codec!`]
/// for the reason stated above: `InvitedAt` targets `Timestamp`, which carries
/// `@timestampFormat("date-time")` (`smithy_query(query="shape", shape="Invitation")`).
#[derive(Debug, Clone, Default)]
pub struct Invitation {
    pub account_id: Option<String>,
    pub invitation_id: Option<String>,
    pub invited_at: Option<::aws_smithy_types::DateTime>,
    pub member_status: Option<String>,
}

crate::securityhub_schema_and_codec!(
    Invitation,
    INVITATION_SCHEMA,
    "com.amazonaws.securityhub#Invitation",
    "com.amazonaws.securityhub",
    "Invitation",
    (M_ACCOUNT_ID, account_id, "AccountId", 0, opt, string),
    (M_INVITATION_ID, invitation_id, "InvitationId", 1, opt, string),
    (M_INVITED_AT, invited_at, "InvitedAt", 2, opt, date_time),
    (M_MEMBER_STATUS, member_status, "MemberStatus", 3, opt, string),
);

/// `Member`. Its schema and codec come from [`crate::securityhub_schema_and_codec!`] for
/// the reason stated above: `InvitedAt` and `UpdatedAt` target `Timestamp`, which carries
/// `@timestampFormat("date-time")` (`smithy_query(query="shape", shape="Member")`).
#[derive(Debug, Clone, Default)]
pub struct Member {
    pub account_id: Option<String>,
    pub email: Option<String>,
    pub master_id: Option<String>,
    pub administrator_id: Option<String>,
    pub member_status: Option<String>,
    pub invited_at: Option<::aws_smithy_types::DateTime>,
    pub updated_at: Option<::aws_smithy_types::DateTime>,
}

crate::securityhub_schema_and_codec!(
    Member,
    MEMBER_SCHEMA,
    "com.amazonaws.securityhub#Member",
    "com.amazonaws.securityhub",
    "Member",
    (M_ACCOUNT_ID, account_id, "AccountId", 0, opt, string),
    (M_EMAIL, email, "Email", 1, opt, string),
    (M_MASTER_ID, master_id, "MasterId", 2, opt, string),
    (
        M_ADMINISTRATOR_ID,
        administrator_id,
        "AdministratorId",
        3,
        opt,
        string
    ),
    (M_MEMBER_STATUS, member_status, "MemberStatus", 4, opt, string),
    (M_INVITED_AT, invited_at, "InvitedAt", 5, opt, date_time),
    (M_UPDATED_AT, updated_at, "UpdatedAt", 6, opt, date_time),
);
