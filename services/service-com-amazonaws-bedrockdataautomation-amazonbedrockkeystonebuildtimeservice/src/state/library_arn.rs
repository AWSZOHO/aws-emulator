// SPDX-License-Identifier: CC0-1.0

//! Which `DataAutomationLibraryArn` this service ADMITS: the check every operation that
//! resolves one takes on its input, before it looks the library up.
//!
//! RULE. A `libraryArn` addresses a library of the endpoint the request reached, so an ARN
//! that is well formed (the modelled `DataAutomationLibraryArn` `@pattern` admits it) but
//! names a Region OTHER than the one the request was signed for addresses nothing this
//! endpoint can serve. That is a fact about the INPUT rather than about the store, so it is
//! refused with the modelled `ValidationException` (HTTP 400,
//! `smithy_query(query="operation",operation="GetDataAutomationLibrary")` lists it beside
//! `ResourceNotFoundException` at 404) and [`WRONG_REGION_MESSAGE`], decided BEFORE the
//! lookup — never answered as a resource that happens to be missing, which a client reads as
//! "create it, or treat it as deleted" and retries.
//!
//! The check is on the REGION alone. The partition and the account field are read where this
//! service already reads them (`super::names_account_owned_resource` tells an ARN of this
//! account's resources from an AWS-owned one), and the resource id is the modelled pattern's
//! business; nothing else about the value is re-judged here.
//!
//! It covers the `libraryArn` of every operation that resolves one — the library's own read,
//! update and delete, the ingestion-job surface underneath it
//! (`/data-automation-libraries/{libraryArn}/…`), and the one bound in a request BODY, the
//! project listing's `libraryFilter` — so one input member has one admission rule wherever it
//! is bound, whether the model binds it to the URI or to a filter structure. The other
//! resource families of this service each word their
//! own refusal for an ARN that resolves to nothing
//! ([`super::BLUEPRINT_ARN_NOT_FOUND_MESSAGE`], [`super::PROJECT_ARN_NOT_FOUND_MESSAGE`],
//! the tagging surface's `<Kind> <resourceARN> does not exist`), each as its own recording
//! words it, so none of them is reworded from here.

use crate::ops::types::ValidationException;

/// What this service answers for a `libraryArn` naming another Region.
///
/// RECORDED behaviour, and entirely FIXED text: the sentence names no member, interpolates
/// neither the ARN nor either Region, and reads nothing from state — so it is spelled here
/// once and never formatted.
pub const WRONG_REGION_MESSAGE: &str = "The provided ARN is invalid for the service region";

/// Whether `library_arn` names a library of a Region OTHER than the one `ctx`'s request was
/// signed for.
///
/// The Region compared against is the one `super::request_region` reports, which is the
/// request's Region already reduced to the label grammar every ARN this service MINTS
/// carries in that field — so an ARN this service handed out is always admitted by the
/// endpoint it was minted at.
///
/// `false` for a value that is no ARN of this service's namespace at all: such a value is
/// the modelled `@pattern`'s business, and the framework's constraint walk has already
/// refused it before any handler ran.
#[must_use]
pub fn names_another_region(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    library_arn: &str,
) -> bool {
    let Some(parsed) = ::service_common::arn::parse_of(library_arn, super::ARN_SERVICE) else {
        return false;
    };
    parsed.region != super::request_region(ctx)
}

/// The refusal an operation answers for a `libraryArn` this endpoint does not admit, or
/// `None` for one it does.
///
/// Returned as the modelled shape rather than as a response, so each operation lifts it into
/// its OWN error channel — the channel is per operation, the rule and the words are not.
/// The refusal carries no `fieldList`: the sentence names no member, so an entry invented
/// here would report one the service does not.
#[must_use]
pub fn region_refusal(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    library_arn: &str,
) -> Option<ValidationException> {
    names_another_region(ctx, library_arn).then(|| ValidationException {
        message: Some(WRONG_REGION_MESSAGE.to_string()),
        field_list: None,
    })
}
