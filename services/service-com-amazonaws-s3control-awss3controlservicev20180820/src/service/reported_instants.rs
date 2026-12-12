// SPDX-License-Identifier: CC0-1.0

//! WHERE the instant-resolution rule is applied: every response this service
//! answers.
//!
//! The rule itself — which elements a document of this service reports an
//! instant in, and the one form it reports them in — is
//! [`crate::state::reported_instants`]. This module is the seam that holds a
//! finished response to it, because the restXml serializer that renders a
//! timestamp lives in the read-only vendored tree and renders it at whatever
//! resolution the stored value carries.
//!
//! Applied to EVERY response [`crate::service::envelope::Dispatch`] answers,
//! success and failure alike: the rule reports a document that carries no
//! instant to correct as needing nothing, so a response is handed back exactly
//! as its renderer wrote it unless it reports one.

use aws_smithy_runtime_api::http::Response as RtResponse;
use aws_smithy_types::body::SdkBody;

/// `resp` with every instant its document reports rendered at the resolution
/// this service reports one ([`crate::state::reported_instants`]).
///
/// A response whose body is not in memory or is not text is handed back
/// untouched. A `content-length` the renderer stated is corrected rather than
/// left describing the document before the correction.
pub fn with_second_resolution(mut resp: RtResponse) -> RtResponse {
    let Some(body) = resp.body().bytes() else {
        return resp;
    };
    let Ok(document) = std::str::from_utf8(body) else {
        return resp;
    };
    let Some(corrected) = crate::state::reported_instants::with_second_resolution(document) else {
        return resp;
    };
    let length = corrected.len();
    *resp.body_mut() = SdkBody::from(corrected);
    // Only a response that already states its length gets the new one: a
    // renderer that left the framing to the transport keeps doing so.
    if resp.headers().get("content-length").is_some() {
        resp.headers_mut()
            .insert("content-length", length.to_string());
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_runtime_api::http::StatusCode;

    /// A response carrying `document`, as this service's protocol serializer
    /// hands one back.
    fn answered(document: &str) -> RtResponse {
        let mut resp = RtResponse::new(
            StatusCode::try_from(200u16).expect("200 is a valid status code"),
            SdkBody::from(document.to_string()),
        );
        resp.headers_mut().insert("content-type", "application/xml");
        resp
    }

    /// The document `resp` carries.
    fn document(resp: &RtResponse) -> String {
        String::from_utf8_lossy(resp.body().bytes().unwrap_or_default()).to_string()
    }

    #[test]
    fn a_response_reporting_an_instant_carries_the_corrected_document() {
        // The rows differ in what the response reports: one instant, several in
        // one document, and a document reporting none at all — which is handed
        // back byte for byte.
        let cases: [(&str, &str, &str); 3] = [
            (
                "one instant",
                "<GetAccessPointResult><CreationDate>2026-12-11T00:17:32.900228Z</CreationDate>\
                 </GetAccessPointResult>",
                "<GetAccessPointResult><CreationDate>2026-12-11T00:17:32Z</CreationDate>\
                 </GetAccessPointResult>",
            ),
            (
                "several instants",
                "<Job><CreationTime>2026-12-11T00:17:32.9Z</CreationTime>\
                 <TerminationDate>2026-12-11T00:17:35.125Z</TerminationDate></Job>",
                "<Job><CreationTime>2026-12-11T00:17:32Z</CreationTime>\
                 <TerminationDate>2026-12-11T00:17:35Z</TerminationDate></Job>",
            ),
            (
                "no instant at all",
                "<GetAccessPointPolicyResult><Policy>{}</Policy></GetAccessPointPolicyResult>",
                "<GetAccessPointPolicyResult><Policy>{}</Policy></GetAccessPointPolicyResult>",
            ),
        ];

        for (case, rendered, expected) in cases {
            let answer = with_second_resolution(answered(rendered));
            assert_eq!(
                document(&answer),
                expected,
                "case {case:?}: expected the corrected document, got {:?}",
                document(&answer)
            );
            // Every other header the renderer wrote is left as it wrote it.
            assert_eq!(
                answer.headers().get("content-type"),
                Some("application/xml"),
                "case {case:?}: expected the renderer's media type to survive, got {:?}",
                answer.headers().get("content-type")
            );
        }
    }

    #[test]
    fn a_corrected_response_states_the_length_it_has() {
        let rendered = "<Job><CreationTime>2026-12-11T00:17:32.900228Z</CreationTime></Job>";
        let mut resp = answered(rendered);
        resp.headers_mut()
            .insert("content-length", rendered.len().to_string());
        let answer = with_second_resolution(resp);
        assert_eq!(
            answer.headers().get("content-length"),
            Some(document(&answer).len().to_string().as_str()),
            "expected the stated length to be the corrected document's, got {:?} for {:?}",
            answer.headers().get("content-length"),
            document(&answer)
        );
    }

    #[test]
    fn a_response_that_states_no_length_is_given_none() {
        let answer = with_second_resolution(answered(
            "<Job><CreationTime>2026-12-11T00:17:32.900228Z</CreationTime></Job>",
        ));
        assert_eq!(
            answer.headers().get("content-length"),
            None,
            "expected a response that left the framing to the transport to keep doing so, \
             got {:?}",
            answer.headers().get("content-length")
        );
    }
}
