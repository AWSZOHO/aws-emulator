// SPDX-License-Identifier: CC0-1.0

//! WHO produced an answer of this service, as every answer of it states: `Server: AmazonS3`.
//!
//! "`Server`: The name of the server that created the response" (Amazon S3 API Reference,
//! *Common Response Headers*) — one of the headers S3 publishes as carried by EVERY response,
//! beside the `x-amz-request-id` / `x-amz-id-2` pair ([`crate::state::request_ids`]), and the
//! name Amazon S3 states there is the fixed `AmazonS3`. Nothing in it is a value of the request
//! or of the moment: it names the service that answered, which is this one whatever the answer
//! says — an object's bytes, a listing, a refusal, an answer from a surface no modelled
//! operation is bound to.
//!
//! It is what a client, a cache or a log pipeline reads to tell an answer this service produced
//! from one produced by something in front of it: a content delivery network forwards the
//! origin's own `Server` to the viewer and names ITSELF in that header only on the answers it
//! generated instead of asking the origin, so an answer that states no name at all cannot be
//! attributed to either.
//!
//! One module, so every response path of this service states the name once and states the same
//! one.

use ::aws_smithy_runtime_api::http::Response as RtResponse;

/// The response header naming the software that produced an answer (RFC 9110 §10.2.4), which
/// S3 publishes among its common response headers.
pub const SERVER_HEADER: &str = "server";

/// The name Amazon S3 states in it.
pub const AMAZON_S3: &str = "AmazonS3";

/// Name this service as the server that produced `response`.
///
/// INSERTED rather than appended, so an answer that passed through more than one of this
/// service's response paths still names one server. The value is fixed text a header value
/// always admits, so the insert cannot fail; a map that refused it would leave the answer
/// unnamed rather than turn a served request into a transport failure.
pub fn names_amazon_s3(response: &mut RtResponse) {
    let _ = response
        .headers_mut()
        .try_insert(SERVER_HEADER, AMAZON_S3.to_string());
}

/// [`names_amazon_s3`] for the response paths that pass a response along by value.
pub fn naming_amazon_s3(mut response: RtResponse) -> RtResponse {
    names_amazon_s3(&mut response);
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    use ::aws_smithy_runtime_api::http::StatusCode;
    use ::aws_smithy_types::body::SdkBody;

    /// Whatever the answer is, it names this service once — and a name a response already
    /// carries is replaced rather than joined by a second one.
    #[test]
    fn every_answer_names_amazon_s3_once() {
        // The rows differ along what the answer IS: a served document, a served body-less
        // answer, a refusal, and an answer something already named a server on.
        let cases: [(&str, u16, SdkBody, Option<&str>); 4] = [
            ("a served document", 200, SdkBody::from("<Listing/>"), None),
            ("a body-less answer", 204, SdkBody::empty(), None),
            ("a refusal", 403, SdkBody::from("<Error/>"), None),
            (
                "an answer already naming a server",
                200,
                SdkBody::empty(),
                Some("someone-else"),
            ),
        ];
        for (case, status, body, already) in cases {
            let status = StatusCode::try_from(status).expect("the case states a usable status");
            let mut response = RtResponse::new(status, body);
            if let Some(already) = already {
                let _ = response
                    .headers_mut()
                    .try_insert(SERVER_HEADER, already.to_string());
            }
            names_amazon_s3(&mut response);
            let named: Vec<&str> = response.headers().get_all(SERVER_HEADER).collect();
            assert_eq!(
                named,
                vec![AMAZON_S3],
                "case {case:?}: expected the answer to name {AMAZON_S3:?} once, got {named:?}"
            );
        }
    }
}
