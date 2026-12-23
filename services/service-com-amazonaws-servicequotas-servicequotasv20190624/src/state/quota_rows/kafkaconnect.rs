// SPDX-License-Identifier: CC0-1.0

//! Managed Streaming for Kafka Connect's published default-quota catalog.

use super::*;

/// Managed Streaming for Kafka Connect's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `kafkaconnect` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code kafkaconnect` reports),
/// and the recorded default-quota listing of that code for which `QuotaCode` publishes which
/// plane, the name AWS words it with, its limit, its `Unit` and its adjustability — every row
/// of this catalog is a count published with `Unit` `None` and as adjustable.
///
/// Three rows, in the order that listing publishes them: the CUSTOM PLUGIN plane of the
/// Region, the WORKER CONFIGURATION plane of the Region — both published with the sentence
/// that listing states for the pair, which closes the per-Region plane with what the caller
/// may create in it — and the CONNECT WORKER plane, whose own published sentence that listing
/// also states: it is the row that spells out that a connector with auto scaling turned on
/// counts its configured maximum rather than the workers in use.
pub(in crate::state) fn kafkaconnect_quotas() -> Vec<QuotaRow> {
    // The two PLANE rows of the Region a caller CREATES: one constructor for the class, with
    // the counted phrase of the row in it.
    //
    // SOURCE: the recorded default-quota listing of this service code, which words the custom
    // plugin and worker configuration planes as exactly this sentence around that plane's own
    // counted phrase — the per-Region plane closed by what the caller may create in it.
    let plane_per_region = |code: &str, name: &str, counted: &str, limit: f64| {
        quota(name, limit).code(code).describe(&format!(
            "The maximum number of {counted} per Region that you can create."
        ))
    };
    vec![
        plane_per_region("L-F71212B3", "Maximum custom plugins", "custom plugins", 100.0),
        plane_per_region(
            "L-5BED8C47",
            "Maximum worker configurations",
            "worker configurations",
            100.0,
        ),
        quota("Maximum connect workers", 60.0)
            .code("L-C78B0952")
            .describe(
                "The maximum number of connect workers per Region. If a connector has \
                 auto-scaling turned on, the maximum number of workers configured counts \
                 towards quota usage instead of the number of connect workers in use at a \
                 given time.",
            ),
    ]
}
