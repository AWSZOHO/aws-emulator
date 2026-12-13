Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.kinesisvideomedia#AWSAcuityInletService
Issue-Commit: 6859e73d71276b1359d3c443fd960964851b2d02

# GetMedia errors carry no request-id header, though the operation's own documented error envelope names one beside the error-type header this crate already emits

_Filed: 2026-12-13T04:19:25Z_
_Operation: GetMedia | Class: error-response_

> _Note: this issue was identified against the code base at commit `6859e73d71276b1359d3c443fd960964851b2d02`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The `GetMedia` operation documentation states what an error response of a Kinesis Video Streams media API carries in ADDITION to the status and body: two HTTP headers, an error-type header and a request-id header. This crate implements only the first half.

The error-type half is implemented, and the crate cites that very documentation note to justify it: the ingest plane's `Refusal::response` inserts the error-type field quoting the note's own words, and the modelled read route's refusals are rendered by the restJson1 error renderer, which the crate's own suite reads the class off (`x-amzn-errortype`). The request-id half is implemented nowhere: there is no request-id module in this crate, no code inserts such a header on either route, and the only occurrence of the name anywhere in the crate is the quoted documentation line in the handler's own header comment. Sibling service crates in this repo carry a per-service module for exactly this header and state that the framework's restJson1 renderers write no such header, and the router inserts none either — so every `GetMedia` refusal (ClientLimitExceededException, ConnectionLimitExceededException, InvalidArgumentException, InvalidEndpointException, NotAuthorizedException, ResourceNotFoundException) and every ingest-plane refusal goes out with no id a client can report or correlate on.

The defect is the missing half of a two-part envelope the crate already implements the other half of, from one documentation sentence it already quotes.

## Evidence

Smithy, the `GetMedia` operation documentation (`smithy_query(query="doc", shape="GetMedia")`), verbatim:
  "If an error is thrown after invoking a Kinesis Video Streams media API, in addition to the HTTP status code and the response body, it includes the following pieces of information: ... <code>x-amz-ErrorType</code> HTTP header \u2013 contains a more specific error type in addition to what the HTTP status code provides. ... <code>x-amz-RequestId</code> HTTP header \u2013 if you want to report an issue to AWS, the support team can better diagnose the problem if given the Request Id."
(The same sentence is carried into the handler itself: services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/ops/get_media.rs:112-117 "x-amz-ErrorType HTTP header \u2013 contains a more specific error type ... x-amz-RequestId HTTP header \u2013 if you want to report an issue to AWS, the support team can better diagnose the problem if given the Request Id.")

The crate implements the ERROR-TYPE half of that same note, quoting it \u2014 services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/service/put_media.rs:241-249:
  "//! while the class itself is stated in the error type field, where a Kinesis Video
   //! Streams media API states \"a more specific error type in addition to what the HTTP
   //! status code provides\".
       fn response(&self) -> RtResponse {
           ...
           response.headers_mut().insert(ERROR_TYPE_FIELD, self.code);"
and the suite reads that header off a refusal \u2014 tests/all/get_media.rs:525-531:
  "fn error_code(response: &http::Response<Bytes>) -> String { response.headers().get(\"x-amzn-errortype\") ... }"

The REQUEST-ID half exists nowhere in the crate: `grep -i "x-amz-RequestId|x-amzn-requestid|request_id"` over services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice returns exactly ONE hit, the quoted doc line src/ops/get_media.rs:115. The two response builders of the crate insert only content-type and the error type (src/service/put_media.rs:655-664 `fn answer`, :244-250 `Refusal::response`), and the modelled handler returns `Ok(GetMediaOutput{..})` / `Err(GetMediaError)` with no header seam used (src/ops/get_media.rs:1465-1468, :1572-1575); src/service.rs:290-302 `override_framework_error` returns `None` and no seam adds a header.

Nothing below the crate supplies it either: services/service-com-amazonaws-batch-awsbatchv20160810/src/service/request_id_header.rs:5-9 states the framework's behaviour for this very protocol \u2014 "Every response AWS sends names the request it answered, in the `x-amzn-requestid` response header \u2014 a success as much as a failure, whichever layer rendered it ... The framework's restJson1 renderers write the document and no such header (`vendor/` is read-only), so this module reports it." \u2014 and this crate has no counterpart module (src/lib.rs:10-13 declares only `ops`, `scaffolded`, `service`, `state`; `grep -i requestid core/router/src/lib.rs` -> no matches).

Test coverage: no suite of this target asserts any request-id header; the refusal suites assert only status, `x-amzn-errortype` and the message (tests/all/refusal_message_fidelity.rs, tests/all/request_rejection_wording.rs, tests/all/get_media.rs:525).

## Steps to Reproduce

1. Read the operation's documented error envelope: `smithy_query(query="doc", shape="GetMedia")` \u2014 the note lists the error-type HTTP header AND the request-id HTTP header as what an error response includes "in addition to the HTTP status code and the response body".
2. Read services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/service/put_media.rs:236-250: the crate quotes the first bullet of that note and inserts the error-type header for it.
3. grep the whole crate for a request-id header (`x-amz-RequestId`, `x-amzn-requestid`, `request_id`): the single hit is the quoted documentation line at src/ops/get_media.rs:115 \u2014 no code path sets such a header.
4. Confirm nothing below the crate adds one: services/service-com-amazonaws-batch-awsbatchv20160810/src/service/request_id_header.rs:5-9 states the restJson1 renderers write no such header (which is why that crate adds its own), and `grep -i requestid core/router/src/lib.rs` returns nothing.
5. Drive any refused GetMedia call (e.g. POST /getMedia at the announced GET_MEDIA address with `{"StreamName":"no-such-stream","StartSelector":{"StartSelectorType":"EARLIEST"}}`): the answer is 404 with `x-amzn-errortype: ResourceNotFoundException` and no request-id header at all.
