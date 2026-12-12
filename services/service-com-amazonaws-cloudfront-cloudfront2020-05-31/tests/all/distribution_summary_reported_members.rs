// SPDX-License-Identifier: CC0-1.0

//! The elements every CloudFront distribution SUMMARY reports, end to end over HTTP, and
//! the overlay model the two of them the published snapshot does not declare come from.
//!
//! The rule under test: every `DistributionSummary` a distribution listing serves states, for
//! the distribution it summarizes, the access-logging configuration that distribution runs
//! under (`Logging`, the four-element block its own `DistributionConfig` carries), whether it
//! is administratively enabled (`AdminEnabled`), and the connection mode it is served under
//! (`ConnectionMode`, the mode its stored configuration DESCRIBES — `direct` for a standard
//! distribution, a configuration naming no mode included). Every summary carries all three,
//! whichever listing served it, because every listing projects the one stored record through
//! the one serializer.
//!
//! The rows below span what that rule generalises over: whether the configuration states a
//! `Logging` element at all, whether logging is on, whether cookies are included, which
//! bucket and prefix the logs go to, whether the configuration names a `ConnectionMode` and
//! which, and whether the distribution itself is enabled — the last row being the one that
//! tells `AdminEnabled` apart from the `Enabled` the caller submitted. Each row is read back
//! through three listings: the unfiltered one, the one filtered by connection mode, and the
//! one filtered by real-time log configuration.
//!
//! The second test pins the local declaration against the snapshot itself: every shape the
//! overlay restates, compared with the snapshot's own declaration of it, and
//! `DistributionSummary`'s member list, which the overlay must restate in full and may add
//! nothing to but the two elements AWS serializes. A refreshed snapshot that declares either
//! of them, drops or retargets a member, or changes a value set fails here rather than
//! silently narrowing what a listing reports.
//!
//! The wire harness (the router, the request helpers and the element scanner) is the one
//! [`crate::distribution_lifecycle`] builds; the real-time log configuration create is
//! [`crate::realtime_log_config_lifecycle`]'s, and the by-mode listing is
//! [`crate::distributions_by_connection_mode`]'s.

use serde_json::{Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{
    call, create_distribution, emulator, is_distribution_id, list_distributions, Answer, Node,
    API_VERSION,
};
use crate::distributions_by_connection_mode::list_by_mode;
use crate::realtime_log_config_lifecycle::{config_node, create_accepted, strings, Endpoint, Submitted};

/// The published model snapshot this crate is generated from, embedded at compile time so the
/// local declaration is checked against the model rather than against a copy of it.
const SNAPSHOT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json"
));

/// The overlay model the local `DistributionSummary` declaration is generated from, embedded
/// for the same reason: what it restates of the snapshot must still match it.
const OVERLAY: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/local-additions-distribution-summary.json"
));

/// The shape the local declaration is of.
const SUMMARY_SHAPE: &str = "com.amazonaws.cloudfront#DistributionSummary";

/// The two elements the overlay adds to it, which the snapshot declares on no member of that
/// shape.
const ADDED_MEMBERS: [&str; 2] = ["Logging", "AdminEnabled"];

/// The shapes the overlay restates for their TYPE alone, with no member list: codegen resolves
/// a structure member through the Rust field's type, which is the modelled shape in
/// `src/ops/types/shared_types.rs`, so only the type is read off these.
const RESTATED_FOR_TYPE_ALONE: &[&str] = &[
    "com.amazonaws.cloudfront#AliasICPRecordal",
    "com.amazonaws.cloudfront#Aliases",
    "com.amazonaws.cloudfront#CacheBehaviors",
    "com.amazonaws.cloudfront#ConnectionFunctionAssociation",
    "com.amazonaws.cloudfront#CustomErrorResponses",
    "com.amazonaws.cloudfront#DefaultCacheBehavior",
    "com.amazonaws.cloudfront#LoggingConfig",
    "com.amazonaws.cloudfront#OriginGroups",
    "com.amazonaws.cloudfront#Origins",
    "com.amazonaws.cloudfront#Restrictions",
    "com.amazonaws.cloudfront#ViewerCertificate",
    "com.amazonaws.cloudfront#ViewerMtlsConfig",
];

/// The access-logging configuration one row submits, and the block its summaries must report.
#[derive(Debug, Clone, Copy)]
struct Logging {
    enabled: bool,
    include_cookies: bool,
    bucket: &'static str,
    prefix: &'static str,
}

