// SPDX-License-Identifier: CC0-1.0

//! The form an `IntegrationArn` an operation RESOLVES has to have, judged before
//! the integration is looked up.
//!
//! A zero-ETL integration is addressed by its ARN alone, and an ARN is not free
//! text: it is six colon-separated fields
//! (`arn:<partition>:<service>:<region>:<account>:<resource>`), each of which
//! says something about the resource named. The expressions this model publishes
//! for the two ARN members are deliberately wide — an INBOUND integration is
//! reported to its target by whichever service produced it, so the service field
//! is left open — and a value can satisfy them while naming no resource any AWS
//! service could hold: a Region field that is no Region, an account field that is
//! no account id. Such a value names no integration in ANY account rather than
//! none in this one, which is what makes it a request fault.

use super::*;

/// The modelled `@length` maximum of the ARN members that name an integration.
///
/// Source: `smithy_query(query="shape", shape="InboundIntegrationArn")` and
/// `shape="IntegrationArn"` — both declare `@length(min: 1, max: 255)`.
pub const INTEGRATION_ARN_MAX_LEN: usize = 255;

/// The resource TYPE an integration's ARN names, the prefix of its resource
/// field.
///
/// Source: the modelled `@pattern` of both ARN members
/// (`smithy_query(query="shape", shape="InboundIntegrationArn")`), which pins the
/// resource field to `integration:` followed by a 8-4-4-4-12 lower-case
/// hexadecimal identifier — the same form this service mints an identifier in
/// ([`is_minted_identifier`]).
pub const INTEGRATION_RESOURCE_TYPE: &str = "integration";

/// How many digits an account id is written with.
///
/// Source: this model's own `TargetArn` `@pattern`
/// (`smithy_query(query="shape", shape="TargetArn")`), which writes the account
/// field of an ARN of this service as `[0-9]{12}`.
const ACCOUNT_ID_DIGITS: usize = 12;

/// The most characters the SERVICE field of an integration ARN may hold.
///
/// The service field is a service namespace — the token a service publishes as
/// its `arnNamespace` (`smithy_query(query="service_info")` reports `redshift`
/// for this one) — and the modelled expression leaves it open because an inbound
/// integration may be produced by another service. This ceiling is the
/// emulator's own: it is far above the longest namespace AWS publishes
/// (`elasticloadbalancing`, 20 characters), so it refuses no service that exists
/// while ruling out a field that is padded text rather than a namespace.
const MAX_SERVICE_NAMESPACE_LENGTH: usize = 64;

/// What an operation answers for an `IntegrationArn` that is not the ARN of an
/// integration.
///
/// Recorded Amazon Redshift wording for this error class, and entirely fixed
/// text: it echoes nothing of the ARN the request carried, so a caller matching
/// the sentence sees the same one whatever it sent.
pub const INVALID_INTEGRATION_ARN: &str =
    "The integration ARN is not valid. Provide another ARN and try again.";

/// Whether `value` is the ARN of an integration: six well-formed ARN fields
/// ([`service_common::arn::parse`]), each within the form its own field has.
///
/// The Region field is read under the Region grammar every model's ARN pattern
/// states (`service_common::arn::region_label`), the account field as an account
/// id, the service field as a service namespace, and the resource field as
/// `integration:` and one of the identifiers this service mints
/// ([`is_minted_identifier`]). An empty Region or account field is admitted, as
/// it is wherever an ARN is read: AWS writes a partition-global or account-less
/// resource that way.
pub fn integration_arn_syntax_holds(value: &str) -> bool {
    if value.chars().count() > INTEGRATION_ARN_MAX_LEN {
        return false;
    }
    let Some(arn) = ::service_common::arn::parse(value) else {
        return false;
    };
    names_a_service(arn.vendor)
        && (arn.region.is_empty() || ::service_common::arn::region_label(arn.region).is_some())
        && (arn.account.is_empty() || names_an_account(arn.account))
        && names_an_integration(arn.resource)
}

/// Whether `field` is a service NAMESPACE: a non-empty token of lower-case
/// letters, digits and hyphens within [`MAX_SERVICE_NAMESPACE_LENGTH`], which is
/// how every service publishes the name its ARNs carry.
fn names_a_service(field: &str) -> bool {
    !field.is_empty()
        && field.len() <= MAX_SERVICE_NAMESPACE_LENGTH
        && field
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// Whether `field` is an account id: [`ACCOUNT_ID_DIGITS`] decimal digits.
fn names_an_account(field: &str) -> bool {
    field.len() == ACCOUNT_ID_DIGITS && field.bytes().all(|byte| byte.is_ascii_digit())
}

/// Whether `field` is the resource field of an integration: the resource type
/// ([`INTEGRATION_RESOURCE_TYPE`]) and then an identifier of the form this
/// service mints.
fn names_an_integration(field: &str) -> bool {
    field
        .strip_prefix(INTEGRATION_RESOURCE_TYPE)
        .and_then(|rest| rest.strip_prefix(':'))
        .is_some_and(is_minted_identifier)
}

/// Refuse an `IntegrationArn` an operation resolves, ahead of the lookup: a value
/// that is not the ARN of an integration ([`integration_arn_syntax_holds`]) is
/// answered with [`INVALID_INTEGRATION_ARN`], while one that is and resolves to
/// nothing is a missing integration ([`INTEGRATION_NOT_FOUND`]).
pub fn check_integration_arn(value: &str) -> Result<(), String> {
    if integration_arn_syntax_holds(value) {
        return Ok(());
    }
    Err(INVALID_INTEGRATION_ARN.to_string())
}
