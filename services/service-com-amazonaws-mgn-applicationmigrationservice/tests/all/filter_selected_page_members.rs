// SPDX-License-Identifier: CC0-1.0

//! What the elements of a page a FILTER selected carry.
//!
//! THE RULE UNDER TEST: the projection that turns a stored record into a list element is
//! the same for every element of every page, so a member this service always
//! materialises — an aggregated status's `healthStatus`, a record's tag container, a
//! connector's effective `ssmCommandConfig` — is on each element whatever filter selected
//! the page, however many of the account's records that filter matched and wherever the
//! element sits on the page.
//!
//! Grounded in the model: `ApplicationAggregatedStatus.healthStatus` targets
//! `ApplicationHealthStatus`
//! (`smithy_query(query="shape",shape="com.amazonaws.mgn#ApplicationAggregatedStatus")`),
//! a record's `tags` targets `TagsMap`, a map of `@length` 0..50, so no entries is a
//! legal container rather than no container (`…shape="com.amazonaws.mgn#TagsMap"`), and
//! `Connector.ssmCommandConfig` targets `ConnectorSsmCommandConfig`, whose
//! `s3OutputEnabled` and `cloudWatchOutputEnabled` are both `@required`
//! (`…shape="com.amazonaws.mgn#ConnectorSsmCommandConfig"`).
//!
//! The sibling suites pin the other dimensions of the same rule:
//! `list_page_materialised_members.rs` the SIZE of the page, and
//! `materialised_members_on_every_answer.rs` the set of operations that answer a record —
//! whose assertions this suite reuses. What is new here is the SELECTION: every filter
//! `ListApplications` and `ListConnectors` model, each matching a strict subset of the
//! account's records, so the page under test is neither the whole inventory nor a single
//! item.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same
//! restJson1 deserialize → handle → serialize path a client drives. The harness (`Mgn`)
//! is the one `application_lifecycle.rs` defines.

use serde_json::{json, Map, Value};

use crate::application_lifecycle::Mgn;
use crate::materialised_members_on_every_answer::{
    answer, arn_of, assert_aggregated_health, assert_ssm_command_config, assert_tag_container,
    defaulted_ssm_command_config, element_by_arn, every_page, page, requested_tags,
};
use crate::wave_application_membership::associate;

/// One application the fixture below holds: the name the create asked for, so a row can
/// name the records it expects without quoting an id the service mints per run.
struct Created {
    /// The `applicationID` or `connectorID` the create minted.
    id: String,
    /// The ARN the create reported — what a page's elements are addressed by.
    arn: String,
    /// The tag container the create asked for, the empty map included.
    tags: Value,
}

