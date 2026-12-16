// SPDX-License-Identifier: CC0-1.0

//! Amazon Interactive Video Service Chat's published default-quota catalog.

use super::*;

/// One Amazon IVS Chat API REQUEST-RATE quota: `Rate of <api> requests`, the most requests to
/// that one operation the service accepts in an account in a Region each second.
///
/// Every member of such a row but the operation's own name and the limit is the same across
/// the class — the `QuotaName` names the operation the rate is of, the window is one second,
/// the rate is published as adjustable, and the `Description` names the throttled operation —
/// so one constructor fills them and two rows of the class cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of `ivschat` for the code, the name form, the
/// adjustability and the one-second window of the row this catalog publishes of this class,
/// and for its limit. That listing leaves the sentence published under the code withheld, so
/// the row carries the sentence of its own CLASS as a per-operation rate is worded, which is
/// this catalog's wording rather than a published fact and is replaced the moment the text can
/// be sourced.
fn ivschat_request_rate(code: &str, api_name: &str, requests_per_second: f64) -> QuotaRow {
    quota(format!("Rate of {api_name} requests"), requests_per_second)
        .code(code)
        .period(1, "SECOND")
        .describe(&format!(
            "The maximum number of {api_name} requests that can be made in an account in the \
             current Region each second."
        ))
}

/// The sentence this catalog publishes for an Amazon IVS Chat plane the account may CREATE in
/// a Region: the counted-plane form around that plane's own phrase.
///
/// The rows of this class carry a published sentence that the evidence behind this catalog
/// leaves withheld, so they are described in the wording of their class — built once here, so
/// two rows of it cannot drift apart — rather than each in a wording of its own. It is this
/// catalog's choice rather than a published fact, and such a row is replaced the moment its
/// own text can be sourced.
fn ivschat_created_plane(counted: &str) -> String {
    format!(
        "{} that can be created in an account in the current Region.",
        maximum_number_phrase(counted)
    )
}

/// Amazon Interactive Video Service Chat's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `ivschat` service code (what `aws
/// service-quotas list-aws-default-service-quotas --service-code ivschat` reports), and the
/// recorded default-quota listing of that code for which `QuotaCode` publishes which quota,
/// the name AWS words it with, its limit, its `Unit`, its adjustability and the window it is
/// published over.
///
/// The rows this catalog publishes are the ones that evidence binds to a code: the
/// `DisconnectUser` request rate (`L-0CF8D910`), the chat-ROOM plane of the account
/// (`L-85B84D18`), the MESSAGE REVIEW HANDLER timeout (`L-12580D29`, the one row of this
/// catalog published in `Milliseconds` rather than as a count, and published as not
/// adjustable) and the LOGGING CONFIGURATION plane of the account (`L-F87B0F22`). The rest of
/// this service's published catalog names no code this catalog can cite for the quota it
/// publishes, so it is left to the default-quota-set gap rather than published under a code
/// this catalog would be guessing at.
pub(in crate::state) fn ivschat_quotas() -> Vec<QuotaRow> {
    vec![
        ivschat_request_rate("L-0CF8D910", "DisconnectUser", 100.0),
        quota("Rooms", 50_000.0)
            .code("L-85B84D18")
            .describe(&ivschat_created_plane("chat rooms")),
        // The handler timeout: a DURATION rather than a count, so it is published in
        // milliseconds and carries neither the created-plane sentence nor a window, at the
        // limit and the adjustability the recorded listing states for this code.
        quota("Message review handler timeout period", 200.0)
            .code("L-12580D29")
            .unit("Milliseconds")
            .fixed()
            .describe(
                "The maximum time, in milliseconds, that a message review handler may take to \
                 respond before the handler's fallback result is applied to the message.",
            ),
        quota("Logging Configurations", 10.0)
            .code("L-F87B0F22")
            .describe(&ivschat_created_plane("logging configurations")),
    ]
}
