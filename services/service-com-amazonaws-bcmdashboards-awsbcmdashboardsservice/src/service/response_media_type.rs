// SPDX-License-Identifier: CC0-1.0

//! The media type this service's responses are announced under — there is ONE.
//!
//! The model declares `aws.protocols#awsJson1_0`
//! (`smithy_query(query="service_info",model_path="services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json")`),
//! which implies `application/x-amz-json-1.0`, and that is what the recorded wire of this
//! service carries on every answer — the successes of its dashboard, scheduled-report,
//! resource-policy and resource-tagging operations, the errors their handlers raise about
//! stored state, the refusals that report the REQUEST itself as invalid, and the responses
//! rendered in front of the service entirely (an unroutable request, a transport-level
//! failure, the authentication refusal). The framework's own renderers stamp exactly that
//! value, so no response of this service is re-announced and no seam here changes one.
//!
//! The REQUEST side is untouched by it: the media type a caller sends is never re-read,
//! requests route by `X-Amz-Target: AWSBCMDashboardsService.<Operation>`, and the awsJson
//! `1.0` and `1.1` codecs are the same JSON over the same body, so a call sent under either
//! one reads byte for byte.
//!
//! This module states only the value, named once so the suites that pin it over the wire
//! (`tests/all/response_media_type.rs` across the layers that answer, and
//! `tests/all/shared_media_type_rule.rs` across the media type the request announced) read
//! the service's own statement of it rather than a string of their own.

/// The media type every response of this service announces: the one the model's protocol
/// trait implies, spelled by [`service_common::response_media_type`] so this service and
/// every other one on that wire name the same value.
pub const ANNOUNCED_MEDIA_TYPE: &str = service_common::response_media_type::AWS_JSON_1_0;
