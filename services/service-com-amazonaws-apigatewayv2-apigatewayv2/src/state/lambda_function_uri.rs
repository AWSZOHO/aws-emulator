// SPDX-License-Identifier: CC0-1.0

//! The FUNCTION an `IntegrationUri` or an `AuthorizerUri` names: the one reading of that
//! value, and the two documented spellings it resolves.
//!
//! A module of its own under [`crate::state`], because this is the rule TWO things depend on
//! and neither owns. The DATA PLANE addresses the function it invokes by it
//! (`crate::service::invoke::lambda`, which re-exports both items here so a hop names them
//! where it makes one), and the CONTROL PLANE reads it to decide what an integration's
//! configuration means: a Lambda integration's responses are selected on the function's error
//! message rather than on a status, so what a response KEY may be follows from this same
//! reading ([`super::integration_response_key`]). A writer that read it any other way could
//! store a configuration the data plane would not serve.
//!
//! It is NOT the rule a quick-create `Target` is held to ([`super::target_names_a_function`]):
//! that member admits "a function ARN" and nothing else, while a URI names its function in
//! either spelling.

/// The `aws.api#service$arnNamespace` a function ARN carries, which is what
/// [`::service_common::arn::region_of`] matches an integration's or an authorizer's URI
/// against.
const LAMBDA_ARN_VENDOR: &str = "lambda";

/// The path form an `AuthorizerUri` names a function with: "arn:aws:apigateway:{region}:
/// lambda:path/2015-03-31/functions/{function-arn}/invocations" — the function ARN is
/// EMBEDDED in that path, so the ARN is read out of the value wherever in it it sits.
/// A function ARN carries no `/`, so the wrapper's own path segments end it.
const ARN_PATH_SEPARATOR: char = '/';

/// The function one hop addresses: the ARN to invoke, and the Region whose Lambda endpoint
/// the call is made to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionTarget {
    /// The function ARN, qualified exactly as the api's record names it — a version or
    /// alias suffix included, since `Invoke` resolves the qualifier the ARN carries.
    pub arn: String,
    /// The Region of that ARN, which is the endpoint the invocation is addressed to.
    pub region: String,
}

/// The function `uri` names, or `None` when it names none.
///
/// Both documented spellings resolve, because both reach the data plane: an HTTP api's
/// `AWS_PROXY` integration carries the function ARN itself, and an authorizer — and a
/// WebSocket api's integration — carries it inside the
/// `arn:aws:apigateway:…:lambda:path/…/functions/{arn}/invocations` wrapper. The ARN is found
/// by its OWN fields rather than by stripping a wrapper — the first `arn:` whose service field
/// is `lambda` — so a wrapper spelled any other way resolves the same function.
///
/// The Region is read through [`::service_common::arn::region_of`], the tree's one owner of
/// that rule, which reports the field only when it is a Region LABEL: the value ends up in
/// the authority of the endpoint the invocation is addressed to, so a field carrying
/// anything else names no endpoint and the URI addresses nothing.
pub fn function_target(uri: &str) -> Option<FunctionTarget> {
    let candidate = uri
        .match_indices("arn:")
        .map(|(start, _)| &uri[start..])
        .find_map(|rest| {
            let arn = rest.split(ARN_PATH_SEPARATOR).next()?;
            (::service_common::arn::vendor(arn) == Some(LAMBDA_ARN_VENDOR)).then_some(arn)
        })?;
    let region = ::service_common::arn::region_of(candidate, LAMBDA_ARN_VENDOR)?;
    Some(FunctionTarget {
        arn: candidate.to_string(),
        region: region.to_string(),
    })
}
