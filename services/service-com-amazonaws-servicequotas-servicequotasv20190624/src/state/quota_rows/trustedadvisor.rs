// SPDX-License-Identifier: CC0-1.0

//! AWS Trusted Advisor's published default-quota catalog.

use super::*;

/// The `AWS/Usage` display name CloudWatch publishes AWS Trusted Advisor's call counts
/// under, which is the `Service` dimension of every metered row of this catalog.
///
/// The recorded default-quota listing of `trustedadvisor` states that its rate rows ARE
/// metered by their operation's `AWS/Usage` call count, but no source available here states
/// the display name that series is published under, so the catalog publishes the service's
/// own display name — the value a `GetMetricData` query would name it by. That is a choice
/// of this catalog rather than a published fact, marked here, and it is replaced the moment
/// the dimension value can be sourced.
const TRUSTED_ADVISOR_USAGE_SERVICE: &str = "AWS Trusted Advisor";

/// One AWS Trusted Advisor API REQUEST-RATE quota: `Rate of <api> API requests`, the most
/// requests to that one operation the service serves per second.
///
/// Trusted Advisor publishes a rate quota for each of its API operations, and every member
/// of such a row but the operation's own name and the limit is the same across the class:
/// the `QuotaName` names the operation whose requests the rate throttles, the limit is
/// counted in the countable `None` unit, the window is one second, AWS publishes the row as
/// NOT adjustable, the usage metric is that operation's `AWS/Usage` `CallCount`
/// ([`call_count_metric`]), and the `Description` is the sentence this name form is
/// published with ([`api_rate_description`], the one construction of that sentence in this
/// catalog). Those are the quota's PUBLISHED members, so one constructor fills them and two
/// rows of the class cannot drift apart.
///
/// The sentence and the metric's `Service` dimension are the two members of the row no
/// source available here states: the row carries the sentence of its own CLASS as the
/// services that publish this name form word it, and the service's own display name for the
/// dimension ([`TRUSTED_ADVISOR_USAGE_SERVICE`]), each marked where it is built and each
/// replaced the moment the row's own can be sourced.
///
/// The per-second LIMIT is not a fact of the class: it belongs to the one operation the
/// row is published for, so it is passed per row and a row whose own limit no source
/// available here states is left unpublished rather than filled in from a neighbour's.
///
/// SOURCE: the recorded default-quota listing of `trustedadvisor`, which states this name
/// form, this one-second window, this adjustability, the call count the row is metered by
/// and the row below's own rate.
fn trusted_advisor_request_rate(api_name: &str, requests_per_second: f64) -> QuotaRow {
    quota(
        format!("Rate of {api_name} API requests"),
        requests_per_second,
    )
    .fixed()
    .period(1, "SECOND")
    .metric(call_count_metric(TRUSTED_ADVISOR_USAGE_SERVICE, api_name))
    .describe(&api_rate_description(api_name))
}

/// AWS Trusted Advisor's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `trustedadvisor` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code trustedadvisor`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode`
/// names which operation's rate and what that rate is.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The rest of
/// that listing's codes name no operation this catalog can cite — the service publishes
/// one rate row per API operation and the code is the only thing that says which operation
/// a row is for — so they are left to the default-quota-set gap rather than bound to an
/// operation guessed at here.
pub(in crate::state) fn trusted_advisor_quotas() -> Vec<QuotaRow> {
    vec![
        // The ORGANIZATION-RECOMMENDATION listing, published under the code the recorded
        // listing states the operation, the one-second window and the rate of.
        trusted_advisor_request_rate("ListOrganizationRecommendations", 10.0).code("L-49DFB93E"),
    ]
}
