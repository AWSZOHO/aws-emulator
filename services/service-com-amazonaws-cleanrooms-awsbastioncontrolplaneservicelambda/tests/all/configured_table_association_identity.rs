// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the IDENTITY a configured table association carries.
//!
//! The rule under test: a configured table association is the one link between one
//! configured table and one membership, so the identity it carries within that membership
//! is the id of the configured table it associates — the `id` the create reports, the
//! trailing segment of the membership-scoped `arn` it reports, and the
//! `configuredTableAssociationIdentifier` every later call of that membership addresses it
//! by are all that one value, which is why the model documents that identifier as
//! "Currently accepts the configured table ID"
//! (`GetConfiguredTableAssociationInput$configuredTableAssociationIdentifier`,
//! `DeleteConfiguredTableAssociationInput$configuredTableAssociationIdentifier`). It
//! follows that a membership holds at most ONE association per configured table, and that
//! the same configured table associated in another membership of its owner is another
//! association carrying that same identity under its own membership-scoped ARN.
//!
//! The table varies what the rule generalises over: how many associations the membership
//! already holds when the association under test is created (so a response cannot be
//! correlated by being the only one), which of them is read back, the alias, the
//! description and the tags the create carries, and the `TableReference` variant and the
//! `AnalysisMethod` of the configured table behind it. Every request goes over the wire
//! through the same `MultiServiceRouter` the production router uses.

use serde_json::{json, Value};

use super::cleanrooms_collaboration_lifecycle::{
    account_id, error_code, is_model_uuid, minimal_collaboration, Emulator,
};
use super::cleanrooms_configured_table::create_body;
use super::configured_table_association_identifier_forms::association_arn;
use super::resource_tags::label as arn_label;

/// One row: a membership holding `tables` configured tables, each associated once, with
/// the association at `read_back` the one the row reads back and configures.
struct Case {
    label: &'static str,
    /// The `(TableReferenceType, AnalysisMethod)` of each configured table the row
    /// creates, one entry per association — catalog source: the model shapes
    /// `TableReferenceType` and `AnalysisMethod`, as
    /// `super::cleanrooms_configured_table::table_reference` renders them.
    tables: Vec<(&'static str, &'static str)>,
    /// Which of the row's associations is the one it reads back and configures.
    read_back: usize,
    description: Option<&'static str>,
    tags: Option<Value>,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "the only association of the membership",
            tables: vec![("GLUE", "DIRECT_QUERY")],
            read_back: 0,
            description: None,
            tags: None,
        },
        Case {
            label: "the first of three, read back after the others exist",
            tables: vec![
                ("GLUE", "DIRECT_QUERY"),
                ("ATHENA", "DIRECT_JOB"),
                ("SNOWFLAKE", "MULTIPLE"),
            ],
            read_back: 0,
            description: Some("the association the row reads back"),
            tags: None,
        },
        Case {
            label: "the last of three, created when the membership already holds two",
            tables: vec![
                ("DATABRICKS", "DIRECT_QUERY"),
                ("GLUE", "MULTIPLE"),
                ("GLUE", "DIRECT_JOB"),
            ],
            read_back: 2,
            description: None,
            tags: Some(json!({ "team": "data" })),
        },
        Case {
            label: "the middle of five",
            tables: vec![
                ("GLUE", "DIRECT_QUERY"),
                ("ATHENA", "DIRECT_QUERY"),
                ("SNOWFLAKE", "DIRECT_JOB"),
                ("DATABRICKS", "MULTIPLE"),
                ("GLUE", "DIRECT_JOB"),
            ],
            read_back: 2,
            description: Some("the middle one"),
            tags: Some(json!({ "team": "data", "tier": "gold" })),
        },
    ]
}

impl Emulator {
    async fn associate(&self, membership_id: &str, body: Value) -> (u16, Value) {
        self.call(
            "POST",
            &format!("/memberships/{membership_id}/configuredTableAssociations"),
            Some(body),
        )
        .await
    }
}

