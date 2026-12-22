// SPDX-License-Identifier: CC0-1.0

//! What an ELEMENT of a list page carries, across every record kind this service pages.
//!
//! THE RULE UNDER TEST: a member this service always materialises on a record is
//! serialized on EVERY element of EVERY page of EVERY listing that reports that kind of
//! record — whatever the page's size, the element's position on it and whether the value
//! is a type default, an unset enum or an empty container. The rule is about the kind of
//! member, not about one operation: wherever a record carries a tag container, an
//! aggregated status or an effective command configuration, the listing's element carries
//! it too.
//!
//! Grounded in the model: a record's `tags` targets `TagsMap`, a map of `@length` 0..50,
//! so holding no entries is a legal container rather than no container
//! (`smithy_query(query="shape",shape="com.amazonaws.mgn#TagsMap")`), which is what every
//! LISTING reports, while a create that states what it made of the request answers `tags`
//! only when the request asked for tags (`reports_empty_tag_container` below); an aggregated
//! status's `healthStatus` targets `ApplicationHealthStatus` / `WaveHealthStatus`
//! (`…shape="com.amazonaws.mgn#ApplicationAggregatedStatus"`, `…#WaveAggregatedStatus`);
//! and a connector's `ssmCommandConfig` targets `ConnectorSsmCommandConfig`, whose
//! `s3OutputEnabled` and `cloudWatchOutputEnabled` are both `@required`
//! (`…shape="com.amazonaws.mgn#ConnectorSsmCommandConfig"`).
//!
//! The rows differ along what the rule generalises over: WHICH record kind is paged and
//! therefore which list handler builds the element (an `Application`, a `Wave`, a
//! `Connector`, a `RemoteSourceAction`, and a `NetworkMigrationDefinitionSummary`, whose
//! element shape is assembled by its own listing rather than by the record's shared
//! serializer), WHICH always-materialised members that kind carries, and the tag
//! container the record was created with (no member at all, an explicitly empty map, one
//! pair, several pairs) — crossed with how the page is reached (one unfiltered page, and
//! pages of every size from a single item up to more than the inventory holds).
//!
//! `list_page_materialised_members.rs` pins the rule over the shape of an application,
//! wave and connector page, and `materialised_members_on_every_answer.rs` over the set of
//! operations that answer one record; this suite pins it over the set of record KINDS the
//! service pages, so no listing's own element serializer can drop a materialised member.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same
//! restJson1 deserialize → handle → serialize path a client drives. The harness (`Mgn`)
//! is the one `application_lifecycle.rs` defines, and the per-member assertions are the
//! ones `materialised_members_on_every_answer.rs` defines.

use serde_json::{json, Map, Value};

use crate::application_lifecycle::{Mgn, EMULATOR_ACCOUNT};
use crate::remote_source_action_parameter_prefix::MANAGED_PREFIX;
use crate::materialised_members_on_every_answer::{
    answer, arn_of, assert_aggregated_health, assert_ssm_command_config, assert_tag_container,
    assert_tags_only_when_held, defaulted_ssm_command_config, element_by_arn, every_page, page,
};

/// One record kind this service pages: what creates a record of it, what lists them, and
/// which always-materialised members its records carry.
struct PagedKind {
    /// The kind, for the case label.
    kind: &'static str,
    /// The modelled path of the create, and the status it answers.
    create: &'static str,
    /// The modelled path of the listing whose elements the rule is about.
    list: &'static str,
    /// The aggregated-status member of this kind, for a kind that has one.
    aggregated_status: Option<&'static str>,
    /// Whether this kind reports an effective SSM command configuration.
    reports_command_config: bool,
    /// Whether this kind's CREATE answers a `tags` container even while the record holds no
    /// entry, or answers `tags` only for a create that asked for tags. Every LISTING reports
    /// the stored record's container either way.
    reports_empty_tag_container: bool,
    /// The request that creates this kind's `index`-th record, carrying every member the
    /// model requires and no tags — the suite adds the row's tag container.
    request: fn(usize) -> Value,
}

/// An `Application`: `applicationAggregatedStatus` and the tag container.
fn application_request(index: usize) -> Value {
    json!({
        "name": format!("paged-application-{index}"),
        "description": "an element of a page",
    })
}

/// A `Wave`: `waveAggregatedStatus` and the tag container.
fn wave_request(index: usize) -> Value {
    json!({"name": format!("paged-wave-{index}")})
}

/// A `Connector`: `ssmCommandConfig` and the tag container. The `ssmInstanceID` satisfies
/// the member's own pattern (`(^i-[0-9a-zA-Z]{17}$)|(^mi-[0-9a-zA-Z]{17}$)`) and names no
/// instance, and no command configuration is asked for, so the effective one is the
/// defaulted structure.
fn connector_request(index: usize) -> Value {
    json!({
        "name": format!("paged-connector-{index}"),
        "ssmInstanceID": format!("mi-{index:017}"),
    })
}

/// A `RemoteSourceAction`: the tag container.
fn remote_source_action_request(index: usize) -> Value {
    json!({
        "name": format!("paged-action-{index}"),
        "ssmParameterName": format!("{MANAGED_PREFIX}mgn-paged-{index}"),
    })
}