/// The applications, the wave and the archival the application rows select over, created
/// through the service's own operations so the page reports what the writes left.
///
/// Five applications: two tagged and three not, two of them members of one wave, two of
/// them archived — so every filter below matches a strict subset of more than one.
struct ApplicationFixture {
    mgn: Mgn,
    /// Every application by the name its create asked for.
    by_name: Vec<(&'static str, Created)>,
    /// The `waveID` the two wave members belong to.
    wave_id: String,
}

impl ApplicationFixture {
    async fn build() -> Self {
        let mgn = Mgn::new();
        mgn.initialize().await;

        // Tag containers spanning the class: no member at all, an explicitly empty map,
        // one pair, several pairs.
        let requests: Vec<(&'static str, Value)> = vec![
            ("billing-app", json!({"name": "billing-app"})),
            ("payments-app", json!({"name": "payments-app", "tags": {}})),
            (
                "ledger-app",
                json!({"name": "ledger-app", "tags": {"env": "dev"}}),
            ),
            (
                "reporting-app",
                json!({"name": "reporting-app", "tags": {"env": "prod", "team": "migration"}}),
            ),
            (
                "retired-app",
                json!({"name": "retired-app", "description": "archived below"}),
            ),
        ];
        let mut by_name: Vec<(&'static str, Created)> = Vec::new();
        for (name, request) in &requests {
            let created = answer(&mgn, name, "CreateApplication", request, 201).await;
            by_name.push((
                name,
                Created {
                    id: created["applicationID"]
                        .as_str()
                        .unwrap_or_else(|| panic!("case {name:?}: no applicationID in {created:?}"))
                        .to_string(),
                    arn: arn_of(name, &created),
                    tags: requested_tags(request),
                },
            ));
        }

        // One wave holding two of the five, so the `waveIDs` filter selects a subset.
        let wave = answer(&mgn, "the fixture's wave", "CreateWave", &json!({"name": "pilot-wave"}), 201)
            .await;
        let wave_id = wave["waveID"]
            .as_str()
            .expect("the created wave reports its waveID")
            .to_string();
        let members: Vec<String> = ["ledger-app", "reporting-app"]
            .iter()
            .map(|name| Self::pick(&by_name, name).id.clone())
            .collect();
        associate(
            &mgn,
            "the fixture's wave membership",
            &json!({"waveID": wave_id, "applicationIDs": members}),
        )
        .await;

        // Two of the five archived, so each archival filter selects a subset of more
        // than one.
        for name in ["billing-app", "retired-app"] {
            let id = Self::pick(&by_name, name).id.clone();
            answer(&mgn, name, "ArchiveApplication", &json!({"applicationID": id}), 200).await;
        }

        Self {
            mgn,
            by_name,
            wave_id,
        }
    }

    /// The application created under `name`.
    fn pick<'a>(by_name: &'a [(&'static str, Created)], name: &str) -> &'a Created {
        by_name
            .iter()
            .find(|(created_as, _)| *created_as == name)
            .map(|(_, created)| created)
            .unwrap_or_else(|| panic!("the fixture holds no application named {name:?}"))
    }

    fn get(&self, name: &str) -> &Created {
        Self::pick(&self.by_name, name)
    }

    /// The `applicationID`s of the applications created under `names`.
    fn ids(&self, names: &[&str]) -> Vec<String> {
        names.iter().map(|name| self.get(name).id.clone()).collect()
    }
}

/// The selections `ListApplications`' filters make over the fixture: the filter a client
/// sends, and the applications — by the name their create asked for — the account's
/// records make it match. Each row differs along which filter members the request carries
/// and how many of the five records they select; the recorded two-application page is the
/// first row's shape.
fn application_selections(fixture: &ApplicationFixture) -> Vec<(&'static str, Value, Vec<&'static str>)> {
    let wave_id = fixture.wave_id.clone();
    vec![
        (
            "applicationIDs naming two of the five",
            json!({"filters": {"applicationIDs": fixture.ids(&["payments-app", "reporting-app"])}}),
            vec!["payments-app", "reporting-app"],
        ),
        (
            "applicationIDs naming the same two in the reverse order",
            json!({"filters": {"applicationIDs": fixture.ids(&["reporting-app", "payments-app"])}}),
            vec!["payments-app", "reporting-app"],
        ),
        (
            "applicationIDs naming one of the five",
            json!({"filters": {"applicationIDs": fixture.ids(&["ledger-app"])}}),
            vec!["ledger-app"],
        ),
        (
            "waveIDs naming the wave two of them belong to",
            json!({"filters": {"waveIDs": [wave_id.clone()]}}),
            vec!["ledger-app", "reporting-app"],
        ),
        (
            "isArchived=true, which two of them are",
            json!({"filters": {"isArchived": true}}),
            vec!["billing-app", "retired-app"],
        ),
        (
            "isArchived=false, which the other three are",
            json!({"filters": {"isArchived": false}}),
            vec!["payments-app", "ledger-app", "reporting-app"],
        ),
        (
            "applicationIDs and isArchived together",
            json!({
                "filters": {
                    "applicationIDs": fixture.ids(&["billing-app", "payments-app", "ledger-app"]),
                    "isArchived": false,
                },
            }),
            vec!["payments-app", "ledger-app"],
        ),
        (
            "waveIDs and applicationIDs together, matching one wave member",
            json!({
                "filters": {
                    "waveIDs": [wave_id],
                    "applicationIDs": fixture.ids(&["reporting-app", "billing-app"]),
                },
            }),
            vec!["reporting-app"],
        ),
        (
            "an empty applicationIDs list, which selects everything",
            json!({"filters": {"applicationIDs": []}}),
            vec![
                "billing-app",
                "payments-app",
                "ledger-app",
                "reporting-app",
                "retired-app",
            ],
        ),
    ]
}

/// The ARNs a page reported, in the order it reported them.
fn arns(items: &[Value]) -> Vec<String> {
    items
        .iter()
        .map(|item| item["arn"].as_str().unwrap_or("<absent>").to_string())
        .collect()
}

/// Every element of a `ListApplications` page a filter selected carries its aggregated
/// health and its tag container, for every filter the operation models and every subset
/// the account's applications make it match.
#[tokio::test]
async fn every_filter_selected_application_carries_health_and_tags() {
    let fixture = ApplicationFixture::build().await;

    for (case, request, expected) in application_selections(&fixture) {
        let owed: Map<String, Value> = expected
            .iter()
            .map(|name| {
                let created = fixture.get(name);
                (created.arn.clone(), created.tags.clone())
            })
            .collect();

        // The selection reached as one page, and followed through pages smaller than it:
        // the projection is the same whichever page an element arrives on.
        let mut pages = vec![(
            case.to_string(),
            page(&fixture.mgn, case, "ListApplications", &request).await,
        )];
        for size in [1usize, 2, expected.len(), expected.len() + 1] {
            pages.push((
                format!("{case}, pages of {size}"),
                every_page(&fixture.mgn, case, "ListApplications", &request, size).await,
            ));
        }

        for (reached, items) in pages {
            assert_eq!(
                arns(&items).len(),
                expected.len(),
                "case {reached:?}: the filter selects {expected:?}, got {:?}",
                arns(&items)
            );
            for name in &expected {
                let created = fixture.get(name);
                let answered_by = format!("ListApplications ({reached})");
                let item = element_by_arn(name, &answered_by, &items, &created.arn);
                assert_aggregated_health(
                    name,
                    &answered_by,
                    "applicationAggregatedStatus",
                    &item,
                );
                assert_tag_container(
                    name,
                    &answered_by,
                    owed.get(&created.arn).expect("the row owes this element"),
                    &item,
                );
            }
        }
    }
}

/// The connectors the connector rows select over: three, created with command
/// configurations from none at all through both destinations named, and tag containers
/// from empty to several pairs.
async fn connector_fixture() -> (Mgn, Vec<(&'static str, Created, Value)>) {
    let mgn = Mgn::new();
    mgn.initialize().await;

    let requests = vec![
        (
            "implicit",
            json!({"name": "implicit", "ssmInstanceID": "mi-00000000000000001"}),
        ),
        (
            "explicit-off",
            json!({
                "name": "explicit-off",
                "ssmInstanceID": "mi-00000000000000002",
                "ssmCommandConfig": {"s3OutputEnabled": false, "cloudWatchOutputEnabled": false},
                "tags": {"env": "dev"},
            }),
        ),
        (
            "both-on",
            json!({
                "name": "both-on",
                "ssmInstanceID": "i-A1b2C3d4E5f6G7h8I",
                "ssmCommandConfig": {
                    "s3OutputEnabled": true,
                    "outputS3BucketName": "migration-logs",
                    "cloudWatchOutputEnabled": true,
                    "cloudWatchLogGroupName": "/mgn/connector",
                },
            }),
        ),
    ];

    let mut created_connectors: Vec<(&'static str, Created, Value)> = Vec::new();
    for (name, request) in requests {
        let created = answer(&mgn, name, "CreateConnector", &request, 201).await;
        let config = request
            .get("ssmCommandConfig")
            .cloned()
            .unwrap_or_else(defaulted_ssm_command_config);
        created_connectors.push((
            name,
            Created {
                id: created["connectorID"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {name:?}: no connectorID in {created:?}"))
                    .to_string(),
                arn: arn_of(name, &created),
                tags: requested_tags(&request),
            },
            config,
        ));
    }
    (mgn, created_connectors)
}

/// Every element of a `ListConnectors` page the `connectorIDs` filter selected carries
/// `ssmCommandConfig` — the defaulted structure with both `@required` booleans `false`
/// when the create named none — and its tag container, for every subset the filter
/// matches.
#[tokio::test]
async fn every_filter_selected_connector_carries_its_command_config_and_tags() {
    let (mgn, connectors) = connector_fixture().await;
    let id_of = |name: &str| {
        connectors
            .iter()
            .find(|(created_as, _, _)| *created_as == name)
            .map(|(_, created, _)| created.id.clone())
            .unwrap_or_else(|| panic!("the fixture holds no connector named {name:?}"))
    };

    let selections: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "connectorIDs naming two of the three",
            json!({"filters": {"connectorIDs": [id_of("implicit"), id_of("both-on")]}}),
            vec!["implicit", "both-on"],
        ),
        (
            "connectorIDs naming the same two in the reverse order",
            json!({"filters": {"connectorIDs": [id_of("both-on"), id_of("implicit")]}}),
            vec!["implicit", "both-on"],
        ),
        (
            "connectorIDs naming one of the three",
            json!({"filters": {"connectorIDs": [id_of("explicit-off")]}}),
            vec!["explicit-off"],
        ),
        (
            "an empty connectorIDs list, which selects everything",
            json!({"filters": {"connectorIDs": []}}),
            vec!["implicit", "explicit-off", "both-on"],
        ),
    ];

    for (case, request, expected) in selections {
        let mut pages = vec![(
            case.to_string(),
            page(&mgn, case, "ListConnectors", &request).await,
        )];
        for size in [1usize, 2, expected.len(), expected.len() + 1] {
            pages.push((
                format!("{case}, pages of {size}"),
                every_page(&mgn, case, "ListConnectors", &request, size).await,
            ));
        }

        for (reached, items) in pages {
            assert_eq!(
                items.len(),
                expected.len(),
                "case {reached:?}: the filter selects {expected:?}, got {:?}",
                arns(&items)
            );
            for name in &expected {
                let (_, created, config) = connectors
                    .iter()
                    .find(|(created_as, _, _)| created_as == name)
                    .expect("the row names a created connector");
                let answered_by = format!("ListConnectors ({reached})");
                let item = element_by_arn(name, &answered_by, &items, &created.arn);
                assert_ssm_command_config(name, &answered_by, config, &item);
                assert_tag_container(name, &answered_by, &created.tags, &item);
            }
        }
    }
}
