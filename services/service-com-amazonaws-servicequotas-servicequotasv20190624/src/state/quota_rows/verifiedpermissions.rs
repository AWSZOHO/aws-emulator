// SPDX-License-Identifier: CC0-1.0

//! Amazon Verified Permissions' published default-quota catalog.

use super::*;

/// One Amazon Verified Permissions API REQUEST-RATE quota: `<api> requests per second per
/// Region per policy store`, the most requests to that one operation the service serves
/// for one policy store.
///
/// Verified Permissions publishes a rate quota for each of its API operations, and every
/// member of such a row but the operation's own name and the limit is the same across the
/// class: the `QuotaName` is the operation's name followed by the plane the rate is
/// counted on — per second, per Region, per policy store — and the limit is counted in the
/// countable `None` unit. Those are the quota's PUBLISHED members, so one constructor fills
/// them and two rows of the class cannot drift apart.
///
/// The per-second LIMIT is not a fact of the class: it belongs to the one operation the
/// row is published for, so it is passed per row and a row whose own limit no source
/// available here states is left unpublished rather than filled in from a neighbour's.
///
/// THE SENTENCE IS THE ONE MEMBER NO SOURCE AVAILABLE HERE STATES. The recorded listing
/// states that the row below publishes one, and a row that published none would make a
/// quota AWS describes look undescribed, so it carries its own counted phrase worded as the
/// catalogs that word a rate this way word it ([`maximum_number_phrase`], with no closing
/// stop) — a choice of this catalog rather than a published fact, marked here and replaced
/// the moment the row's own sentence can be sourced, which is why the suites that pin this
/// row assert nothing about it.
///
/// SOURCE: the recorded default-quota listing of `verifiedpermissions`, which states this
/// name form, the row below's own rate and its adjustability. No window of this service's
/// own is among the data available here, so the rows publish none rather than one worded
/// here.
fn verified_permissions_request_rate(api_name: &str, requests_per_second: f64) -> QuotaRow {
    let counted = format!("{api_name} requests per second per Region per policy store");
    quota(counted.clone(), requests_per_second).describe(&maximum_number_phrase(&counted))
}

/// Amazon Verified Permissions' published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `verifiedpermissions` service code
/// (what `aws service-quotas list-aws-default-service-quotas --service-code
/// verifiedpermissions` reports, which is the "Quotas" page of the Amazon Verified
/// Permissions User Guide), and the recorded default-quota listing of that code for which
/// `QuotaCode` names which operation's rate and what that rate is.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The rest of
/// that listing's codes name no operation this catalog can cite — the service publishes
/// one rate row per API operation and the code is the only thing that says which operation
/// a row is for — so they are left to the default-quota-set gap rather than bound to an
/// operation guessed at here.
pub(in crate::state) fn verified_permissions_quotas() -> Vec<QuotaRow> {
    vec![
        // The IDENTITY-SOURCE delete, published under the code the recorded listing states
        // the operation and the rate of.
        verified_permissions_request_rate("DeleteIdentitySource", 1.0).code("L-38A7DE67"),
    ]
}
