// SPDX-License-Identifier: CC0-1.0

//! Which timestamp members of this model declare the `date-time` form.
//!
//! # The rule
//!
//! A timestamp member whose model declares `@timestampFormat("date-time")` — on the member
//! itself or on the timestamp shape it targets — is written to, and read from, this
//! service's restJson1 wire as an RFC 3339 / ISO 8601 date-time STRING, never as the
//! epoch-seconds NUMBER the protocol defaults to. Every other timestamp member of this
//! model declares no format at all and keeps that default.
//!
//! The correction itself is NOT here: the workspace owns it once, at the protocol seam, in
//! [`service_common::date_time_json`], which [`crate::service`] takes through
//! `Service::override_protocol`. The vendored codegen attaches no member-level timestamp
//! format at all (`vendor/smithy-macros` emits no `with_timestamp_format`), and the JSON
//! codec resolves a timestamp's wire form from the member schema alone, so a member whose
//! schema the derive builds went onto the wire as a number whatever the model declared.
//!
//! # Why this model needs the SELECTIVE form
//!
//! This model declares BOTH forms. The tools, payments, evaluation and registry surfaces
//! target `DateTimestamp` or carry `@timestampFormat("date-time")` on the member, while the
//! MEMORY surface's instants (an event's `eventTimestamp`, a memory record's `createdAt`)
//! and the A/B test surface's declare no format and so are epoch seconds. So the protocol is
//! built with `DateTimeRestJson::for_members([`DATE_TIME_MEMBERS`])` rather than over every
//! format-less timestamp member.
//!
//! # Why the hand-written schemas beside it stay
//!
//! Some of this service's response shapes declare their schema and serializer by hand
//! (`crate::ops::types::date_time_wire` and the three wire modules beside it) and already
//! carry the format on the member schema. The correction never overrides a format a member
//! DOES declare, so naming those members here changes nothing about them; what it adds is
//! every member whose schema the derive builds, which is where the format was being lost.
//!
//! # The list is not trusted
//!
//! It is a transcription of the model, so the suite re-derives it from
//! `smithy-model/com-amazonaws-bedrockagentcore-amazonbedrockagentcore.json` and fails if a
//! member the model declares `date-time` on is missing from it, or if a member it declares
//! no format on is named here
//! (`tests/all/date_time_wire_form.rs::the_service_names_exactly_the_date_time_members_its_model_declares`).
//! A model update that adds such a member therefore fails that suite rather than putting an
//! instant on the wire in the wrong form.

