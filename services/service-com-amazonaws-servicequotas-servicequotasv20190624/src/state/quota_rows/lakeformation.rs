// SPDX-License-Identifier: CC0-1.0

//! AWS Lake Formation's published default-quota catalog.

use super::*;

/// AWS Lake Formation's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `lakeformation` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code lakeformation`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode`
/// publishes which quota, the name AWS words it with, its limit, its `Unit` (`None` for every
/// row of this catalog) and its adjustability (every row of this catalog is published as
/// adjustable).
///
/// The rows this catalog publishes are the ones that evidence binds to a code: the LENGTH a
/// registered path may have (`L-3D55E97C`), the REGISTERED PATHS of the account
/// (`L-B0A837CA`), the DATA LAKE ADMINISTRATORS of the account (`L-3E3798DF`, the plane this
/// catalog once published under a descriptive stand-in and now publishes under AWS's own
/// code), the LF-TAGS of the account (`L-F165AF61`) and the VALUES one LF-Tag may carry
/// (`L-47097528`). The rest of this service's published catalog names no code this catalog
/// can cite for the quota it publishes, so it is left to the default-quota-set gap rather
/// than published under a code this catalog would be guessing at.
pub(in crate::state) fn lakeformation_quotas() -> Vec<QuotaRow> {
    // Every row of this catalog carries a published sentence the evidence behind this catalog
    // leaves withheld, so each is described in the wording of its CLASS — the most of a thing
    // the account, or one LF-Tag, may carry — built once here with the counted phrase of the
    // row: a choice of this catalog rather than a published fact, replaced the moment the
    // row's own sentence can be sourced.
    let described = |code: &str, name: &str, counted: &str, limit: f64| {
        quota(name, limit)
            .code(code)
            .describe(&format!("{}.", maximum_number_phrase(counted)))
    };
    vec![
        described(
            "L-3D55E97C",
            "Length of a path that can be registered",
            "characters in a path that can be registered with Lake Formation",
            700.0,
        ),
        described(
            "L-B0A837CA",
            "Number of registered paths",
            "paths that can be registered in an account in the current Region",
            10_000.0,
        ),
        described(
            "L-3E3798DF",
            "Number of data lake administrators",
            "data lake administrators that can be defined in an account in the current Region",
            30.0,
        ),
        described(
            "L-F165AF61",
            "Number of lf tag per account",
            "LF-Tags that can be created in an account in the current Region",
            1000.0,
        ),
        // The values one LF-Tag may carry. The evidence behind this catalog states the quota
        // this code publishes but no figure of its own for it, so the row carries the limit of
        // its own CLASS — the figure this service publishes for the LF-Tag plane itself,
        // `L-F165AF61` above — rather than a number chosen here, and it is replaced the moment
        // its own figure can be sourced.
        described(
            "L-47097528",
            "Number of tag values per lf tag",
            "values that can be defined for one LF-Tag",
            1000.0,
        ),
    ]
}