/// One distribution under test.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    /// The `Logging` element the configuration states, or `None` for one that states none.
    submitted: Option<Logging>,
    /// What the row adds to the configuration beyond the common members (its tenancy).
    extra: &'static str,
    /// The `ConnectionMode` its summaries must report.
    mode: &'static str,
    /// `DistributionConfig$Enabled`, which `AdminEnabled` is NOT.
    enabled: bool,
}

impl Row {
    /// The `Logging` block this row's summaries must report: the configuration's own, or —
    /// for a configuration that states no element — the block every member of which is what
    /// the absent member means, which is logging off with no bucket and no prefix.
    fn reported(&self) -> Logging {
        self.submitted.unwrap_or(Logging {
            enabled: false,
            include_cookies: false,
            bucket: "",
            prefix: "",
        })
    }
}

/// The rows, differing along every part of the rule: whether a `Logging` element is stated,
/// whether logging is on, whether cookies ride along, the bucket and prefix named, the
/// tenancy stated, and whether the distribution is enabled.
const ROWS: &[Row] = &[
    Row {
        case: "no Logging element at all",
        submitted: None,
        extra: "",
        mode: "direct",
        enabled: true,
    },
    Row {
        case: "logging switched off against empty bucket and prefix",
        submitted: Some(Logging {
            enabled: false,
            include_cookies: false,
            bucket: "",
            prefix: "",
        }),
        extra: "",
        mode: "direct",
        enabled: true,
    },
    Row {
        case: "logging on with cookies, bucket and prefix named",
        submitted: Some(Logging {
            enabled: true,
            include_cookies: true,
            bucket: "cf-access-logs.s3.amazonaws.com",
            prefix: "primary/",
        }),
        extra: "",
        mode: "direct",
        enabled: true,
    },
    Row {
        case: "logging on without cookies under a deeper prefix in another Region",
        submitted: Some(Logging {
            enabled: true,
            include_cookies: false,
            bucket: "cf-logs-two.s3.us-west-2.amazonaws.com",
            prefix: "teams/edge/logs/",
        }),
        extra: "<ConnectionMode>direct</ConnectionMode>",
        mode: "direct",
        enabled: true,
    },
    Row {
        case: "a multi-tenant distribution with logging on",
        submitted: Some(Logging {
            enabled: true,
            include_cookies: false,
            bucket: "cf-tenant-logs.s3.amazonaws.com",
            prefix: "tenants/",
        }),
        extra: "<ConnectionMode>tenant-only</ConnectionMode>",
        mode: "tenant-only",
        enabled: true,
    },
    Row {
        case: "a multi-tenant distribution stating no Logging element",
        submitted: None,
        extra: "<ConnectionMode>tenant-only</ConnectionMode>",
        mode: "tenant-only",
        enabled: true,
    },
    Row {
        // The row that tells the two enablement elements apart: the caller disabled this
        // distribution, and it is still administratively enabled.
        case: "a disabled distribution with logging on",
        submitted: Some(Logging {
            enabled: true,
            include_cookies: true,
            bucket: "cf-disabled-logs.s3.amazonaws.com",
            prefix: "disabled/",
        }),
        extra: "",
        mode: "direct",
        enabled: false,
    },
];

/// The real-time log configuration every row's default cache behaviour sends its logs
/// through, so one `ListDistributionsByRealtimeLogConfig` call serves every row's summary.
const REALTIME_LOG_CONFIG_NAME: &str = "summary-members-realtime-log";

// ---------------------------------------------------------------------------
// Submitting the rows
// ---------------------------------------------------------------------------

/// The `Logging` element a row submits.
fn logging_xml(logging: Option<Logging>) -> String {
    match logging {
        None => String::new(),
        Some(logging) => format!(
            "<Logging><Enabled>{}</Enabled><IncludeCookies>{}</IncludeCookies>\
             <Bucket>{}</Bucket><Prefix>{}</Prefix></Logging>",
            logging.enabled, logging.include_cookies, logging.bucket, logging.prefix
        ),
    }
}