/// Every member of this model whose effective timestamp format is `date-time`, by the
/// absolute member id its generated member schema carries
/// (`"<namespace>#<Shape>$<member>"`).
///
/// It covers both directions, because the form is the member's: the time windows a batch
/// evaluation, a recommendation and an on-demand evaluation are REQUESTED for are
/// date-time members of their inputs, so a request states one as the RFC 3339 string an SDK
/// built from this model sends.
pub const DATE_TIME_MEMBERS: &[&str] = &[
    "com.amazonaws.bedrockagentcore#AgentInsightSummary$createdAt",
    "com.amazonaws.bedrockagentcore#AgentInsightSummary$lastSeenAt",
    "com.amazonaws.bedrockagentcore#AgentInsightSummary$updatedAt",
    "com.amazonaws.bedrockagentcore#AvailableLimits$updatedAt",
    "com.amazonaws.bedrockagentcore#BatchEvaluationSummary$createdAt",
    "com.amazonaws.bedrockagentcore#BatchEvaluationSummary$updatedAt",
    "com.amazonaws.bedrockagentcore#BrowserSessionSummary$createdAt",
    "com.amazonaws.bedrockagentcore#BrowserSessionSummary$lastUpdatedAt",
    "com.amazonaws.bedrockagentcore#Capture$createdAt",
    "com.amazonaws.bedrockagentcore#Capture$updatedAt",
    "com.amazonaws.bedrockagentcore#CloudWatchLogsSourceConfig$endTime",
    "com.amazonaws.bedrockagentcore#CloudWatchLogsSourceConfig$startTime",
    "com.amazonaws.bedrockagentcore#CloudWatchLogsTraceConfig$endTime",
    "com.amazonaws.bedrockagentcore#CloudWatchLogsTraceConfig$startTime",
    "com.amazonaws.bedrockagentcore#CodeInterpreterSessionSummary$createdAt",
    "com.amazonaws.bedrockagentcore#CodeInterpreterSessionSummary$lastUpdatedAt",
    "com.amazonaws.bedrockagentcore#CreateBuyerApprovalUrlResponse$expiresAt",
    "com.amazonaws.bedrockagentcore#DatasetGenerationSummary$completedAt",
    "com.amazonaws.bedrockagentcore#DatasetGenerationSummary$createdAt",
    "com.amazonaws.bedrockagentcore#GetAgentInsightResponse$createdAt",
    "com.amazonaws.bedrockagentcore#GetAgentInsightResponse$lastSeenAt",
    "com.amazonaws.bedrockagentcore#GetAgentInsightResponse$updatedAt",
    "com.amazonaws.bedrockagentcore#GetBatchEvaluationResponse$createdAt",
    "com.amazonaws.bedrockagentcore#GetBatchEvaluationResponse$updatedAt",
    "com.amazonaws.bedrockagentcore#GetBrowserSessionResponse$createdAt",
    "com.amazonaws.bedrockagentcore#GetBrowserSessionResponse$lastUpdatedAt",
    "com.amazonaws.bedrockagentcore#GetCodeInterpreterSessionResponse$createdAt",
    "com.amazonaws.bedrockagentcore#GetDatasetGenerationResponse$completedAt",
    "com.amazonaws.bedrockagentcore#GetDatasetGenerationResponse$createdAt",
    "com.amazonaws.bedrockagentcore#GetDatasetGenerationResponse$updatedAt",
    "com.amazonaws.bedrockagentcore#GetRecommendationResponse$createdAt",
    "com.amazonaws.bedrockagentcore#GetRecommendationResponse$updatedAt",
    "com.amazonaws.bedrockagentcore#InsightResult$createdAt",
    "com.amazonaws.bedrockagentcore#OnlineEvaluationSourceConfig$endTime",
    "com.amazonaws.bedrockagentcore#OnlineEvaluationSourceConfig$startTime",
    "com.amazonaws.bedrockagentcore#OnlineEvaluationTraceConfig$endTime",
    "com.amazonaws.bedrockagentcore#OnlineEvaluationTraceConfig$startTime",
    "com.amazonaws.bedrockagentcore#PaymentInstrument$createdAt",
    "com.amazonaws.bedrockagentcore#PaymentInstrument$updatedAt",
    "com.amazonaws.bedrockagentcore#PaymentInstrumentSummary$createdAt",
    "com.amazonaws.bedrockagentcore#PaymentInstrumentSummary$updatedAt",
    "com.amazonaws.bedrockagentcore#PaymentIntent$createdAt",
    "com.amazonaws.bedrockagentcore#PaymentIntent$updatedAt",
    "com.amazonaws.bedrockagentcore#PaymentSession$createdAt",
    "com.amazonaws.bedrockagentcore#PaymentSession$updatedAt",
    "com.amazonaws.bedrockagentcore#PaymentSessionSummary$createdAt",
    "com.amazonaws.bedrockagentcore#PaymentSessionSummary$updatedAt",
    "com.amazonaws.bedrockagentcore#ProcessPaymentResponse$createdAt",
    "com.amazonaws.bedrockagentcore#ProcessPaymentResponse$updatedAt",
    "com.amazonaws.bedrockagentcore#PublishedDateFilter$publishedAfter",
    "com.amazonaws.bedrockagentcore#PublishedDateFilter$publishedBefore",
    "com.amazonaws.bedrockagentcore#RecommendationSummary$createdAt",
    "com.amazonaws.bedrockagentcore#RecommendationSummary$updatedAt",
    "com.amazonaws.bedrockagentcore#RegistryRecordSummary$createdAt",
    "com.amazonaws.bedrockagentcore#RegistryRecordSummary$updatedAt",
    "com.amazonaws.bedrockagentcore#SampleSession$lastSeenAt",
    "com.amazonaws.bedrockagentcore#SaveBrowserSessionProfileResponse$lastUpdatedAt",
    "com.amazonaws.bedrockagentcore#SessionFilterConfig$endTime",
    "com.amazonaws.bedrockagentcore#SessionFilterConfig$startTime",
    "com.amazonaws.bedrockagentcore#StartBatchEvaluationResponse$createdAt",
    "com.amazonaws.bedrockagentcore#StartBrowserSessionResponse$createdAt",
    "com.amazonaws.bedrockagentcore#StartCodeInterpreterSessionResponse$createdAt",
    "com.amazonaws.bedrockagentcore#StartDatasetGenerationResponse$createdAt",
    "com.amazonaws.bedrockagentcore#StartRecommendationResponse$createdAt",
    "com.amazonaws.bedrockagentcore#StartRecommendationResponse$updatedAt",
    "com.amazonaws.bedrockagentcore#StopBrowserSessionResponse$lastUpdatedAt",
    "com.amazonaws.bedrockagentcore#StopCodeInterpreterSessionResponse$lastUpdatedAt",
    "com.amazonaws.bedrockagentcore#UpdateAgentInsightResponse$updatedAt",
    "com.amazonaws.bedrockagentcore#UpdateBrowserStreamResponse$updatedAt",
    "com.amazonaws.bedrockagentcore#WebSearchResult$publishedAt",
];
