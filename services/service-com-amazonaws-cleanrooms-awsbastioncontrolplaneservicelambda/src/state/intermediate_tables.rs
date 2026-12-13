// SPDX-License-Identifier: CC0-1.0

//! The INTERMEDIATE TABLES a membership holds.
//!
//! An intermediate table is "created in a membership" and "owned by the member with the
//! CAN_QUERY ability" (`smithy_query(query="doc",shape="CreateIntermediateTable")`), so it is a
//! sub-resource of ONE membership, addressed under it by every operation that reaches one, and
//! created only by the account the collaboration granted that ability.
//!
//! What is stored is the modelled [`IntermediateTable`] as-is, like every other membership
//! sub-resource of this service: every one of its members is absolute (nothing about it depends
//! on who is asking), so a read reports it without deriving anything per caller. The members a
//! table carries only once an analysis has RUN over it — its `schema`, which
//! `IntermediateTable$schema` documents as "available after the table has been successfully
//! populated", its active `intermediateTableVersion` and the base tables that version read —
//! are therefore absent on a table nothing has populated yet, rather than asserted empty.
//!
//! Insertion order is kept in `intermediate_table_order`, like every other resource of this
//! service, so a listing pages deterministically; `intermediate_table_by_name` is the index that
//! makes a repeat create under one name a conflict rather than a second resource.

use super::*;

use crate::ops::types::{IntermediateTable, PopulationAnalysisConfiguration};

/// The largest number of intermediate tables the store holds, for the same reason as
/// [`MAX_COLLABORATIONS`]: `CreateIntermediateTable` is the only operation that adds one, every
/// one it adds lives for the life of the process so `GetIntermediateTable` can still answer for
/// it, and past the cap the service answers the `ServiceQuotaExceededException` (HTTP 402)
/// `CreateIntermediateTable` declares. The number is the EMULATOR's own bound, not a published
/// AWS default.
pub const MAX_INTERMEDIATE_TABLES: usize = 5_000;

/// The `IntermediateTableStatus` a table that has only been CREATED reports (model shape
/// `IntermediateTableStatus`: CREATED | POPULATE_STARTED | POPULATE_SUCCESS | POPULATE_FAILED |
/// DISALLOWED_BY_DATA_PROVIDER | BASE_TABLE_REMOVED | RETENTION_PERIOD_EXPIRED).
///
/// The catalog's other six statuses are reached by something happening TO the table — a
/// population analysis being started and settling, the data provider disallowing it, a base
/// table going away, the retention period running out — so a table a create has just minted
/// stays in this one until one of those does. Nothing the clock owes moves it: populating the
/// table is a call (`PopulateIntermediateTable`), not a transition.
pub const INTERMEDIATE_TABLE_STATUS_CREATED: &str = "CREATED";

/// The input member whose value identifies the analysis that populates the table, named as a
/// refusal about that member names it.
pub const POPULATION_ANALYSIS_SQL_MEMBER: &str = "populationAnalysisConfiguration.sqlParameters";

/// `arn:aws:cleanrooms:<region>:<account>:membership/<membership id>/intermediatetable/<id>`,
/// the form the model's `IntermediateTableArn` pattern declares — a table is a sub-resource of
/// the membership it was created under, so its ARN is nested in that membership's.
pub fn intermediate_table_arn(region: &str, membership_id: &str, id: &str) -> String {
    ::engine::emulator_arn(
        ARN_SERVICE,
        region,
        &format!("membership/{membership_id}/intermediatetable/{id}"),
    )
}

/// The message `CreateIntermediateTable` reports when the membership already holds a table under
/// the name the request carries.
///
/// The display name identifies a table within its membership, so the conflict is reported as the
/// stored table already existing in that membership — in the one sentence every
/// membership-scoped create of this service reports
/// ([`resource_exists_in_membership_message`]), with the id the service minted for the table that
/// is in the way read from the store. The resource CLASS in that sentence is
/// [`INTERMEDIATE_TABLE_CONFLICT_CLASS`].
pub fn intermediate_table_exists_message(intermediate_table_id: &str, membership_id: &str) -> String {
    resource_exists_in_membership_message(
        &resource_with_id(INTERMEDIATE_TABLE_CONFLICT_CLASS, intermediate_table_id),
        membership_id,
    )
}