/// The `DistributionConfig` a row submits: one origin, a default cache behaviour attaching the
/// real-time log configuration, the row's `Logging` element and the row's tenancy.
///
/// The behaviour attaches a cache policy rather than the deprecated cache-key group, because a
/// multi-tenant configuration may not state that group at all.
fn config_xml(caller_reference: &str, row: &Row, realtime_log_config_arn: &str) -> String {
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{caller_reference}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items>\
         <Origin><Id>primary</Id><DomainName>a.example.com</DomainName></Origin>\
         </Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>primary</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
         <RealtimeLogConfigArn>{realtime_log_config_arn}</RealtimeLogConfigArn>\
         <CachePolicyId>658327ea-f89d-4fab-a63d-7e88639e58f6</CachePolicyId>\
         </DefaultCacheBehavior>\
         <Comment>{caller_reference}</Comment>\
         {logging}\
         <Enabled>{enabled}</Enabled>{extra}\
         </DistributionConfig>",
        logging = logging_xml(row.submitted),
        enabled = row.enabled,
        extra = row.extra
    )
}

/// Create the one real-time log configuration every row attaches, answering its ARN.
async fn create_realtime_log_config(router: &MultiServiceRouter) -> String {
    let row = Submitted {
        case: "the configuration every row under test attaches",
        name: REALTIME_LOG_CONFIG_NAME.to_string(),
        sampling_rate: 100,
        end_points: vec![Endpoint::kinesis(REALTIME_LOG_CONFIG_NAME)],
        fields: strings(&["timestamp", "c-ip"]),
    };
    let answer = create_accepted(router, &row).await;
    let arn = config_node(&answer, row.case, "the create's answer")
        .text_at("ARN")
        .unwrap_or_default()
        .to_string();
    assert!(
        !arn.is_empty(),
        "case {}: expected a minted ARN, got {}",
        row.case,
        answer.raw
    );
    arn
}

/// Create every row, answering `(row, distribution id)` per created distribution.
async fn seed(router: &MultiServiceRouter) -> Vec<(&'static Row, String)> {
    let arn = create_realtime_log_config(router).await;
    let mut created = Vec::new();
    for (position, row) in ROWS.iter().enumerate() {
        let body = config_xml(&format!("ref-summary-members-{position}"), row, &arn);
        let answer = create_distribution(router, &body).await;
        assert_eq!(
            answer.status, 201,
            "case {}: expected HTTP 201 from CreateDistribution, got {} with {}",
            row.case, answer.status, answer.raw
        );
        let id = answer.root().text_at("Id").unwrap_or_default().to_string();
        assert!(
            is_distribution_id(&id),
            "case {}: expected a minted distribution id, got {id:?}",
            row.case
        );
        created.push((row, id));
    }
    created
}

// ---------------------------------------------------------------------------
// Reading the listings
// ---------------------------------------------------------------------------

/// `POST /2020-05-31/distributionsByRealtimeLogConfig` naming the configuration every row
/// attaches.
async fn list_by_realtime_log_config(router: &MultiServiceRouter) -> Answer {
    let body = format!(
        "<ListDistributionsByRealtimeLogConfigRequest \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <RealtimeLogConfigName>{REALTIME_LOG_CONFIG_NAME}</RealtimeLogConfigName>\
         </ListDistributionsByRealtimeLogConfigRequest>"
    );
    call(
        router,
        "POST",
        &format!("/{API_VERSION}/distributionsByRealtimeLogConfig"),
        Some(&body),
        None,
    )
    .await
}

/// The `DistributionSummary` of `id` in a `DistributionList` answer, or `None` when the page
/// carries none for it.
fn summary_of<'a>(list: &'a Node, id: &str) -> Option<&'a Node> {
    list.child("Items")?
        .children_named("DistributionSummary")
        .into_iter()
        .find(|summary| summary.text_at("Id") == Some(id))
}

