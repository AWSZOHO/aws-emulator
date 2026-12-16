// SPDX-License-Identifier: CC0-1.0

//! The wire form of the shapes MORE THAN ONE operation reports: their timestamps, and the
//! member a memory carries that the model declares no member for.
//!
//! RULE. A structure's wire form follows the MODEL, wherever the structure happens to be
//! declared: a member whose target carries `@timestampFormat("date-time")` is serialized as
//! an RFC 3339 / ISO-8601 UTC STRING, a member targeting a plain `smithy.api#Timestamp` keeps
//! restJson1's own default of an epoch-seconds NUMBER, and a member the recorded service
//! carries beyond the model's member list is reported beside the modelled ones. The codec
//! decides each of those per MEMBER, off the member schema it is handed
//! (`Schema::timestamp_format()`), so the form belongs to the shape and not to the operation
//! reporting it.
//!
//! WHY THESE ROWS. The shapes below are the ones this service reports from SEVERAL
//! operations, so their declarations live in the module the scaffold renders for shapes
//! reached by more than one operation. That module is rewritten from the model by every
//! model refresh, and the vendored derive it writes emits no `with_timestamp_format` call and
//! refuses a member the model does not declare (see `src/ops/types/date_time_wire.rs`) — so
//! these are exactly the shapes whose wire form a refresh can silently take away. The rows
//! assert both halves: the member schema the codec reads the form off, and the bytes the
//! codec then writes.
//!
//! The rows differ along what the rule generalises over: the shape (an agent runtime version
//! row, a gateway rate limit, a harness endpoint, a memory with a strategy), the member
//! (`createdAt`, `updatedAt`, `lastUpdatedAt`, `extractionHealth`), whether the member is
//! `@required` or optional and present or absent, which timestamp target the member has, and
//! the sub-second remainder the instant carries.
//!
//! The codec, the member lookup and the date-time assertion are
//! `tests/all/date_time_member_wire_form.rs`'s, imported rather than restated, so the two
//! files cannot disagree about what the wire form is.

use aws_smithy_schema::traits::TimestampFormat;
use aws_smithy_schema::Schema;
use aws_smithy_types::DateTime;
use serde_json::Value;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::ops::types::{
    AgentRuntime, GatewayRateLimitDetail, HarnessEndpoint, LimitEntry, Memory, MemoryStrategy,
};
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::ops::types_local::memory_extraction_health::ExtractionHealth;

use crate::date_time_member_wire_form::{assert_date_time, at, rendered};

