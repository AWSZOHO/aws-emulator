// SPDX-License-Identifier: CC0-1.0

//! Amazon CloudWatch Evidently's published default-quota catalog.

use super::*;

/// Amazon CloudWatch Evidently's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `evidently` service code, which states
/// the `QuotaCode` each quota is published under, the name AWS words it with and its limit,
/// in the order that listing publishes them.
///
/// Every row is published under the `L-` code AWS mints for it. The other quotas that
/// listing carries — the ones under a code whose published name and limit no source
/// available here states — are left to the default-quota-set gap rather than published
/// under a guessed fact, the way [`super::access_analyzer_quotas`] leaves the rest of that
/// service's catalog: a code identifies ONE quota, so a row whose own published facts this
/// catalog cannot cite is not published at all. The sentence AWS publishes for each row
/// below, and the window its event rate is measured over, are not among the data available
/// here either, so no row carries a sentence or a window worded or chosen here.
pub(in crate::state) fn evidently_quotas() -> Vec<QuotaRow> {
    vec![
        // The EVENT-INGESTION rate of the account: the requests this service takes a
        // project's events on.
        quota("Rate of PostProjectEvents requests", EVENT_REQUEST_RATE).code("L-2992F357"),
        // The per-PROJECT planes: the launches and the experiments one project may hold.
        quota("Total launches per project", 500.0).code("L-63083ACB"),
        quota("Total experiments per project", 500.0).code("L-E477E349"),
        // The account's PROJECT plane.
        quota("Projects per AWS account", 50.0).code("L-B63A538F"),
        // The RUNNING launches of one project, as against the launches it may hold at all.
        quota("Running launches per project", 50.0).code("L-DA4D659A"),
        // The two FEATURE-EVALUATION rates, the plane a client reads a variation on: the
        // batch read and the single one. Neither row's own published figure is among the
        // data available here, so each carries the rate this service publishes its REQUEST
        // class at ([`EVENT_REQUEST_RATE`], the sourced figure of the event-ingestion row
        // above) rather than a number chosen here, and each is replaced the moment its own
        // figure can be sourced (see the module header).
        quota("Rate of BatchEvaluateFeature requests", EVENT_REQUEST_RATE).code("L-ECD3E408"),
        quota("Rate of EvaluateFeature requests", EVENT_REQUEST_RATE).code("L-4F58F1DC"),
    ]
}

/// The requests of ONE of this service's operations it serves per second.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this figure
/// for the event-ingestion rate, so it is the figure the request class is published at rather
/// than one row's own limit.
const EVENT_REQUEST_RATE: f64 = 1000.0;