/// Assert that `summary` reports the three elements this rule is about, for `row`.
fn assert_reports(summary: &Node, row: &Row, context: &str, raw: &str) {
    let reported = row.reported();
    // The whole block, member by member: a reader of a listing learns from it exactly what a
    // reader of the distribution's own configuration does.
    for (member, expected) in [
        ("Logging/Enabled", reported.enabled.to_string()),
        ("Logging/IncludeCookies", reported.include_cookies.to_string()),
        ("Logging/Bucket", reported.bucket.to_string()),
        ("Logging/Prefix", reported.prefix.to_string()),
    ] {
        assert_eq!(
            summary.text_at(member),
            Some(expected.as_str()),
            "case {}: {context}: expected {member} {expected:?}, got {:?} in {raw}",
            row.case,
            summary.text_at(member)
        );
    }
    // Administratively enabled, which is a fact about the record and not the `Enabled` the
    // configuration carries — the disabled row reports `false` for one and `true` for the
    // other.
    assert_eq!(
        summary.text_at("AdminEnabled"),
        Some("true"),
        "case {}: {context}: expected AdminEnabled true, got {:?} in {raw}",
        row.case,
        summary.text_at("AdminEnabled")
    );
    assert_eq!(
        summary.text_at("Enabled"),
        Some(row.enabled.to_string().as_str()),
        "case {}: {context}: expected Enabled {}, got {:?} in {raw}",
        row.case,
        row.enabled,
        summary.text_at("Enabled")
    );
    // The mode the distribution is SERVED under, which a configuration naming none still has.
    assert_eq!(
        summary.text_at("ConnectionMode"),
        Some(row.mode),
        "case {}: {context}: expected ConnectionMode {:?}, got {:?} in {raw}",
        row.case,
        row.mode,
        summary.text_at("ConnectionMode")
    );
}

// =============================================================================
// 1. The elements on the wire, through three listings
// =============================================================================

/// Every distribution listing reports, for every summary it serves, the logging configuration
/// the distribution runs under, that it is administratively enabled, and the connection mode
/// it is served under.
#[tokio::test]
async fn every_listing_reports_logging_admin_enabled_and_connection_mode() {
    let router = emulator();
    let created = seed(&router).await;

    let unfiltered = list_distributions(&router, "").await;
    assert_eq!(
        unfiltered.status, 200,
        "case the unfiltered listing: expected HTTP 200, got {} with {}",
        unfiltered.status, unfiltered.raw
    );
    let by_realtime = list_by_realtime_log_config(&router).await;
    assert_eq!(
        by_realtime.status, 200,
        "case the real-time log listing: expected HTTP 200, got {} with {}",
        by_realtime.status, by_realtime.raw
    );

    for (row, id) in &created {
        let by_mode = list_by_mode(&router, row.mode, "").await;
        assert_eq!(
            by_mode.status, 200,
            "case {}: expected HTTP 200 from the by-mode listing, got {} with {}",
            row.case, by_mode.status, by_mode.raw
        );
        for (context, answer) in [
            ("ListDistributions", &unfiltered),
            ("ListDistributionsByRealtimeLogConfig", &by_realtime),
            ("ListDistributionsByConnectionMode", &by_mode),
        ] {
            let summary = summary_of(answer.root(), id).unwrap_or_else(|| {
                panic!(
                    "case {}: {context}: expected a summary for {id}, got {}",
                    row.case, answer.raw
                )
            });
            assert_reports(summary, row, context, &answer.raw);
        }
    }
}

// =============================================================================
// 2. The overlay restates the snapshot, adding only the two elements
// =============================================================================

/// The `shapes` object of one model document.
fn model_shapes(document: &str) -> Value {
    serde_json::from_str::<Value>(document)
        .expect("the model is JSON")
        .get("shapes")
        .expect("the model carries a shapes object")
        .clone()
}

/// The traits one declaration states that codegen reads, as a map — empty where it states none
/// of them.
///
/// What is kept is the `smithy.api` namespace: the `@enumValue`, `@required`, `@sensitive` and
/// naming traits the validating walk and the codec read. What is dropped is prose
/// documentation, which nothing reads off the overlay.
fn read_traits(declaration: &Value) -> Map<String, Value> {
    declaration["traits"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(trait_id, _)| trait_id.starts_with("smithy.api#"))
        .filter(|(trait_id, _)| trait_id.as_str() != "smithy.api#documentation")
        .map(|(trait_id, value)| (trait_id.clone(), value.clone()))
        .collect()
}

/// The declaration of one member, as codegen reads it: its target and the traits above.
fn as_read(declaration: &Value) -> Value {
    match declaration {
        Value::Null => Value::Null,
        _ => {
            let mut read = Map::new();
            read.insert("target".to_string(), declaration["target"].clone());
            read.insert("traits".to_string(), Value::Object(read_traits(declaration)));
            Value::Object(read)
        }
    }
}

/// The traits one declaration states, `Null` where it states none but documentation.
fn traits_of(declaration: &Value) -> Value {
    match Value::Object(read_traits(declaration)) {
        Value::Object(traits) if traits.is_empty() => Value::Null,
        other => other,
    }
}

