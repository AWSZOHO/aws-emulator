// SPDX-License-Identifier: CC0-1.0

//! AWS Lake Formation's published default-quota catalog.

use super::*;

/// AWS Lake Formation's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `lakeformation` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code lakeformation`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode`
/// publishes which quota, the name AWS words it with, its limit, its `Unit` (`None` for every
/// row of this catalog), its adjustability (every row of this catalog is published as
/// adjustable) and the sentence published under it.
///
/// Seven rows: the LENGTH a registered path may have (`L-3D55E97C`), the REGISTERED PATHS
/// (`L-B0A837CA`) and the DATA LAKE ADMINISTRATORS (`L-3E3798DF`) of one catalog, the LF-TAGS
/// of the account (`L-F165AF61`), the VALUES one LF-Tag may carry (`L-47097528`), the
/// SUBFOLDERS one Amazon S3 path may have (`L-1343AC0E`) and the LF-TAG POLICIES one principal
/// may hold per resource type (`L-9F3EFFAB`). This service publishes the first three on the
/// CATALOG rather than on the account, and the LF-Tag row with no closing stop, which is the
/// text it serves under that code.
pub(in crate::state) fn lakeformation_quotas() -> Vec<QuotaRow> {
    // The two rows whose own published sentence the evidence behind this catalog leaves
    // withheld are described in the wording of its CLASS — the most of a thing one path, one
    // principal or one catalog may carry, as the sourced sentences of this catalog word it —
    // built once here with the counted phrase of the row: a choice of this catalog rather than
    // a published fact, replaced the moment the row's own sentence can be sourced.
    let described = |code: &str, name: &str, counted: &str, limit: f64| {
        quota(name, limit)
            .code(code)
            .describe(&format!("{}.", maximum_number_phrase(counted)))
    };
    vec![
        // The LENGTH of a registered path: a measure of one path rather than a count of a
        // plane, so its published sentence opens on the length itself.
        quota("Length of a path that can be registered", 700.0)
            .code("L-3D55E97C")
            .describe("The maximum length of a path that can be registered per catalog."),
        quota("Number of registered paths", 10_000.0)
            .code("L-B0A837CA")
            .describe("The maximum number of registered paths per catalog."),
        quota("Number of data lake administrators", 30.0)
            .code("L-3E3798DF")
            .describe("The maximum number of data lake administrators per catalog."),
        // The LF-Tags of the account, published with NO closing stop.
        quota("Number of lf tag per account", 1000.0)
            .code("L-F165AF61")
            .describe("The maximum number of lf tag per account"),
        // The values one LF-Tag may carry. The evidence behind this catalog states the quota
        // this code publishes and the sentence it is published under, but no figure of its own
        // for it, so the row carries the limit of its own CLASS — the figure this service
        // publishes for the LF-Tag plane itself, `L-F165AF61` above — rather than a number
        // chosen here, and it is replaced the moment its own figure can be sourced.
        quota("Number of tag values per lf tag", 1000.0)
            .code("L-47097528")
            .describe("The maximum number of tag values per lf tag."),
        // The SUBFOLDERS of one Amazon S3 path and the LF-Tag POLICIES one principal may hold
        // per resource type, at the limits the recorded listing states for the rows. Their own
        // sentences are not among the data available here, so each carries this service's
        // class wording around the plane its own name states, the subfolder plane counted on
        // the CATALOG its registered path belongs to and the policy plane published with no
        // closing stop, as this service publishes its other LF-Tag row (`L-F165AF61` above).
        described(
            "L-1343AC0E",
            "Number of subfolders in an Amazon S3 path",
            "subfolders in an Amazon S3 path per catalog",
            20.0,
        ),
        quota(
            "Number of lf tag policy per principal per resource type",
            50.0,
        )
        .code("L-9F3EFFAB")
        .describe(&maximum_number_phrase(
            "lf tag policy per principal per resource type",
        )),
    ]
}
