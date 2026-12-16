// SPDX-License-Identifier: CC0-1.0

//! EC2 Fast Launch's published default-quota catalog.

use super::*;

/// EC2 Fast Launch's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `ec2fastlaunch` service code, which
/// states the `QuotaCode` the quota is published under, the name AWS words it with, its
/// limit, its unit, its adjustability and the sentence AWS publishes under that code.
///
/// The row is published under the `L-` code AWS mints for it. The other quotas this
/// service's listing carries — the ones under a code whose published name and limit no
/// source available here states — are left to the default-quota-set gap rather than
/// published under a guessed fact: a code identifies ONE quota, so a row whose own
/// published facts this catalog cannot cite is not published at all.
pub(in crate::state) fn ec2fastlaunch_quotas() -> Vec<QuotaRow> {
    vec![
        // The CONCURRENCY plane of the feature: how many instances its pre-provisioning
        // launches at once, published as adjustable, with the sentence the recorded listing
        // states under this code — which names the feature, what the number bounds and the
        // guide page that documents it.
        quota("Parallel instance launches", 40.0)
            .code("L-DC79B53E")
            .describe(
                "A setting that you configure for the EC2 Fast Launch feature that defines the \
                 maximum number of Windows instances it can launch at the same time to create \
                 pre-provisioned snapshots in the owner\u{2019}s account in the current Region. For \
                 more information, see \
                 https://docs.aws.amazon.com/AWSEC2/latest/WindowsGuide/win-ami-config-fast-launch.html",
            ),
    ]
}