/// How a conflict about an intermediate table names the resource class that is in the way.
///
/// UNVERIFIED against the model: the `ResourceType` catalog names no intermediate table at all
/// (`smithy_query(query="shape",shape="ResourceType")`), and no documentation of the operation
/// states the sentence, so this class name is the wording the service states such a conflict by
/// rather than a quote from the model — a later reader should treat it as a choice, not a
/// published value.
const INTERMEDIATE_TABLE_CONFLICT_CLASS: &str = "IntermediateTableItem";

/// The message every operation that addresses a stored intermediate table reports when the
/// identifier names none under the membership in the path.
///
/// One sentence in the frame this service states a missing membership sub-resource in — the
/// frame [`analysis_template_not_found_message`] carries for the same kind of miss, a
/// sub-resource addressed by its own id under the membership that holds it. Composed from the
/// request's two identifiers, verbatim: a table is a sub-resource of ONE membership, so the
/// membership is what says the lookup failed in that membership's namespace rather than that the
/// id exists nowhere.
pub fn intermediate_table_not_found_message(
    intermediate_table_id: &str,
    membership_id: &str,
) -> String {
    format!(
        "No intermediate table found with id {intermediate_table_id} for membership {membership_id}"
    )
}

/// Why `configuration` identifies no single analysis to populate the table with, or `None` when
/// it identifies exactly one.
///
/// `PopulationAnalysisSqlParameters` carries the SQL either inline (`queryString`) or by
/// reference (`analysisTemplateArn`) and BOTH members are optional in the shape, so a
/// configuration naming neither, or both, identifies no one analysis. The rule is the one
/// [`sql_analysis_selection_refusal`] states for every shape of this service that carries the
/// pair, so this adds only what the analysis is FOR. The job variant states its reference in a
/// required member, so the model already settles it.
pub fn population_analysis_refusal(
    configuration: &PopulationAnalysisConfiguration,
) -> Option<SqlAnalysisSelection> {
    let PopulationAnalysisConfiguration::sqlParameters(sql) = configuration else {
        return None;
    };
    sql_analysis_selection_refusal(
        sql.query_string.as_deref(),
        sql.analysis_template_arn.as_deref(),
        POPULATION_ANALYSIS_SQL_MEMBER,
        "the analysis that populates the intermediate table",
    )
}

impl ComAmazonawsCleanroomsAwsbastioncontrolplaneservicelambdaState {
    /// The table `membership_id` holds under `name`, if any. The display name is the label a
    /// membership's intermediate tables are told apart by, so two of one membership cannot share
    /// one.
    pub fn intermediate_table_named(
        &self,
        membership_id: &str,
        name: &str,
    ) -> Option<&IntermediateTable> {
        let id = self
            .intermediate_table_by_name
            .get(&(membership_id.to_string(), name.to_string()))?;
        self.intermediate_tables.get(id)
    }

    /// The table `id` names, scoped to `membership_id`: a table is a sub-resource of exactly one
    /// membership, so one of another membership names nothing here.
    pub fn intermediate_table_in(&self, membership_id: &str, id: &str) -> Option<&IntermediateTable> {
        self.intermediate_tables
            .get(id)
            .filter(|table| table.membership_id == membership_id)
    }

    /// Every table of `membership_id` in creation order — the order a listing pages in.
    pub fn intermediate_tables_of_membership(&self, membership_id: &str) -> Vec<&IntermediateTable> {
        self.intermediate_table_order
            .iter()
            .filter_map(|id| self.intermediate_tables.get(id))
            .filter(|table| table.membership_id == membership_id)
            .collect()
    }

    /// Store `table` and index it by the name its membership holds it under.
    pub fn insert_intermediate_table(&mut self, table: IntermediateTable) {
        let id = table.id.clone();
        self.intermediate_table_by_name
            .insert((table.membership_id.clone(), table.name.clone()), id.clone());
        self.intermediate_tables.insert(id.clone(), table);
        self.intermediate_table_order.push(id);
    }