/// The instants these rows render at: a whole second and one carrying milliseconds, because
/// the fraction is the part a rendering can lose.
fn instants() -> [(&'static str, i64); 2] {
    [
        ("a whole second", 1_700_000_000_000),
        ("milliseconds", 1_700_000_123_456),
    ]
}

/// An agent runtime as a version listing reports it.
fn agent_runtime(last_updated_at: DateTime) -> AgentRuntime {
    AgentRuntime {
        agent_runtime_arn: "arn:aws:bedrock-agentcore:us-east-1:000000000000:runtime/\
                            Runtime_one-0123456789"
            .to_string(),
        agent_runtime_id: "Runtime_one-0123456789".to_string(),
        agent_runtime_version: "1".to_string(),
        agent_runtime_name: "Runtime_one".to_string(),
        description: "the runtime a version row reports".to_string(),
        last_updated_at,
        status: "READY".to_string(),
    }
}

/// A gateway rate limit as a read, a listing and the batch write all report it.
fn gateway_rate_limit(created_at: DateTime, updated_at: DateTime) -> GatewayRateLimitDetail {
    GatewayRateLimitDetail {
        rate_limit_id: "per-tool".to_string(),
        gateway_identifier: "my-gateway-0123456789".to_string(),
        description: None,
        dimension_keys: vec!["toolName".to_string()],
        entries: vec![LimitEntry::default()],
        status: "READY".to_string(),
        created_at,
        updated_at,
    }
}

/// A harness endpoint as its create, read, update, listing and delete all report it.
///
/// `live_version` and `target_version` are filled and `description` and `failureReason` are
/// not, so one row carries both halves of the optional-member rule.
fn harness_endpoint(created_at: DateTime, updated_at: DateTime) -> HarnessEndpoint {
    HarnessEndpoint {
        harness_id: "Harness_one-0123456789".to_string(),
        harness_name: "Harness_one".to_string(),
        endpoint_name: "DEFAULT".to_string(),
        arn: "arn:aws:bedrock-agentcore:us-east-1:000000000000:harness/Harness_one-0123456789/\
              harness-endpoint/DEFAULT"
            .to_string(),
        status: "READY".to_string(),
        created_at,
        updated_at,
        live_version: Some("1".to_string()),
        target_version: Some("2".to_string()),
        description: None,
        failure_reason: None,
    }
}

/// A memory holding one strategy, each reporting its own extraction health.
fn memory(created_at: DateTime, updated_at: DateTime, failed: i32) -> Memory {
    Memory {
        arn: "arn:aws:bedrock-agentcore:us-east-1:000000000000:memory/Mem-0123456789".to_string(),
        id: "Mem-0123456789".to_string(),
        name: "Mem".to_string(),
        description: None,
        encryption_key_arn: None,
        memory_execution_role_arn: None,
        event_expiry_duration: 90,
        status: "ACTIVE".to_string(),
        failure_reason: None,
        created_at,
        updated_at,
        strategies: Some(vec![MemoryStrategy {
            strategy_id: "Semantic-0123456789".to_string(),
            name: "Semantic".to_string(),
            r#type: "SEMANTIC".to_string(),
            namespaces: vec!["/strategies/Semantic".to_string()],
            namespace_templates: vec!["/strategies/Semantic".to_string()],
            extraction_health: Some(ExtractionHealth {
                failed_memory_extraction_job_count: failed,
            }),
            ..MemoryStrategy::default()
        }]),
        indexed_keys: None,
        namespace_keys: None,
        stream_delivery_resources: None,
        managed_by_resource_arn: None,
        extraction_health: Some(ExtractionHealth {
            failed_memory_extraction_job_count: failed,
        }),
    }
}

/// RULE, first half: every member of these shapes whose target carries
/// `@timestampFormat("date-time")` has that format on the member schema the codec reads it
/// off.
///
/// Source: `smithy_query(query="shape",shape="AgentRuntime,GatewayRateLimitDetail,
/// HarnessEndpoint")` — every member of those shapes targeting `DateTimestamp`, which the
/// model marks `@timestampFormat("date-time")`.
#[test]
fn every_date_time_member_of_a_shared_shape_carries_the_format_the_model_names() {
    let rows: Vec<(&str, &Schema)> = vec![
        ("AgentRuntime$lastUpdatedAt", &AgentRuntime::M_LAST_UPDATED_AT),
        (
            "GatewayRateLimitDetail$createdAt",
            &GatewayRateLimitDetail::M_CREATED_AT,
        ),
        (
            "GatewayRateLimitDetail$updatedAt",
            &GatewayRateLimitDetail::M_UPDATED_AT,
        ),
        ("HarnessEndpoint$createdAt", &HarnessEndpoint::M_CREATED_AT),
        ("HarnessEndpoint$updatedAt", &HarnessEndpoint::M_UPDATED_AT),
    ];

    for (case, schema) in rows {
        let format = schema.timestamp_format().map(|trait_| trait_.format());
        assert!(
            matches!(format, Some(TimestampFormat::DateTime)),
            "case {case:?}: the member schema must carry @timestampFormat(date-time), got \
             {format:?}"
        );
    }
}

/// RULE, the other half at the schema: a member the model annotates no format for carries
/// none, the memory shapes' instants included — they target the prelude `smithy.api#Timestamp`
/// (`smithy_query(query="shape",shape="Memory,MemoryStrategy")`), so nothing above put a
/// format where the model names one nowhere.
#[test]
fn a_shared_shape_member_the_model_names_no_format_for_carries_none() {
    let rows: Vec<(&str, &Schema)> = vec![
        ("AgentRuntime$agentRuntimeArn", &AgentRuntime::M_AGENT_RUNTIME_ARN),
        ("GatewayRateLimitDetail$status", &GatewayRateLimitDetail::M_STATUS),
        ("HarnessEndpoint$liveVersion", &HarnessEndpoint::M_LIVE_VERSION),
        ("Memory$createdAt", &Memory::M_CREATED_AT),
        ("Memory$updatedAt", &Memory::M_UPDATED_AT),
        ("MemoryStrategy$createdAt", &MemoryStrategy::M_CREATED_AT),
    ];

    for (case, schema) in rows {
        let format = schema.timestamp_format().map(|trait_| trait_.format());
        assert!(
            format.is_none(),
            "case {case:?}: the model annotates no format for this member, got {format:?}"
        );
    }
}

/// RULE on the BYTES: the codec writes each `date-time` member of these shapes as an RFC
/// 3339 string, and writes an optional member nothing filled not at all.
#[test]
fn the_codec_writes_every_shared_shape_date_time_member_as_a_string() {
    for (instant_case, millis) in instants() {
        let instant = DateTime::from_millis(millis);
        // A second instant, so a row that reported one member's value for another fails.
        let later = DateTime::from_millis(millis + 90_000);

        let case = &format!("ListAgentRuntimeVersions element, {instant_case}");
        let body = rendered(case, &AgentRuntime::SCHEMA, &agent_runtime(instant));
        assert_date_time(case, "lastUpdatedAt", &at(&body, "lastUpdatedAt"), instant);

        let case = &format!("GetGatewayRateLimit detail, {instant_case}");
        let body = rendered(
            case,
            &GatewayRateLimitDetail::SCHEMA,
            &gateway_rate_limit(instant, later),
        );
        assert_date_time(case, "createdAt", &at(&body, "createdAt"), instant);
        assert_date_time(case, "updatedAt", &at(&body, "updatedAt"), later);
        assert!(
            body.get("description").is_none(),
            "case {case:?}: an optional member nothing filled is not written, got {body}"
        );

        let case = &format!("GetHarnessEndpoint endpoint, {instant_case}");
        let body = rendered(
            case,
            &HarnessEndpoint::SCHEMA,
            &harness_endpoint(instant, later),
        );
        assert_date_time(case, "createdAt", &at(&body, "createdAt"), instant);
        assert_date_time(case, "updatedAt", &at(&body, "updatedAt"), later);
        assert_eq!(
            at(&body, "liveVersion"),
            Value::String("1".to_string()),
            "case {case:?}: an optional member the endpoint holds is written, got {body}"
        );
        assert!(
            body.get("failureReason").is_none(),
            "case {case:?}: an optional member nothing filled is not written, got {body}"
        );
    }
}

/// RULE on the BYTES for the memory shapes: their instants keep restJson1's epoch-seconds
/// number, because the model names no format for them, and the extraction health every
/// recorded answer carrying a memory adds is written on the memory AND on each strategy.
#[test]
fn a_memory_reports_epoch_instants_and_the_extraction_health_of_itself_and_each_strategy() {
    for (instant_case, millis) in instants() {
        // The counts span "nothing has failed" and a failure count, the two values a client
        // reading extraction health has to be able to tell apart.
        for (count_case, failed) in [("no failure", 0), ("failures counted", 7)] {
            let instant = DateTime::from_millis(millis);
            let later = DateTime::from_millis(millis + 90_000);
            let case = &format!("GetMemory memory, {instant_case}, {count_case}");
            let body = rendered(case, &Memory::SCHEMA, &memory(instant, later, failed));

            for (member, expected_millis) in
                [("createdAt", millis), ("updatedAt", millis + 90_000)]
            {
                let value = at(&body, member);
                let seconds = value.as_f64().unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: {member} targets a plain Timestamp, which restJson1 \
                         renders as an epoch-seconds number, got {value}"
                    )
                });
                let expected = expected_millis as f64 / 1_000.0;
                // Sub-millisecond, the precision this API reports an instant to.
                assert!(
                    (seconds - expected).abs() < 0.000_5,
                    "case {case:?}: {member} names the instant it was written from, expected \
                     {expected}, got {seconds}"
                );
            }

            let health = at(&body, "extractionHealth");
            assert_eq!(
                at(&health, "failedMemoryExtractionJobCount"),
                Value::from(failed),
                "case {case:?}: the memory reports its own extraction health, got {body}"
            );

            let strategies = at(&body, "strategies");
            let strategy = strategies
                .get(0)
                .unwrap_or_else(|| panic!("case {case:?}: the memory reports its strategies, got {body}"));
            let strategy_health = at(strategy, "extractionHealth");
            assert_eq!(
                at(&strategy_health, "failedMemoryExtractionJobCount"),
                Value::from(failed),
                "case {case:?}: each strategy reports its own extraction health, got {strategy}"
            );
        }
    }
}