/// A collaboration and the caller's membership in it.
async fn a_membership(emulator: &Emulator, label: &str) -> String {
    let (status, created) = emulator
        .create_collaboration(minimal_collaboration(label))
        .await;
    assert_eq!(
        status, 200,
        "setup {label:?}: expected CreateCollaboration 200, got {status} with {created}"
    );
    let collaboration_id = created["collaboration"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {label:?}: no collaboration.id in {created}"))
        .to_string();

    let (status, joined) = emulator
        .create_membership(json!({
            "collaborationIdentifier": collaboration_id,
            "queryLogStatus": "ENABLED",
        }))
        .await;
    assert_eq!(
        status, 200,
        "setup {label:?}: expected CreateMembership 200, got {status} with {joined}"
    );
    joined["membership"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {label:?}: no membership.id in {joined}"))
        .to_string()
}

/// A configured table of the caller's account.
async fn a_configured_table(
    emulator: &Emulator,
    label: &str,
    table_type: &str,
    analysis_method: &str,
) -> String {
    let (status, table) = emulator
        .create_configured_table(create_body(label, table_type, analysis_method, None, 3))
        .await;
    assert_eq!(
        status, 200,
        "setup {label:?}: expected CreateConfiguredTable 200, got {status} with {table}"
    );
    table["configuredTable"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {label:?}: no configuredTable.id in {table}"))
        .to_string()
}

/// An IAM role ARN of the caller's account, in the form the model's `RoleArn` pattern
/// declares.
fn passable_role() -> String {
    format!("arn:aws:iam::{}:role/clean-rooms-table-role", account_id())
}

#[tokio::test]
async fn a_create_reports_the_identity_of_the_association_it_created() {
    for (row, case) in cases().into_iter().enumerate() {
        let label = case.label;
        let emulator = Emulator::new();
        let membership_id = a_membership(&emulator, &format!("identity{row}")).await;

        // Every association of the row, created in order, so the one under test is not the
        // only one the membership holds and cannot be correlated by being the only record.
        let mut table_ids = Vec::new();
        let mut reported = Vec::new();
        for (index, (table_type, analysis_method)) in case.tables.iter().enumerate() {
            let table_id = a_configured_table(
                &emulator,
                &format!("identity{row}_table_{index}"),
                table_type,
                analysis_method,
            )
            .await;
            let mut body = json!({
                "name": format!("sales_{index}"),
                "configuredTableIdentifier": table_id,
                "roleArn": passable_role(),
            });
            if index == case.read_back {
                if let Some(description) = case.description {
                    body["description"] = json!(description);
                }
                if let Some(tags) = case.tags.clone() {
                    body["tags"] = tags;
                }
            }
            let (status, created) = emulator.associate(&membership_id, body).await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected CreateConfiguredTableAssociation 200 for \
                 association {index}, got {status} with {created}"
            );
            table_ids.push(table_id);
            reported.push(created["configuredTableAssociation"].clone());
        }

        // The identity every create reported is the identity of the configured table it
        // was asked to associate — in the `id` member and in the ARN's trailing segment
        // alike.
        for (index, association) in reported.iter().enumerate() {
            let table_id = &table_ids[index];
            assert_eq!(
                association["id"].as_str(),
                Some(table_id.as_str()),
                "case {label:?}: association {index} must carry the identity of the table \
                 it associates ({table_id}), got {}",
                association["id"]
            );
            assert!(
                is_model_uuid(table_id),
                "case {label:?}: association {index} must carry a model UUID, got \
                 {table_id:?}"
            );
            assert_eq!(
                association["arn"].as_str(),
                Some(association_arn(&membership_id, table_id).as_str()),
                "case {label:?}: association {index} must report the membership-scoped ARN \
                 of that identity, got {}",
                association["arn"]
            );
            assert_eq!(
                association["configuredTableId"].as_str(),
                Some(table_id.as_str()),
                "case {label:?}: association {index} must report the table it associates, \
                 got {}",
                association["configuredTableId"]
            );
        }

        // And the identity the create handed back addresses exactly the association that
        // create stored: the one under the alias it asked for, with the members it sent.
        let under_test = &reported[case.read_back];
        let identity = under_test["id"].as_str().expect("the reported identity");
        let (status, read) = emulator.read_association(&membership_id, identity).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected GetConfiguredTableAssociation 200 for the identity \
             the create reported, got {status} with {read}"
        );
        assert_eq!(
            read["configuredTableAssociation"], *under_test,
            "case {label:?}: the identity must read back the association the create \
             stored, got {}",
            read["configuredTableAssociation"]
        );
        assert_eq!(
            read["configuredTableAssociation"]["name"].as_str(),
            Some(format!("sales_{}", case.read_back).as_str()),
            "case {label:?}: the identity must address the alias the create asked for, got {}",
            read["configuredTableAssociation"]["name"]
        );
        assert_eq!(
            read["configuredTableAssociation"]["description"].as_str(),
            case.description,
            "case {label:?}: expected description {:?}, got {}",
            case.description,
            read["configuredTableAssociation"]["description"]
        );

        // The listing reports the same identity for the same record.
        let (status, list) = emulator
            .call(
                "GET",
                &format!("/memberships/{membership_id}/configuredTableAssociations"),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected ListConfiguredTableAssociations 200, got {status} \
             with {list}"
        );
        let summaries = list["configuredTableAssociationSummaries"]
            .as_array()
            .unwrap_or_else(|| panic!("case {label:?}: no summaries in {list}"));
        let identities: Vec<&str> = summaries
            .iter()
            .map(|summary| summary["id"].as_str().unwrap_or_default())
            .collect();
        let expected: Vec<&str> = table_ids.iter().map(String::as_str).collect();
        assert_eq!(
            identities, expected,
            "case {label:?}: the listing must report the stored identities, got \
             {identities:?}"
        );

        // The tags the create carried are reachable under the ARN it reported, so an
        // ARN-addressed call reaches the association that was created.
        if let Some(tags) = case.tags.clone() {
            let arn = under_test["arn"].as_str().expect("the reported ARN");
            let (status, listed) = emulator
                .call("GET", &format!("/tags/{}", arn_label(arn)), None)
                .await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected ListTagsForResource 200 for the reported ARN, \
                 got {status} with {listed}"
            );
            assert_eq!(
                listed["tags"], tags,
                "case {label:?}: the reported ARN must carry the tags the create set, got {}",
                listed["tags"]
            );
        }
    }
}

