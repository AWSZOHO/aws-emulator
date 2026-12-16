// SPDX-License-Identifier: CC0-1.0

//! AWS Elemental Inference's published default-quota catalog.

use super::*;

/// The `Unit` this service publishes a COUNTED plane in: a count, which this service words
/// as `Count` rather than with the `None` most services publish a count under.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes both
/// its burst request-rate rows and its dictionary count in that unit. It is the unit of the
/// CLASS — this service's counted and rate planes alike — so one constant fills it and two
/// rows of the class cannot drift apart.
const ELEMENTAL_INFERENCE_COUNT_UNIT: &str = "Count";

/// The plane a burst request rate is counted on: the ACCOUNT, for the operations this
/// service throttles account-wide, or the feed, input and stream COMBINATION, for the
/// operations it throttles per stream of a feed.
const ACCOUNT_PLANE: &str = "in this account";
const FEED_INPUT_STREAM_PLANE: &str = "for each feed, input, and stream combination";

/// The sentence this service publishes for a BURST request-rate plane, with the operation
/// the burst is measured on and the plane it is counted on named in it.
///
/// SOURCE: the recorded default-quota listing of this service code, which words the burst
/// plane of its feed-lifecycle operations for the account and the burst plane of its media
/// and metadata operations for each feed, input and stream combination, in exactly this
/// sentence around that operation's own name. The two differ only in the plane they name, so
/// one constructor fills both and two rows of a plane cannot drift apart.
fn burst_rate_description(api_name: &str, counted_plane: &str) -> String {
    format!(
        "The maximum number of {api_name} requests that you can send in one burst \
         {counted_plane} in the current AWS Region."
    )
}

/// The sentence this service publishes for a COUNTED resource plane, with what the plane
/// counts and the plane it is counted on named in it.
///
/// SOURCE: the recorded default-quota listing of this service code, which words its counted
/// planes as the resources a caller may create in this account in the current Region. It is
/// the wording of the class, so one constructor fills it for every counted plane of this
/// service.
fn resource_count_description(counted: &str) -> String {
    format!(
        "The maximum number of {counted} that you can create in this account in the current \
         AWS Region."
    )
}

/// One BURST request-rate plane of this service: how many calls of ONE operation may arrive
/// at once, as against the rate a caller may keep up.
///
/// Every member of such a row but the operation's own name and the limit is the same across
/// the class — named `Request rate for <Api>, in a burst`, published in this service's
/// count unit, as a quota that cannot be raised (where the DICTIONARY count of the same
/// service is published as adjustable) and with the sentence the class is published with
/// around the operation's own name and the plane the burst is counted on — so one
/// constructor fills it and two rows of the class cannot drift apart.
fn burst_request_rate(code: &str, api_name: &str, counted_plane: &str, burst: f64) -> QuotaRow {
    quota(format!("Request rate for {api_name}, in a burst"), burst)
        .code(code)
        .unit(ELEMENTAL_INFERENCE_COUNT_UNIT)
        .fixed()
        .describe(&burst_rate_description(api_name, counted_plane))
}

/// AWS Elemental Inference's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `elemental-inference` service code,
/// which states the `QuotaCode` each of these quotas is published under, the name AWS words
/// it with, its limit, its unit, its adjustability and the sentences its classes are
/// published with, in the order that listing publishes them: the account's dictionary count
/// is published as adjustable and the burst request rates as quotas that cannot be raised.
///
/// Every row is published under the `L-` code AWS mints for it. The other quotas that
/// listing carries — the ones under a code whose published name and limit no source
/// available here states — are left to the default-quota-set gap rather than published
/// under a guessed fact, the way [`super::access_analyzer_quotas`] leaves the rest of that
/// service's catalog: a code identifies ONE quota, so a row whose own published facts this
/// catalog cannot cite is not published at all.
pub(in crate::state) fn elemental_inference_quotas() -> Vec<QuotaRow> {
    vec![
        // The burst rate of the feed-LIFECYCLE operations, counted for the account: one row
        // per operation this service throttles.
        burst_request_rate("L-108A9B78", "CreateFeed", ACCOUNT_PLANE, 30.0),
        // The DICTIONARY plane of the account: a count published in the same unit as the
        // rate planes above, and as adjustable.
        quota("Total dictionaries per account", 10.0)
            .code("L-6FCCF60B")
            .unit(ELEMENTAL_INFERENCE_COUNT_UNIT)
            .describe(&resource_count_description("dictionaries")),
        // The OUTPUT plane of ONE feed: a count published in the same unit, as a quota that
        // cannot be raised, at the limit the recorded listing states under its code.
        quota("Total outputs per feed", 30.0)
            .code("L-BD07C863")
            .unit(ELEMENTAL_INFERENCE_COUNT_UNIT)
            .fixed()
            .describe(&resource_count_description("outputs per feed")),
        // The MEDIA put and the METADATA read, the two operations this service throttles on
        // one stream of a feed rather than on the account: the same burst class, counted on
        // the feed, input and stream combination the call names. The metadata read's own
        // published sentence is not among the data available here, so it carries that class
        // form and is replaced the moment its own sentence can be sourced (see the module
        // header).
        burst_request_rate("L-311DEE9A", "PutMedia", FEED_INPUT_STREAM_PLANE, 5.0),
        burst_request_rate("L-F477E895", "DeleteFeed", ACCOUNT_PLANE, 30.0),
        // The feed DISASSOCIATION: one more operation of the account-wide burst class,
        // published under the code that listing states its name, unit, adjustability and
        // burst allowance for.
        burst_request_rate("L-E456C39C", "DisassociateFeed", ACCOUNT_PLANE, 30.0),
        burst_request_rate("L-AEBDDE2A", "GetMetadata", FEED_INPUT_STREAM_PLANE, 5.0),
    ]
}