    /// Drop the intermediate table `id` — the record, its order entry, its name index entry and
    /// its tags — and answer whether one was held.
    pub fn remove_intermediate_table(&mut self, id: &str) -> bool {
        let Some(table) = self.intermediate_tables.remove(id) else {
            return false;
        };
        self.intermediate_table_order.retain(|held| held != id);
        // The uniqueness entry goes with the record, so the membership can hold a new table
        // under this name afterwards.
        self.intermediate_table_by_name
            .remove(&(table.membership_id.clone(), table.name.clone()));
        // Tags are keyed by the resource's ARN, so they go with the resource rather than staying
        // reachable through an ARN nothing is stored at.
        self.tags.remove(&table.arn);
        true
    }

    /// Drop every intermediate table of `membership_id`.
    ///
    /// A table is a sub-resource of ONE membership (every operation that addresses one does so
    /// under that membership), so it is not reachable once the membership is gone: it goes with
    /// it rather than staying behind, counting against the store's cap, holding its tags alive
    /// and being served by a membership-scoped listing. The same rule the ID mapping tables of a
    /// membership follow ([`Self::remove_id_mapping_tables_of`]).
    pub fn remove_intermediate_tables_of(&mut self, membership_id: &str) {
        let ids: Vec<String> = self
            .intermediate_tables
            .values()
            .filter(|table| table.membership_id == membership_id)
            .map(|table| table.id.clone())
            .collect();
        for id in ids {
            self.remove_intermediate_table(&id);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::{json, Value};

    use crate::state::test_emulator::{at, error_code, error_message, Emulator};

    /// A collaboration whose creator holds `abilities`, and the creator's membership in it, as
    /// every row below needs.
    async fn collaboration_and_membership(
        emulator: &Emulator,
        name: &str,
        abilities: &[&str],
    ) -> (String, String) {
        let (status, collaboration) = emulator
            .cleanrooms(
                "POST",
                "/collaborations",
                Some(json!({
                    "name": name,
                    "creatorDisplayName": "intermediate-owner",
                    "creatorMemberAbilities": abilities,
                    "members": [],
                    "queryLogStatus": "DISABLED",
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateCollaboration({name:?}) answered {collaboration}"
        );
        let collaboration_id = at(&collaboration, "/collaboration/id").to_string();

        let (status, membership) = emulator
            .cleanrooms(
                "POST",
                "/memberships",
                Some(json!({
                    "collaborationIdentifier": collaboration_id,
                    "queryLogStatus": "DISABLED",
                })),
            )
            .await;
        assert_eq!(status, 200, "CreateMembership answered {membership}");
        let membership_id = at(&membership, "/membership/id").to_string();
        (collaboration_id, membership_id)
    }

    /// Create one intermediate table in `membership_id`.
    async fn create(emulator: &Emulator, membership_id: &str, body: Value) -> (u16, Value) {
        emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/intermediateTables"),
                Some(body),
            )
            .await
    }

    /// Read one intermediate table back through `GetIntermediateTable`.
    async fn get(emulator: &Emulator, membership_id: &str, table_id: &str) -> (u16, Value) {
        emulator
            .cleanrooms(
                "GET",
                &format!("/memberships/{membership_id}/intermediateTables/{table_id}"),
                None,
            )
            .await
    }

    /// A create persists the table it reports, whichever shape the request takes: the response is
    /// the stored resource, and a read of the same identifier reports it unchanged.
    ///
    /// The rows differ along everything the create generalises over — which member of the
    /// `PopulationAnalysisConfiguration` union names the analysis, whether the optional
    /// description, KMS key, retention and tags are carried, and the published bounds of
    /// `retentionInDays` (range 1..365, from
    /// `smithy_query(query="operation",operation="CreateIntermediateTable")`).
    #[tokio::test]
    async fn create_persists_the_intermediate_table_a_read_reports() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "intermediate-create", &["CAN_QUERY"]).await;
        let template_arn = format!(
            "arn:aws:cleanrooms:us-east-1:{}:membership/{membership_id}/analysistemplate/{}",
            ::engine::emulator_account_id(),
            "11111111-1111-1111-1111-111111111111"
        );

        struct Row {
            label: &'static str,
            body: Value,
            description: Option<&'static str>,
            kms_key_arn: Option<&'static str>,
            retention_in_days: Option<i64>,
            /// The tags the create persists for this row, as a sorted map — empty for a row
            /// that carries none.
            tags: BTreeMap<String, String>,
        }

        let rows = vec![
            Row {
                label: "sql query string only",
                body: json!({
                    "name": "inline sql",
                    "populationAnalysisConfiguration": {
                        "sqlParameters": { "queryString": "SELECT a FROM people" }
                    },
                }),
                description: None,
                kms_key_arn: None,
                retention_in_days: None,
                tags: BTreeMap::new(),
            },
            Row {
                label: "sql by analysis template reference, every option carried",
                body: json!({
                    "name": "sql by reference",
                    "description": "the reference row",
                    "populationAnalysisConfiguration": {
                        "sqlParameters": { "analysisTemplateArn": template_arn }
                    },
                    "kmsKeyArn": "arn:aws:kms:us-east-1:111122223333:key/abc-123",
                    "retentionInDays": 365,
                    "tags": { "owner": "analytics", "env": "test" },
                }),
                description: Some("the reference row"),
                kms_key_arn: Some("arn:aws:kms:us-east-1:111122223333:key/abc-123"),
                retention_in_days: Some(365),
                tags: BTreeMap::from([
                    ("owner".to_string(), "analytics".to_string()),
                    ("env".to_string(), "test".to_string()),
                ]),
            },
            Row {
                label: "job parameters, retention at the lower bound",
                body: json!({
                    "name": "job analysis",
                    "populationAnalysisConfiguration": {
                        "jobParameters": { "analysisTemplateArn": template_arn }
                    },
                    "retentionInDays": 1,
                }),
                description: None,
                kms_key_arn: None,
                retention_in_days: Some(1),
                tags: BTreeMap::new(),
            },
        ];

        for row in &rows {
            let label = row.label;
            let name = row.body["name"].as_str().expect("the row's name").to_string();
            let (status, created) = create(&emulator, &membership_id, row.body.clone()).await;
            assert_eq!(status, 200, "case {label:?}: create answered {created}");

            let table = &created["intermediateTable"];
            let id = at(table, "/id").to_string();
            assert_eq!(
                id.len(),
                36,
                "case {label:?}: the id must be a UUID, got {id:?}"
            );
            assert_eq!(
                at(table, "/arn"),
                format!(
                    "arn:aws:cleanrooms:us-east-1:{}:membership/{membership_id}/intermediatetable/{id}",
                    ::engine::emulator_account_id()
                ),
                "case {label:?}: the ARN must nest the table in its membership, got {table}"
            );
            assert_eq!(
                at(table, "/name"),
                name,
                "case {label:?}: the created table must carry the requested name, got {table}"
            );
            assert_eq!(
                at(table, "/membershipId"),
                membership_id,
                "case {label:?}: the table must report its membership, got {table}"
            );
            assert_eq!(
                at(table, "/collaborationId"),
                collaboration_id,
                "case {label:?}: the table must report its collaboration, got {table}"
            );
            assert_eq!(
                at(table, "/status"),
                "CREATED",
                "case {label:?}: a table nothing has populated is CREATED, got {table}"
            );
            assert_eq!(
                table.get("description").and_then(Value::as_str),
                row.description,
                "case {label:?}: expected description {:?}, got {table}",
                row.description
            );
            assert_eq!(
                table.get("kmsKeyArn").and_then(Value::as_str),
                row.kms_key_arn,
                "case {label:?}: expected kmsKeyArn {:?}, got {table}",
                row.kms_key_arn
            );
            assert_eq!(
                table.get("retentionInDays").and_then(Value::as_i64),
                row.retention_in_days,
                "case {label:?}: expected retentionInDays {:?}, got {table}",
                row.retention_in_days
            );
            assert_eq!(
                table["populationAnalysisConfiguration"],
                row.body["populationAnalysisConfiguration"],
                "case {label:?}: the table must report the analysis it was configured with, got \
                 {table}"
            );
            assert!(
                table.get("schema").is_none() && table.get("intermediateTableVersion").is_none(),
                "case {label:?}: a table nothing has populated reports no schema and no active \
                 version, got {table}"
            );

            // The response is the PERSISTED resource: a read of the same identifier reports it.
            let (status, read) = get(&emulator, &membership_id, &id).await;
            assert_eq!(status, 200, "case {label:?}: get answered {read}");
            assert_eq!(
                read["intermediateTable"], *table,
                "case {label:?}: the read must report the created table, got {read}"
            );

            // The tags the create carried are persisted in the ONE ARN-keyed tag set the
            // tagging slice reads and writes, under the ARN the service minted for the table —
            // so the create's tags and a later tag write are one set and not two. The table is
            // a resource that slice resolves at that ARN, like every other kind this service
            // persists an ARN for.
            let arn = at(table, "/arn").to_string();
            let store = emulator.store();
            let (held, stored_tags) = {
                let guard = store.lock();
                (
                    guard.holds_resource_at_arn(&arn),
                    BTreeMap::from_iter(guard.tags_of(&arn)),
                )
            };
            assert!(
                held,
                "case {label:?}: the tagging slice must resolve the created table at {arn}"
            );
            assert_eq!(
                stored_tags, row.tags,
                "case {label:?}: expected the tags the create carried, got {stored_tags:?}"
            );
        }

        // Each row is one stored table of the membership, in creation order.
        let stored = emulator.store();
        let held: Vec<String> = stored
            .lock()
            .intermediate_tables_of_membership(&membership_id)
            .iter()
            .map(|table| table.name.clone())
            .collect();
        assert_eq!(
            held,
            vec![
                "inline sql".to_string(),
                "sql by reference".to_string(),
                "job analysis".to_string()
            ],
            "the membership must hold one table per create, in creation order, got {held:?}"
        );
    }

    /// The name identifies a table within its membership, so a second create under a name the
    /// membership already holds is refused as a conflict instead of minting a second table — and
    /// the same name in ANOTHER membership is a different table.
    #[tokio::test]
    async fn a_repeat_name_in_one_membership_is_a_conflict() {
        let emulator = Emulator::new();
        let (_, membership_id) =
            collaboration_and_membership(&emulator, "intermediate-conflict", &["CAN_QUERY"]).await;
        let (_, other_membership_id) =
            collaboration_and_membership(&emulator, "intermediate-conflict-other", &["CAN_QUERY"])
                .await;

        let body = json!({
            "name": "shared name",
            "populationAnalysisConfiguration": {
                "sqlParameters": { "queryString": "SELECT a FROM people" }
            },
        });

        let (status, created) = create(&emulator, &membership_id, body.clone()).await;
        assert_eq!(status, 200, "the first create answered {created}");
        let first_id = at(&created["intermediateTable"], "/id").to_string();

        let (status, refused) = create(&emulator, &membership_id, body.clone()).await;
        assert_eq!(status, 409, "the repeat create answered {refused}");
        assert_eq!(
            error_code(&refused),
            "ConflictException",
            "the repeat create must be a conflict, got {refused}"
        );
        assert_eq!(
            error_message(&refused),
            format!(
                "The IntermediateTableItem with id: {first_id}: with membership id: \
                 {membership_id} already exists."
            ),
            "the conflict must name the stored table that is in the way, got {refused}"
        );
        assert_eq!(
            refused.get("resourceId").and_then(Value::as_str),
            Some(first_id.as_str()),
            "the conflict must carry the stored table's id, got {refused}"
        );

        // The same name under another membership is another table, not a conflict.
        let (status, elsewhere) = create(&emulator, &other_membership_id, body).await;
        assert_eq!(
            status, 200,
            "the same name in another membership answered {elsewhere}"
        );
        assert_ne!(
            at(&elsewhere["intermediateTable"], "/id"),
            first_id,
            "the table of the other membership must be its own resource, got {elsewhere}"
        );
    }

    /// Every way a create can fail to name a table this service can store, and the refusal each
    /// one answers.
    #[tokio::test]
    async fn a_create_that_names_no_storable_table_is_refused() {
        let emulator = Emulator::new();
        let (_, membership_id) =
            collaboration_and_membership(&emulator, "intermediate-refusals", &["CAN_QUERY"]).await;
        let unknown_membership = "00000000-0000-0000-0000-000000000000";

        // `(case label, the membership addressed, the request body, the status and error code
        // it must answer)`.
        let rows: Vec<(&str, String, Value, u16, &str)> = vec![
            (
                "unknown membership",
                unknown_membership.to_string(),
                json!({
                    "name": "orphan",
                    "populationAnalysisConfiguration": {
                        "sqlParameters": { "queryString": "SELECT a FROM people" }
                    },
                }),
                404,
                "ResourceNotFoundException",
            ),
            (
                "sql parameters naming neither query nor template",
                membership_id.clone(),
                json!({
                    "name": "no analysis",
                    "populationAnalysisConfiguration": { "sqlParameters": {} },
                }),
                400,
                "ValidationException",
            ),
            (
                "sql parameters naming both query and template",
                membership_id.clone(),
                json!({
                    "name": "two analyses",
                    "populationAnalysisConfiguration": {
                        "sqlParameters": {
                            "queryString": "SELECT a FROM people",
                            "analysisTemplateArn": format!(
                                "arn:aws:cleanrooms:us-east-1:{}:membership/{membership_id}/analysistemplate/11111111-1111-1111-1111-111111111111",
                                ::engine::emulator_account_id()
                            ),
                        }
                    },
                }),
                400,
                "ValidationException",
            ),
            (
                "retention below the modelled range",
                membership_id.clone(),
                json!({
                    "name": "retention zero",
                    "populationAnalysisConfiguration": {
                        "sqlParameters": { "queryString": "SELECT a FROM people" }
                    },
                    "retentionInDays": 0,
                }),
                400,
                "ValidationException",
            ),
            (
                "retention past the modelled range",
                membership_id.clone(),
                json!({
                    "name": "retention too long",
                    "populationAnalysisConfiguration": {
                        "sqlParameters": { "queryString": "SELECT a FROM people" }
                    },
                    "retentionInDays": 366,
                }),
                400,
                "ValidationException",
            ),
        ];

        for (label, membership, body, expected_status, expected_code) in rows {
            let (status, refused) = create(&emulator, &membership, body).await;
            assert_eq!(
                status, expected_status,
                "case {label:?}: expected HTTP {expected_status}, got {status}: {refused}"
            );
            assert_eq!(
                error_code(&refused),
                expected_code,
                "case {label:?}: expected {expected_code}, got {refused}"
            );
            assert!(
                !error_message(&refused).is_empty(),
                "case {label:?}: the refusal must carry a message, got {refused}"
            );
        }

        // Nothing a refused create named was stored.
        let stored = emulator.store();
        let held = stored.lock().intermediate_tables_of_membership(&membership_id).len();
        assert_eq!(
            held, 0,
            "a refused create must store nothing, but the membership holds {held} tables"
        );
    }

    /// Creating a table is the CAN_QUERY ability the collaboration granted: an account without it
    /// owns no intermediate table and cannot create one.
    #[tokio::test]
    async fn a_member_without_can_query_cannot_create_one() {
        let emulator = Emulator::new();
        let (_, membership_id) = collaboration_and_membership(
            &emulator,
            "intermediate-no-query",
            &["CAN_RECEIVE_RESULTS"],
        )
        .await;

        let (status, refused) = create(
            &emulator,
            &membership_id,
            json!({
                "name": "not mine",
                "populationAnalysisConfiguration": {
                    "sqlParameters": { "queryString": "SELECT a FROM people" }
                },
            }),
        )
        .await;
        assert_eq!(status, 403, "the create answered {refused}");
        assert_eq!(
            error_code(&refused),
            "AccessDeniedException",
            "a member without CAN_QUERY must be refused, got {refused}"
        );
    }

    /// The tags a create persists live with the table: while the table is stored they are
    /// reachable at the ARN the service minted for it, and they go when the table does — a
    /// membership's deletion takes the intermediate tables created in it, so no tag set is left
    /// behind under an ARN nothing is stored at.
    #[tokio::test]
    async fn the_tags_a_create_persists_live_with_the_table() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "intermediate-tags", &["CAN_QUERY"]).await;

        let (status, created) = create(
            &emulator,
            &membership_id,
            json!({
                "name": "tagged table",
                "populationAnalysisConfiguration": {
                    "sqlParameters": { "queryString": "SELECT a FROM people" }
                },
                "tags": { "env": "test", "owner": "fixer" },
            }),
        )
        .await;
        assert_eq!(status, 200, "the create answered {created}");
        let id = at(&created["intermediateTable"], "/id").to_string();
        let arn = at(&created["intermediateTable"], "/arn").to_string();

        let store = emulator.store();
        let (held, tags) = {
            let guard = store.lock();
            (
                guard.holds_resource_at_arn(&arn),
                BTreeMap::from_iter(guard.tags_of(&arn)),
            )
        };
        assert!(held, "the tagging slice must resolve the table at {arn}");
        assert_eq!(
            tags,
            BTreeMap::from([
                ("env".to_string(), "test".to_string()),
                ("owner".to_string(), "fixer".to_string()),
            ]),
            "the create's tags must be the stored set, got {tags:?}"
        );

        // The membership the table was created in goes away: its collaboration is deleted
        // first, because the creator cannot leave a live collaboration of its own.
        for (label, path) in [
            ("DeleteCollaboration", format!("/collaborations/{collaboration_id}")),
            ("DeleteMembership", format!("/memberships/{membership_id}")),
        ] {
            let (status, body) = emulator.cleanrooms("DELETE", &path, None).await;
            assert_eq!(status, 204, "case {label:?}: expected HTTP 204, got {status}: {body}");
        }

        let (held, tags) = {
            let guard = store.lock();
            (
                guard.holds_resource_at_arn(&arn),
                BTreeMap::from_iter(guard.tags_of(&arn)),
            )
        };
        assert!(
            !held,
            "no resource may be held at {arn} once the membership that held the table is gone"
        );
        assert!(
            tags.is_empty(),
            "the table's tags must go with it, but {arn} still reports {tags:?}"
        );

        let (status, read) = get(&emulator, &membership_id, &id).await;
        assert_eq!(status, 404, "the table must be gone with its membership, got {read}");
    }

