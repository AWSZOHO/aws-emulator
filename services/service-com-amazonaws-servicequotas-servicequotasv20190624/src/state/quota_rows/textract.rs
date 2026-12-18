// SPDX-License-Identifier: CC0-1.0

//! Amazon Textract's published default-quota catalog.

use super::*;

/// One Amazon Textract API THROTTLE-LIMIT quota: `<api> throttle limit in transactions
/// per second`, the most calls of that one operation the service serves per second.
///
/// Textract publishes a throttle limit for each of its API operations, and every member
/// of such a row but the operation's own name and the limit is the same across the class:
/// the `QuotaName` is the operation's name followed by `throttle limit in transactions
/// per second`, the limit is counted in the countable `None` unit, the window is one
/// second, and AWS publishes the row as adjustable. Those are the quota's PUBLISHED
/// members, so one constructor fills them and two rows of the class cannot drift apart.
///
/// The per-second LIMIT is not a fact of the class: it belongs to the one operation the
/// row is published for, so it is passed per row and a row whose own limit no source
/// available here states is left unpublished rather than filled in from a neighbour's.
///
/// SOURCE: the recorded default-quota listing of `textract`, which states this name form,
/// this one-second window and the limit of each row below. No sentence of this service's
/// own is among the data available here, so these rows publish no `Description` rather
/// than one worded here.
fn textract_throttle_limit(api_name: &str, transactions_per_second: f64) -> QuotaRow {
    quota(
        format!("{api_name} throttle limit in transactions per second"),
        transactions_per_second,
    )
    .period(1, "SECOND")
}

/// Amazon Textract's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `textract` service code (what `aws
/// service-quotas list-aws-default-service-quotas --service-code textract` reports, which
/// is the "Quotas" page of the Amazon Textract Developer Guide), and the recorded
/// default-quota listing of that code for which `QuotaCode` names which operation's
/// throttle limit and what that limit is.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The rest of
/// that listing's codes name no operation this catalog can cite — Textract publishes one
/// throttle row per API operation and the code is the only thing that says which operation
/// a row is for — so they are left to the default-quota-set gap rather than bound to an
/// operation guessed at here.
pub(in crate::state) fn textract_quotas() -> Vec<QuotaRow> {
    vec![
        // The LENDING-ANALYSIS read, published under the code the recorded listing states
        // the operation and the limit of.
        textract_throttle_limit("GetLendingAnalysis", 25.0).code("L-78993479"),
        // The asynchronous TEXT-DETECTION start, published under the code that listing
        // states the operation, the one-second window and the limit of.
        textract_throttle_limit("StartDocumentTextDetection", 50.0).code("L-AE9E2453"),
    ]
}