#[tokio::test]
async fn one_identity_per_configured_table_per_membership() {
    let emulator = Emulator::new();
    let membership_id = a_membership(&emulator, "one-identity").await;
    let other_membership_id = a_membership(&emulator, "one-identity-other").await;
    let table_id = a_configured_table(&emulator, "one_identity_table", "GLUE", "DIRECT_QUERY").await;

    let (status, created) = emulator
        .associate(
            &membership_id,
            json!({
                "name": "sales",
                "configuredTableIdentifier": table_id,
                "roleArn": passable_role(),
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup: expected CreateConfiguredTableAssociation 200, got {status} with {created}"
    );

    // Rows: the alias the association already holds, and a second alias over the same
    // configured table. The identity is the table's, so both name the association this
    // membership already holds of that table.
    for (case, alias) in [
        ("the alias it was created under", "sales"),
        ("another alias over the same table", "sales_again"),
    ] {
        let (status, refused) = emulator
            .associate(
                &membership_id,
                json!({
                    "name": alias,
                    "configuredTableIdentifier": table_id,
                    "roleArn": passable_role(),
                }),
            )
            .await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected 409 for a table this membership already associates, \
             got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ConflictException",
            "case {case:?}: expected ConflictException, got {refused}"
        );
        assert_eq!(
            refused["resourceId"].as_str(),
            Some(table_id.as_str()),
            "case {case:?}: the conflict must name the association already held, got {}",
            refused["resourceId"]
        );
    }

    // ANOTHER membership associating the same table is another association: it carries the
    // same identity under its own membership-scoped ARN, and the first one is untouched.
    let (status, elsewhere) = emulator
        .associate(
            &other_membership_id,
            json!({
                "name": "sales",
                "configuredTableIdentifier": table_id,
                "roleArn": passable_role(),
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case another membership: the same table must be associable there, got {status} \
         with {elsewhere}"
    );
    for (case, membership) in [
        ("the first membership", membership_id.as_str()),
        ("the second membership", other_membership_id.as_str()),
    ] {
        let (status, read) = emulator.read_association(membership, &table_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the identity must read back under its own membership, got \
             {status} with {read}"
        );
        let association = &read["configuredTableAssociation"];
        assert_eq!(
            association["id"].as_str(),
            Some(table_id.as_str()),
            "case {case:?}: expected the table's identity, got {}",
            association["id"]
        );
        assert_eq!(
            association["arn"].as_str(),
            Some(association_arn(membership, &table_id).as_str()),
            "case {case:?}: expected the ARN nested in that membership, got {}",
            association["arn"]
        );
        assert_eq!(
            association["membershipId"].as_str(),
            Some(membership),
            "case {case:?}: expected the association of that membership, got {}",
            association["membershipId"]
        );
    }
}