/// A `NetworkMigrationDefinition`, listed as a `NetworkMigrationDefinitionSummary`: the
/// tag container. The members below are the ones the create requires.
fn network_migration_definition_request(index: usize) -> Value {
    json!({
        "name": format!("paged-definition-{index}"),
        "targetS3Configuration": {
            "s3Bucket": "migration-artifacts",
            "s3BucketOwner": EMULATOR_ACCOUNT,
        },
        "targetNetwork": {"topology": "ISOLATED_VPC"},
    })
}

/// Every record kind this service pages whose records carry a member it always
/// materialises. The network-migration family binds its operations under a prefix rather
/// than at `/<Operation>`
/// (`smithy_query(query="operation",operation="ListNetworkMigrationDefinitions")`).
fn paged_kinds() -> Vec<PagedKind> {
    vec![
        PagedKind {
            kind: "application",
            create: "CreateApplication",
            list: "ListApplications",
            aggregated_status: Some("applicationAggregatedStatus"),
            reports_command_config: false,
            reports_empty_tag_container: true,
            request: application_request,
        },
        PagedKind {
            kind: "wave",
            create: "CreateWave",
            list: "ListWaves",
            aggregated_status: Some("waveAggregatedStatus"),
            reports_command_config: false,
            reports_empty_tag_container: true,
            request: wave_request,
        },
        PagedKind {
            kind: "connector",
            create: "CreateConnector",
            list: "ListConnectors",
            aggregated_status: None,
            reports_command_config: true,
            reports_empty_tag_container: true,
            request: connector_request,
        },
        PagedKind {
            kind: "remote source action",
            create: "CreateRemoteSourceAction",
            list: "ListRemoteSourceActions",
            aggregated_status: None,
            reports_command_config: false,
            reports_empty_tag_container: false,
            request: remote_source_action_request,
        },
        PagedKind {
            kind: "network migration definition",
            create: "network-migration/CreateNetworkMigrationDefinition",
            list: "network-migration/ListNetworkMigrationDefinitions",
            aggregated_status: None,
            reports_command_config: false,
            reports_empty_tag_container: true,
            request: network_migration_definition_request,
        },
    ]
}

/// The tag containers a create request can ask for: no member at all, an explicitly empty
/// map, one pair, several pairs. One record per row, so every page below is a multi-item
/// page whose elements are addressed by the ARN the create reported.
fn tag_variants() -> Vec<(&'static str, Option<Value>)> {
    vec![
        ("no tags member at all", None),
        ("an explicitly empty tag map", Some(json!({}))),
        ("one pair", Some(json!({"env": "dev"}))),
        (
            "several pairs",
            Some(json!({"env": "prod", "team": "migration", "cost-center": "4711"})),
        ),
    ]
}

/// RULE: every element of every page of every listing carries the members this service
/// always materialises for that record kind — the tag container (the empty map for a
/// record created with none), the aggregated health where the kind has one, and the
/// effective command configuration where it has one. A create answers that container too,
/// except for a kind whose create states the tags the request asked for and nothing else.
#[tokio::test]
async fn every_element_of_every_page_carries_the_materialised_members() {
    for kind in paged_kinds() {
        let mgn = Mgn::new();
        mgn.initialize().await;

        // What each record owes, keyed by the ARN a client addresses the element by.
        let mut owed: Map<String, Value> = Map::new();
        let mut cases: Vec<(String, String)> = Vec::new();
        for (index, (variant, requested_tags)) in tag_variants().into_iter().enumerate() {
            let case = format!("{} created with {variant}", kind.kind);
            let mut request = (kind.request)(index);
            if let Some(tags) = requested_tags.as_ref() {
                request["tags"] = tags.clone();
            }
            let created = answer(&mgn, &case, kind.create, &request, 201).await;
            let arn = arn_of(&case, &created);
            let tags = requested_tags.unwrap_or_else(|| json!({}));
            if kind.reports_empty_tag_container {
                assert_tag_container(&case, kind.create, &tags, &created);
            } else {
                assert_tags_only_when_held(&case, kind.create, &tags, &created);
            }
            owed.insert(
                arn.clone(),
                json!({"tags": tags, "ssmCommandConfig": defaulted_ssm_command_config()}),
            );
            cases.push((case, arn));
        }

        // Every way of reaching the page: one unfiltered page, and pages of every size
        // from a single item up to more than the inventory holds.
        let held = cases.len();
        let mut pages = vec![(
            "one unfiltered page".to_string(),
            page(&mgn, kind.kind, kind.list, &json!({})).await,
        )];
        for size in [1usize, 2, held, held + 1] {
            pages.push((
                format!("pages of {size}"),
                every_page(&mgn, kind.kind, kind.list, &json!({}), size).await,
            ));
        }

        for (reached, items) in pages {
            assert_eq!(
                items.len(),
                held,
                "case {:?} ({reached}): the listing must carry every record, got {items:?}",
                kind.kind
            );
            for (case, arn) in &cases {
                let answered_by = format!("{} ({reached})", kind.list);
                let item = element_by_arn(case, &answered_by, &items, arn);
                assert_tag_container(case, &answered_by, &owed[arn]["tags"], &item);
                if let Some(member) = kind.aggregated_status {
                    assert_aggregated_health(case, &answered_by, member, &item);
                }
                if kind.reports_command_config {
                    assert_ssm_command_config(
                        case,
                        &answered_by,
                        &owed[arn]["ssmCommandConfig"],
                        &item,
                    );
                }
            }
        }
    }
}
