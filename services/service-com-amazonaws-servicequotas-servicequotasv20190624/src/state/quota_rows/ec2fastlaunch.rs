// SPDX-License-Identifier: CC0-1.0

//! EC2 Fast Launch's published default-quota catalog.

use super::*;

/// EC2 Fast Launch's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `ec2fastlaunch` service code, which
/// states the `QuotaCode` the quota is published under, the name AWS words it with, its
/// limit, its unit and its adjustability.
///
/// The row is published under the `L-` code AWS mints for it. The sentence AWS publishes
/// under that code is not among the data available here, so the row carries none rather than
/// one worded here (see the module header), and the other quotas this service's listing
/// carries — the ones under a code whose published name and limit no source available here
/// states — are left to the default-quota-set gap rather than published under a guessed
/// fact: a code identifies ONE quota, so a row whose own published facts this catalog cannot
/// cite is not published at all.
pub(in crate::state) fn ec2fastlaunch_quotas() -> Vec<QuotaRow> {
    vec![
        // The CONCURRENCY plane of the feature: how many instances its pre-provisioning
        // launches at once, published as adjustable.
        quota("Parallel instance launches", 40.0).code("L-DC79B53E"),
    ]
}
