// SPDX-License-Identifier: CC0-1.0

//! Amazon Elastic VMware Service's published default-quota catalog.

use super::*;

/// Amazon Elastic VMware Service's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `evs` service code, which states the
/// `QuotaCode` each of these two quotas is published under, the name AWS words it with, its
/// limit and its adjustability, in the order that listing publishes them.
///
/// Both rows are published under the `L-` code AWS mints for them: the hosts ONE environment
/// may hold, and the environments the account may hold. The sentence AWS publishes under each
/// code, and the `AWS/Usage` series each row's usage is read from with the window those
/// counts are published over, are not among the data available here — a usage series is
/// identified by the dimension VALUES a client queries it with, so a series named here would
/// select no data at all — and the rows therefore carry neither rather than members worded or
/// chosen here (see the module header).
pub(in crate::state) fn evs_quotas() -> Vec<QuotaRow> {
    vec![
        // The HOST plane of ONE environment, and the ENVIRONMENT plane of the account.
        quota("Host count per EVS environment", 5.0).code("L-96A49955"),
        quota("Environment count per AWS account", 3.0).code("L-27E780D9"),
    ]
}
