// SPDX-License-Identifier: CC0-1.0

//! The ONE media type this service's responses are announced under.
//!
//! The model declares `aws.protocols#awsJson1_0`
//! (`smithy_query(query="service_info",model_path="services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json")`),
//! and under AWS JSON 1.0 every response — a success, a modelled client error, a server
//! error — carries `Content-Type: application/x-amz-json-1.0`. The framework's own
//! renderers stamp exactly that, so this service re-announces nothing: there is no seam in
//! [`crate::service`] that touches the header, and every layer that can answer (a handler,
//! the request validator, the routing failure, the transport failure, the authentication
//! refusal) announces the same value.
//!
//! This module exists to name that value once, with its source, so the suites that pin it
//! over the wire (`tests/all/response_media_type.rs`, `tests/all/shared_media_type_rule.rs`)
//! read the service's own statement of it rather than a string spelled in a test.
//!
//! The REQUEST side is a separate question: the media type a caller sends is never re-read,
//! requests route by `X-Amz-Target: AWSBCMDashboardsService.<Operation>`, and the awsJson
//! `1.0` and `1.1` codecs are the same JSON over the same body, so a call sent under either
//! one reads byte for byte.

/// The media type the model's protocol trait implies, and therefore the media type every
/// response of this service announces.
pub const RESPONSE_MEDIA_TYPE: &str = ::service_common::response_media_type::AWS_JSON_1_0;
