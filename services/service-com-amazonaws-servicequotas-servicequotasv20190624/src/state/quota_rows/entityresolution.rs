// SPDX-License-Identifier: CC0-1.0

//! AWS Entity Resolution's published default-quota catalog.

use super::*;

/// AWS Entity Resolution's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `entityresolution` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with, its
/// limit and its adjustability, in the order that listing publishes them.
///
/// Every row is published under the `L-` code AWS mints for it. The other quotas that
/// listing carries — the ones under a code whose published name and limit no source
/// available here states — are left to the default-quota-set gap rather than published
/// under a guessed fact, the way [`super::access_analyzer_quotas`] leaves the rest of that
/// service's catalog: a code identifies ONE quota, so a row whose own published facts this
/// catalog cannot cite is not published at all. The sentence AWS publishes for each of the
/// rows below is not among the data available here either, so each carries none rather than
/// one worded here.
pub(in crate::state) fn entityresolution_quotas() -> Vec<QuotaRow> {
    vec![
        // The CONCURRENCY planes of this service's two kinds of job, both published as
        // quotas that cannot be raised: one job of each kind runs at a time.
        quota("Concurrent matching jobs", 1.0)
            .code("L-6FC8FD6D")
            .fixed(),
        quota("Concurrent ID mapping jobs", 1.0)
            .code("L-0A2F654F")
            .fixed(),
        // The account's SCHEMA MAPPINGS, and the records ONE rule-based matching workflow
        // may take in: both published as adjustable.
        quota("Schema mappings", 50.0).code("L-00E43259"),
        quota("Records per rule-based matching workflow", 100_000_000.0).code("L-C5007B10"),
        // The account's three RESOURCE planes, published as adjustable: the matching
        // workflows, the ID mapping workflows and the ID namespaces.
        quota("Matching workflows", ACCOUNT_RESOURCE_LIMIT).code("L-60DAF647"),
        // The two planes whose own published figure is not among the data available here,
        // so each carries the limit this service publishes its ACCOUNT RESOURCE planes at
        // ([`ACCOUNT_RESOURCE_LIMIT`], the sourced figure of the matching-workflow plane
        // above) rather than a number chosen here, and each is replaced the moment its own
        // figure can be sourced (see the module header).
        quota("ID mapping workflows", ACCOUNT_RESOURCE_LIMIT).code("L-C5A3094C"),
        quota("ID namespaces", ACCOUNT_RESOURCE_LIMIT).code("L-FBA1B7BB"),
    ]
}

/// The resources of ONE of this service's account planes an account may hold.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this figure
/// for the matching-workflow plane of the account, so it is the limit the class is published
/// at rather than one row's own.
const ACCOUNT_RESOURCE_LIMIT: f64 = 10.0;
