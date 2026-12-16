// SPDX-License-Identifier: CC0-1.0

//! Amazon CloudWatch Evidently's published default-quota catalog.

use super::*;

/// The sentence this service publishes for a REQUEST-RATE plane, with the operation it
/// bounds named in it and the plane — the rate a caller may keep up, or the burst beside it
/// — worded as this service words it.
///
/// SOURCE: the recorded default-quota listing of this service code, which words the burst
/// plane of its batch feature evaluation as exactly this sentence around that operation's
/// own name. The sentence the SUSTAINED rows are published with is not among the data
/// available here, so those rows carry this class form without the burst phrase — marked at
/// each of them — and are replaced the moment their own sentence can be sourced (see the
/// module header).
fn request_rate_description(api_name: &str, in_a_burst: bool) -> String {
    let plane = if in_a_burst { " in one burst" } else { "" };
    format!(
        "The maximum number of {api_name} requests per second (RPS) that you can send{plane} \
         in this account in the current Region."
    )
}

/// The sentence this service publishes for a plane counted on ONE PROJECT, with what the
/// plane counts named in it.
///
/// SOURCE: the recorded default-quota listing of this service code, which words the FEATURE
/// plane of a project as exactly this sentence around that plane's own counted phrase. It is
/// the form of the class; the sentence published under the codes of the TOTAL and RUNNING
/// planes is not among the data available here, so those rows carry this form around the
/// plane their own name states — marked at each of them — and are replaced the moment their
/// own sentence can be sourced (see the module header).
fn per_project_description(counted: &str) -> String {
    format!("The maximum number of {counted} you can have per project.")
}

/// Amazon CloudWatch Evidently's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `evidently` service code, which states
/// the `QuotaCode` each quota is published under, the name AWS words it with, its limit and
/// the sentences its classes are published with, in the order that listing publishes them.
///
/// Every row is published under the `L-` code AWS mints for it. The other quotas that
/// listing carries — the ones under a code whose published name and limit no source
/// available here states — are left to the default-quota-set gap rather than published
/// under a guessed fact, the way [`super::access_analyzer_quotas`] leaves the rest of that
/// service's catalog: a code identifies ONE quota, so a row whose own published facts this
/// catalog cannot cite is not published at all.
pub(in crate::state) fn evidently_quotas() -> Vec<QuotaRow> {
    vec![
        // The EVENT-INGESTION rate of the account: the requests this service takes a
        // project's events on, with the class sentence its own code's wording is not sourced
        // for.
        quota("Rate of PostProjectEvents requests", EVENT_REQUEST_RATE)
            .code("L-2992F357")
            .describe(&request_rate_description("PostProjectEvents", false)),
        // The per-PROJECT planes: the launches, the experiments and the features one project
        // may hold. Only the FEATURE plane's sentence is sourced; the two TOTAL rows carry
        // the class form around the plane their own name states.
        quota("Total launches per project", 500.0)
            .code("L-63083ACB")
            .describe(&per_project_description("total launches")),
        quota("Total experiments per project", 500.0)
            .code("L-E477E349")
            .describe(&per_project_description("total experiments")),
        quota("Features per project", 100.0)
            .code("L-E6200B63")
            .describe(&per_project_description("features")),
        // The account's PROJECT plane, which this service words as a plane of the account
        // rather than of a project.
        quota("Projects per AWS account", 50.0)
            .code("L-B63A538F")
            .describe("The maximum number of projects you can have in this account."),
        // The RUNNING launches and the RUNNING experiments of one project, as against the
        // launches and experiments it may hold at all, each with the class form of the
        // per-project sentence around the plane its own name states. The running-experiment
        // plane's own published figure is not among the data available here either, so it
        // carries the figure this service publishes its RUNNING planes at
        // ([`RUNNING_PER_PROJECT`], the sourced figure of the running-launch plane beside it)
        // rather than a number chosen here, and it is replaced the moment its own figure can
        // be sourced (see the module header).
        quota("Running launches per project", RUNNING_PER_PROJECT)
            .code("L-DA4D659A")
            .describe(&per_project_description("running launches")),
        quota("Running experiments per project", RUNNING_PER_PROJECT)
            .code("L-738C873C")
            .describe(&per_project_description("running experiments")),
        // The two FEATURE-EVALUATION planes, the plane a client reads a variation on: the
        // BURST allowance of the batch read, whose limit and sentence this code's own
        // recorded row states, and the rate of the single one, which carries the class form
        // of that sentence without the burst phrase.
        quota("Rate of BatchEvaluateFeature requests", 50.0)
            .code("L-ECD3E408")
            .describe(&request_rate_description("BatchEvaluateFeature", true)),
        quota("Rate of EvaluateFeature requests", EVENT_REQUEST_RATE)
            .code("L-4F58F1DC")
            .describe(&request_rate_description("EvaluateFeature", false)),
    ]
}

/// The requests of ONE of this service's operations it serves per second.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this figure
/// for the event-ingestion rate and for the single-feature evaluation rate alike, so it is
/// the figure this service publishes a sustained request rate at.
const EVENT_REQUEST_RATE: f64 = 1000.0;

/// The resources of ONE of this service's RUNNING planes a project may hold at once.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this figure
/// for the running-launch plane of a project, so it is the limit the class is published at
/// rather than one row's own.
const RUNNING_PER_PROJECT: f64 = 50.0;
