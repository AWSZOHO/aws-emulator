// SPDX-License-Identifier: CC0-1.0

//! AWS IoT Core Device Advisor's published default-quota catalog.

use super::*;

/// The `Description` this service publishes for a per-API REQUEST-RATE quota: the requests
/// of the operation the row names that a caller may MAKE each second.
///
/// SOURCE: the recorded default-quota listing of this service code, whose rate rows carry
/// exactly this sentence around the operation's own name — the allowance worded as one the
/// caller makes. It is fixed text around that name, so every row of the class is described
/// through this one function rather than by a sentence written out per row, and it is NOT
/// the sentence other services word the same fact with ([`api_rate_description`],
/// [`request_rate_description`]): pick the one the service's own recorded rows carry.
fn device_advisor_rate_description(api_name: &str) -> String {
    format!("The maximum number of {api_name} API requests you can make per second.")
}

/// One per-API REQUEST-RATE quota of this service: the requests of one Device Advisor
/// operation that may be made per second.
///
/// Every member of such a row but the operation's own name and the limit is the same across
/// the class — counted with the `None` unit, published as a quota that cannot be raised and
/// described by the class's own sentence ([`device_advisor_rate_description`]), which is
/// what the recorded listing of this code states for every rate row — so one constructor
/// fills them and two rows of the class cannot drift apart. The WINDOW AWS publishes these
/// rates over is not among the data available here, so the rows publish none rather than one
/// named in this file.
fn iotdeviceadvisor_api_rate(code: &str, api_name: &str, per_second: f64) -> QuotaRow {
    quota(format!("Rate of {api_name} API requests"), per_second)
        .code(code)
        .fixed()
        .describe(&device_advisor_rate_description(api_name))
}

/// One MQTT CONNECTION plane of this service: the CONNECT requests a test device may send
/// per second against one plane of the test run.
///
/// Every member of such a row but the plane it is counted on is the same across the class —
/// counted with the `None` unit, published as a quota that cannot be raised, and described
/// by the sentence that names where the requests are sent FROM and the plane they are
/// counted per — so one constructor fills them and two rows of the class cannot word the
/// same fact two ways.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes the
/// per-client-id plane under exactly that name and sentence, and the per-account plane under
/// the same name around its own plane. The per-account row's own SENTENCE is not among the
/// data available here, so it carries the wording of this class around its own plane: a
/// choice of this catalog rather than a published fact, replaced the moment that row's own
/// sentence can be sourced.
fn mqtt_connect_plane(code: &str, counted_plane: &str, per_second: f64) -> QuotaRow {
    quota(
        format!("MQTT CONNECT requests per {counted_plane}"),
        per_second,
    )
    .code(code)
    .fixed()
    .describe(&format!(
        "The maximum number of MQTT Connect requests sent from a test device per second per \
         {counted_plane}."
    ))
}

/// AWS IoT Core Device Advisor's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `iotdeviceadvisor` service code
/// (what `aws service-quotas list-aws-default-service-quotas --service-code
/// iotdeviceadvisor` reports), and the recorded default-quota listing of that code for
/// which `QuotaCode` each quota is published under, the name AWS words it with, its limit,
/// the unit it is measured in, its adjustability and the sentence published under it.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. This
/// service's catalog runs past these rows, and the rest of it names no code this catalog can
/// cite for the quota it names, so those rows are left to the default-quota-set gap rather
/// than published under a code guessed at here.
///
/// Every row of this catalog is published as a quota that cannot be raised, which is what
/// the recorded listing of this code states for them.
pub(in crate::state) fn iotdeviceadvisor_quotas() -> Vec<QuotaRow> {
    vec![
        // The READ paths of the Device Advisor API. The limit AWS publishes for the
        // suite-run listing and for the suite-definition read is not among the data
        // available here, so each carries the per-second allowance this service publishes a
        // read path at — the figure its recorded `ListTagsForResource` row states — rather
        // than a number chosen here, and each is replaced the moment its own figure can be
        // sourced.
        iotdeviceadvisor_api_rate("L-3BBA7D5E", "ListSuiteRuns", READ_RATE),
        // How long ONE test case may run before it fails, which this service publishes
        // MEASURED in seconds rather than counted — the unit the recorded listing carries
        // for it — and words as the time until the case fails.
        quota("Test case execution time", 10_800.0)
            .code("L-3F694CF6")
            .unit("Seconds")
            .fixed()
            .describe("The maximum time until a test case fails if not completed."),
        iotdeviceadvisor_api_rate("L-47C420DE", "GetSuiteDefinition", READ_RATE),
        // The DEVICES one account may have connected to a test suite at the same time,
        // counted rather than rated. The sentence AWS publishes under this code is not
        // among the data available here, and this service has no SOURCED counted row whose
        // wording the class could be taken from — every sentence it states is a rate's, a
        // connection plane's or the test-case timeout's — so the row states the plane its
        // own name counts: a choice of this catalog rather than a published fact, replaced
        // the moment the row's own sentence can be sourced.
        quota("Concurrently connected devices", 1.0)
            .code("L-814F086E")
            .fixed()
            .describe("The maximum number of concurrently connected devices."),
        // The MQTT connection planes: the CONNECT requests a test device may send per
        // second under one client id, and across the account.
        mqtt_connect_plane("L-A93693EE", "client ID", 1.0),
        iotdeviceadvisor_api_rate("L-ACC4886B", "ListTagsForResource", READ_RATE),
        mqtt_connect_plane("L-B2C37235", "account", 5.0),
        // The path that STARTS a suite run, which this service publishes at the lower
        // per-second allowance its run-starting path carries.
        iotdeviceadvisor_api_rate("L-D95868BC", "StartSuiteRun", 1.0),
    ]
}

/// The requests of one READ operation of this API that may be made per second.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes this
/// per-second allowance for the read path the evidence behind this catalog cites, so it is
/// the figure the READ class is published at rather than one row's own limit.
const READ_RATE: f64 = 10.0;
