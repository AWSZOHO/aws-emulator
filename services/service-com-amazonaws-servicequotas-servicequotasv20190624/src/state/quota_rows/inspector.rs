// SPDX-License-Identifier: CC0-1.0

//! Amazon Inspector Classic's published default-quota catalog.

use super::*;

/// Amazon Inspector Classic's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `inspector` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code inspector` reports),
/// and the recorded default-quota listing of that code for which `QuotaCode` each quota is
/// published under, the name AWS words it with, its limit and the sentence published under
/// it.
///
/// Every row is published under the `L-` code AWS mints for it, in the order that listing
/// publishes them: the assessment RUNS of the account, the instances of the runs that are
/// in progress, and the assessment TEMPLATES and TARGETS the account holds. All four are
/// counts of a plane of the account in a Region, which is the shape this service publishes
/// its whole catalog in, and its sentences word that plane as `per account per region`: the
/// first two as what the account may CREATE there, the TEMPLATE and TARGET planes as what it
/// may HOLD there at any given time.
pub(in crate::state) fn inspector_quotas() -> Vec<QuotaRow> {
    // The TEMPLATE and TARGET planes, whose published sentence counts what the account may
    // HOLD AT ANY GIVEN TIME rather than what it may create over its life: one constructor
    // for the class, with the counted phrase of the row in it.
    //
    // SOURCE: the recorded default-quota listing of this service code, which words both rows
    // as exactly this sentence around that plane's own counted phrase.
    let held_plane = |code: &str, name: &str, counted: &str, value: f64| {
        quota(name, value).code(code).describe(&format!(
            "The maximum number of {counted} that you can have at any given time per account \
             per region."
        ))
    };
    vec![
        quota("Assessment runs", 50_000.0)
            .code("L-12943E2F")
            .describe(
                "The maximum number of assessment runs that you can create per account per \
                 region. You can have multiple assessment runs happening at the same time as \
                 long as the assessment targets used for these runs do not contain \
                 overlapping EC2 instances.",
            ),
        quota("Instances in running assessments", 500.0)
            .code("L-6750F872")
            .describe(
                "The maximum number of EC2 instances that can be included across all running \
                 assessments per account per region.",
            ),
        held_plane(
            "L-7A3AEC10",
            "Assessment Templates",
            "assessment templates",
            500.0,
        ),
        held_plane(
            "L-E1AFB5F4",
            "Assessment Targets",
            "assessment targets",
            50.0,
        ),
    ]
}