    /// A table is a sub-resource of ONE membership: it is not readable through another
    /// membership, and an identifier no create minted names nothing.
    #[tokio::test]
    async fn a_read_is_scoped_to_the_membership_that_holds_the_table() {
        let emulator = Emulator::new();
        let (_, membership_id) =
            collaboration_and_membership(&emulator, "intermediate-read", &["CAN_QUERY"]).await;
        let (_, other_membership_id) =
            collaboration_and_membership(&emulator, "intermediate-read-other", &["CAN_QUERY"]).await;

        let (status, created) = create(
            &emulator,
            &membership_id,
            json!({
                "name": "readable",
                "populationAnalysisConfiguration": {
                    "sqlParameters": { "queryString": "SELECT a FROM people" }
                },
            }),
        )
        .await;
        assert_eq!(status, 200, "the create answered {created}");
        let id = at(&created["intermediateTable"], "/id").to_string();

        for (label, membership, table_id, expected_status) in [
            ("the membership that holds it", membership_id.clone(), id.clone(), 200),
            (
                "another membership",
                other_membership_id.clone(),
                id.clone(),
                404,
            ),
            (
                "an id nothing was minted for",
                membership_id.clone(),
                "00000000-0000-0000-0000-000000000000".to_string(),
                404,
            ),
            (
                "an unknown membership",
                "99999999-9999-9999-9999-999999999999".to_string(),
                id.clone(),
                404,
            ),
        ] {
            let (status, body) = get(&emulator, &membership, &table_id).await;
            assert_eq!(
                status, expected_status,
                "case {label:?}: expected HTTP {expected_status}, got {status}: {body}"
            );
            if expected_status == 404 {
                assert_eq!(
                    error_code(&body),
                    "ResourceNotFoundException",
                    "case {label:?}: expected a 404 error, got {body}"
                );
            }
        }
    }
}