/// The `@enumValue` of every member of one enumerated declaration, sorted — the values that
/// reach the wire.
fn enum_values(declared: &Value) -> Vec<String> {
    let mut values: Vec<String> = declared["members"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(member, declaration)| {
            declaration["traits"]["smithy.api#enumValue"]
                .as_str()
                .unwrap_or_else(|| panic!("member {member} declares no enum value"))
                .to_string()
        })
        .collect();
    values.sort_unstable();
    values
}

#[test]
fn the_overlay_restates_the_snapshot_adding_only_the_two_serialized_elements() {
    let snapshot = model_shapes(SNAPSHOT);
    let overlay = model_shapes(OVERLAY);
    let restated = overlay
        .as_object()
        .expect("the overlay carries a shapes object");

    for (shape_id, declared) in restated {
        let case = shape_id.as_str();
        let modelled = &snapshot[case];
        assert!(
            !modelled.is_null(),
            "case {case}: the overlay restates a shape the snapshot does not declare"
        );
        assert_eq!(
            declared["type"], modelled["type"],
            "case {case}: expected the type the snapshot gives it, got {}",
            declared["type"]
        );
        // The traits of the SHAPE reach every member that targets it, so they must be the
        // snapshot's own.
        assert_eq!(
            traits_of(declared),
            traits_of(modelled),
            "case {case}: expected the traits the snapshot states for it, got {}",
            declared["traits"]
        );

        if declared["type"] == Value::String("enum".to_string()) {
            let stated = enum_values(declared);
            assert_eq!(
                stated,
                enum_values(modelled),
                "case {case}: expected the snapshot's own value set, got {stated:?}"
            );
            continue;
        }
        if declared["type"] == Value::String("list".to_string()) {
            assert_eq!(
                as_read(&declared["member"]),
                as_read(&modelled["member"]),
                "case {case}: expected the element the snapshot declares, got {}",
                declared["member"]
            );
            continue;
        }
        if RESTATED_FOR_TYPE_ALONE.contains(&case) {
            assert_eq!(
                declared["members"].as_object().map(Map::len),
                Some(0),
                "case {case}: this shape is restated for its type alone, so it must declare \
                 no member, got {}",
                declared["members"]
            );
            continue;
        }
        if declared["members"].is_null() {
            // A simple shape — a string, a boolean, a timestamp: its type and the traits
            // above are the whole declaration codegen reads off it.
            assert!(
                modelled["members"].is_null(),
                "case {case}: the snapshot declares members for this shape, so restating it \
                 without any would drop them"
            );
            continue;
        }

        // Everything else is restated in FULL: the shape the local type is declared from.
        assert_eq!(
            case, SUMMARY_SHAPE,
            "case {case}: a shape restated in full must be the one the local type is declared \
             from, or be listed as restated for its type alone"
        );
        let modelled_members = modelled["members"].as_object().cloned().unwrap_or_default();
        let declared_members = declared["members"].as_object().cloned().unwrap_or_default();
        for (member, restated_member) in &declared_members {
            if ADDED_MEMBERS.contains(&member.as_str()) {
                assert!(
                    !modelled_members.contains_key(member),
                    "case {case}: the snapshot now declares {member}, so the local declaration \
                     should give way to the modelled one"
                );
                continue;
            }
            assert_eq!(
                as_read(restated_member),
                as_read(&modelled_members[member]),
                "case {case}: member {member} must be restated as the snapshot declares it, got \
                 {restated_member}"
            );
        }
        // Nothing the snapshot declares may be dropped: a member left out would be dropped
        // from the wire.
        let dropped: Vec<&String> = modelled_members
            .keys()
            .filter(|member| !declared_members.contains_key(*member))
            .collect();
        assert!(
            dropped.is_empty(),
            "case {case}: every modelled member must be restated, dropped {dropped:?}"
        );
        // And nothing is added but the elements AWS serializes.
        let mut added: Vec<&str> = declared_members
            .keys()
            .filter(|member| !modelled_members.contains_key(*member))
            .map(String::as_str)
            .collect();
        added.sort_unstable();
        let mut expected: Vec<&str> = ADDED_MEMBERS.to_vec();
        expected.sort_unstable();
        assert_eq!(
            added, expected,
            "case {case}: the overlay adds only the elements AWS serializes, added {added:?}"
        );
    }

    assert!(
        restated.contains_key(SUMMARY_SHAPE),
        "case {SUMMARY_SHAPE}: the overlay must restate the shape its local type is declared \
         from"
    );
}
