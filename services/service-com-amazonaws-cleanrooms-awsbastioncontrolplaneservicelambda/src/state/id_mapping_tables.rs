// SPDX-License-Identifier: CC0-1.0

//! The ID MAPPING TABLES a membership holds, and the Entity Resolution ID mapping workflow
//! each one is created from.
//!
//! An ID mapping table is created FROM a reference to a resource another service owns:
//! `IdMappingTableInputReferenceConfig$inputReferenceArn` is "the Amazon Resource Name (ARN)
//! of the referenced resource in Entity Resolution. Valid values are ID mapping workflow
//! ARNs" (`smithy_query(query="shape",shape="IdMappingTableInputReferenceConfig")`), and the
//! table's `inputReferenceProperties` — the two `idMappingTableInputSource` entries, each an
//! `idNamespaceAssociationId` and its `type` — are PROPERTIES OF THAT WORKFLOW rather than
//! values a caller sends: the workflow names the ID namespaces it maps, and the table reports
//! the association through which each of those namespaces entered the collaboration. So the
//! reference is resolved where the workflow lives ([`referenced_id_mapping_workflow`], over
//! Entity Resolution's own store), and each namespace it names is resolved to an association
//! of the caller's collaboration ([`CleanRoomsState::id_namespace_association_referencing`]):
//! a namespace no association of the collaboration references cannot be reported as an input
//! source, so the create is refused before anything is minted.
//!
//! What is stored is the modelled [`IdMappingTable`] as-is, like every other membership
//! sub-resource of this service: every one of its members is absolute, so a read reports it
//! without deriving anything per caller.

use super::*;

use crate::ops::types::{
    IdMappingTable, IdMappingTableInputReferenceProperties, IdMappingTableInputSource,
    IdMappingTableSummary,
};

/// The largest number of ID mapping tables the store holds, for the same reason as
/// [`MAX_COLLABORATIONS`]: `CreateIdMappingTable` is the only operation that adds one and
/// past the cap the service answers the `ServiceQuotaExceededException` (HTTP 402) it
/// declares. The number is the EMULATOR's own bound, not a published AWS default.
pub const MAX_ID_MAPPING_TABLES: usize = 5_000;

/// How many ID namespaces an ID mapping table maps, and so how many input sources it
/// reports: `IdMappingTableInputReferenceProperties$idMappingTableInputSource` is modelled
/// `length 2..2` (`smithy_query(query="shape",shape="IdMappingTableInputReferenceProperties")`)
/// — the source namespace whose ids are mapped and the target namespace they resolve to.
pub const ID_MAPPING_TABLE_INPUT_SOURCES: usize = 2;

/// The resource type a 404 about the referenced Entity Resolution ID mapping workflow
/// reports, named the same way as [`RESOURCE_TYPE_ID_NAMESPACE`]:
/// `ResourceNotFoundException$resourceType` is required and the model's `ResourceType`
/// catalog names no ID mapping workflow, so the member reports the type of the resource that
/// was not found rather than one of the four that is not it.
pub const RESOURCE_TYPE_ID_MAPPING_WORKFLOW: &str = "ID_MAPPING_WORKFLOW";

/// The action a referenced ID mapping workflow is resolved by — the Entity Resolution read
/// that answers whether a workflow ARN names anything — as a refusal about such a reference
/// names it, the same way [`ID_NAMESPACE_READ_ACTION`] names the namespace read.
pub const ID_MAPPING_WORKFLOW_READ_ACTION: &str = "entityresolution:GetIdMappingWorkflow";

/// `arn:aws:cleanrooms:<region>:<account>:membership/<membership id>/idmappingtable/<id>`,
/// the form the model's `IdMappingTableArn` pattern declares — a table is a sub-resource of
/// the membership it was created under, so its ARN is nested in that membership's.
pub fn id_mapping_table_arn(region: &str, membership_id: &str, id: &str) -> String {
    ::engine::emulator_arn(
        ARN_SERVICE,
        region,
        &format!("membership/{membership_id}/idmappingtable/{id}"),
    )
}

/// The message `CreateIdMappingTable` reports when the membership already holds a table
/// under the name the request carries.
///
/// The name identifies a table within its membership, so the conflict is reported as the
/// stored table already existing in that membership — in the one sentence every
/// membership-scoped create of this service reports
/// ([`resource_exists_in_membership_message`]), with the id the service minted for the table
/// that is in the way read from the store.
pub fn id_mapping_table_exists_message(id_mapping_table_id: &str, membership_id: &str) -> String {
    resource_exists_in_membership_message(
        &format!("ID mapping table with id: {id_mapping_table_id}"),
        membership_id,
    )
}

/// The message every operation that addresses a stored ID mapping table reports when the
/// identifier names none under the membership in the path.
///
/// The sentence names the resource class, then the membership the lookup was scoped to, and
/// closes with the remediation that would let the call through: `The ID mapping table: <id>
/// does not exist for membership: <id>. Confirm the ID mapping table exists and try again.`
/// Everything but the two identifiers is fixed text, and the two are the request's own
/// identifiers, verbatim, in that order: a table is a sub-resource of ONE membership, so the
/// membership is what says the lookup failed in that membership's namespace rather than that
/// the id exists nowhere. Shared by the read and the delete of the same resource, so both
/// report the same thing.
pub fn id_mapping_table_not_found_message(id_mapping_table_id: &str, membership_id: &str) -> String {
    format!(
        "The ID mapping table: {id_mapping_table_id} does not exist for membership: \
         {membership_id}. Confirm the ID mapping table exists and try again."
    )
}

/// The message `CreateIdMappingTable` reports when an ID namespace the referenced workflow
/// maps is not one the caller's collaboration holds an association for.
///
/// The refusal is about the ASSOCIATION of the workflow with the collaboration, so it is
/// stated as such: `You can't associate an ID mapping workflow to the collaboration because
/// the referenced <role> ID namespace is not associated to the collaboration.` The sentence
/// interpolates nothing from the request — not the namespace ARN, not the collaboration —
/// because the one thing that varies is WHICH of the two namespaces the workflow maps was
/// not associated, named by the role it plays in the mapping (the model's `IdNamespaceType`
/// catalog, `smithy_query(query="shape",shape="IdNamespaceType")`: SOURCE | TARGET). A
/// namespace neither the workflow nor Entity Resolution declares a role for is named as the
/// referenced ID namespace, with no role, rather than claiming one of the two it is not.
pub fn id_namespace_not_associated_message(id_namespace_type: Option<&str>) -> String {
    let namespace = match id_namespace_type {
        Some(id_namespace_type) => format!("{id_namespace_type} ID namespace"),
        None => "ID namespace".to_string(),
    };
    format!(
        "You can't associate an ID mapping workflow to the collaboration because the \
         referenced {namespace} is not associated to the collaboration."
    )
}

/// The message `CreateIdMappingTable` reports when the referenced workflow does not map
/// exactly the [`ID_MAPPING_TABLE_INPUT_SOURCES`] ID namespaces a table's input sources are
/// made of.
///
/// The variable parts are the ARN of the workflow that was resolved and how many ID
/// namespaces it names: the modelled input-source list is `length 2..2`, so a workflow over
/// any other number of namespaces describes no table this service can report.
pub fn id_mapping_workflow_namespace_count_message(
    input_reference_arn: &str,
    named: usize,
) -> String {
    format!(
        "The ID mapping workflow {input_reference_arn} maps {named} ID namespaces. An ID \
         mapping table is created from a workflow that maps exactly \
         {ID_MAPPING_TABLE_INPUT_SOURCES} ID namespaces."
    )
}

/// One ID namespace the referenced Entity Resolution ID mapping workflow maps.
///
/// The ARN is the workflow's own `inputSourceARN`; the type is the role that namespace plays
/// in the mapping, which the workflow's input source declares
/// (`IdMappingWorkflowInputSource$type`) and the namespace itself carries
/// (`IdNamespace$type`) — so a workflow that does not restate it still names the namespace's
/// own type rather than nothing.
#[derive(Debug, Clone)]
pub struct WorkflowIdNamespace {
    /// The ARN the workflow names the namespace by.
    pub id_namespace_arn: String,
    /// `SOURCE` or `TARGET`, where either the workflow or the namespace declares one.
    pub id_namespace_type: Option<String>,
}

/// The ID namespaces the Entity Resolution ID mapping workflow `input_reference_arn` names,
/// in the order the workflow lists them, or `None` when that ARN names no workflow Entity
/// Resolution holds.
///
/// Asked of the service that OWNS the workflow, through its own state accessor — the same
/// records its `GetIdMappingWorkflow` serves — so a reference resolves here exactly when that
/// read would resolve it, and no second copy of the workflow catalog is kept beside it. An
/// ARN names a workflow only when it is EXACTLY the ARN Entity Resolution minted for it, so
/// one differing in any segment names nothing rather than matching the local record of the
/// same name.
pub fn referenced_id_mapping_workflow<Eng: Send + Sync + 'static>(
    engine: &Eng,
    input_reference_arn: &str,
) -> Option<Vec<WorkflowIdNamespace>> {
    let workflows =
        ::service_com_amazonaws_entityresolution_awsveniceservice::state::service_state(engine)?;
    let store = workflows.lock();
    let held = store
        .id_mapping_workflows
        .values()
        .find(|workflow| workflow.workflow_arn == input_reference_arn)?;
    Some(
        held.input_source_config
            .iter()
            .map(|source| WorkflowIdNamespace {
                id_namespace_arn: source.input_source_arn.clone(),
                id_namespace_type: source.r#type.clone().or_else(|| {
                    store
                        .id_namespaces
                        .values()
                        .find(|namespace| namespace.id_namespace_arn == source.input_source_arn)
                        .map(|namespace| namespace.r#type.clone())
                }),
            })
            .collect(),
    )
}

impl ComAmazonawsCleanroomsAwsbastioncontrolplaneservicelambdaState {
    /// The table `membership_id` holds under `name`, if any. The name is the label a
    /// membership's tables are told apart by, so two of one membership cannot share one.
    pub fn id_mapping_table_named(
        &self,
        membership_id: &str,
        name: &str,
    ) -> Option<&IdMappingTable> {
        let id = self
            .id_mapping_table_by_name
            .get(&(membership_id.to_string(), name.to_string()))?;
        self.id_mapping_tables.get(id)
    }

    /// The table `id` names, scoped to `membership_id`: a table is a sub-resource of exactly
    /// one membership, so one of another membership names nothing here.
    pub fn id_mapping_table_in(&self, membership_id: &str, id: &str) -> Option<&IdMappingTable> {
        self.id_mapping_tables
            .get(id)
            .filter(|table| table.membership_id == membership_id)
    }

    /// Every table of `membership_id` in creation order — the order a listing pages in.
    pub fn id_mapping_tables_of_membership(&self, membership_id: &str) -> Vec<&IdMappingTable> {
        self.id_mapping_table_order
            .iter()
            .filter_map(|id| self.id_mapping_tables.get(id))
            .filter(|table| table.membership_id == membership_id)
            .collect()
    }

    /// The ID namespace association of `collaboration_id` created FROM `id_namespace_arn`,
    /// if any.
    ///
    /// An association records the namespace ARN it was created from
    /// (`IdNamespaceAssociationInputReferenceConfig$inputReferenceArn`), so this is the
    /// lookup that answers which association brought a namespace into a collaboration — and
    /// therefore which `idNamespaceAssociationId` an ID mapping table's input source reports
    /// for it.
    pub fn id_namespace_association_referencing(
        &self,
        collaboration_id: &str,
        id_namespace_arn: &str,
    ) -> Option<&IdNamespaceAssociationRecord> {
        self.id_namespace_associations_of_collaboration(collaboration_id)
            .into_iter()
            .find(|held| {
                held.association.input_reference_config.input_reference_arn == id_namespace_arn
            })
    }

    /// Store `table` and index it by the name its membership holds it under.
    pub fn insert_id_mapping_table(&mut self, table: IdMappingTable) {
        let id = table.id.clone();
        self.id_mapping_table_by_name
            .insert((table.membership_id.clone(), table.name.clone()), id.clone());
        self.id_mapping_tables.insert(id.clone(), table);
        self.id_mapping_table_order.push(id);
    }

    /// Drop the ID mapping table `id` — the record, its order entry, its name index entry
    /// and its tags — and answer whether one was held.
    pub fn remove_id_mapping_table(&mut self, id: &str) -> bool {
        let Some(table) = self.id_mapping_tables.remove(id) else {
            return false;
        };
        self.id_mapping_table_order.retain(|held| held != id);
        // The uniqueness entry goes with the record, so the membership can hold a new table
        // under this name afterwards.
        self.id_mapping_table_by_name
            .remove(&(table.membership_id.clone(), table.name.clone()));
        // Tags are keyed by the resource's ARN, so they go with the resource rather than
        // staying reachable through an ARN nothing is stored at.
        self.tags.remove(&table.arn);
        true
    }

    /// Drop every ID mapping table of `membership_id`.
    ///
    /// A table is a sub-resource of ONE membership (every operation that addresses one does
    /// so under that membership), so it is not reachable once the membership is gone: it goes
    /// with it rather than staying behind, counting against the store's cap, holding its tags
    /// alive and being served by a membership-scoped listing. The same rule the ID namespace
    /// associations of a membership follow ([`Self::remove_id_namespace_associations_of`]).
    pub fn remove_id_mapping_tables_of(&mut self, membership_id: &str) {
        let ids: Vec<String> = self
            .id_mapping_tables
            .values()
            .filter(|table| table.membership_id == membership_id)
            .map(|table| table.id.clone())
            .collect();
        for id in ids {
            self.remove_id_mapping_table(&id);
        }
    }
}

/// The modelled `IdMappingTableSummary` for a stored table: the same resource projected onto
/// the summary shape, which drops what a summary does not carry (the input reference
/// properties, the KMS key and the child resources).
pub fn id_mapping_table_summary(table: &IdMappingTable) -> IdMappingTableSummary {
    IdMappingTableSummary {
        collaboration_arn: table.collaboration_arn.clone(),
        collaboration_id: table.collaboration_id.clone(),
        membership_id: table.membership_id.clone(),
        membership_arn: table.membership_arn.clone(),
        create_time: table.create_time,
        update_time: table.update_time,
        id: table.id.clone(),
        arn: table.arn.clone(),
        description: table.description.clone(),
        input_reference_config: table.input_reference_config.clone(),
        name: table.name.clone(),
    }
}

/// The modelled `IdMappingTableInputReferenceProperties` of a table over `namespaces`, the ID
/// namespaces the referenced workflow maps — or the first of them that `collaboration_id`
/// holds no ID namespace association for.
///
/// One input source per namespace the workflow names, in the workflow's own order, each
/// reporting the association that brought the namespace into the collaboration and the role
/// it plays in the mapping.
pub fn id_mapping_table_input_reference_properties(
    store: &ComAmazonawsCleanroomsAwsbastioncontrolplaneservicelambdaState,
    collaboration_id: &str,
    namespaces: &[WorkflowIdNamespace],
) -> Result<IdMappingTableInputReferenceProperties, WorkflowIdNamespace> {
    let mut sources: Vec<IdMappingTableInputSource> = Vec::with_capacity(namespaces.len());
    for namespace in namespaces {
        let Some(held) =
            store.id_namespace_association_referencing(collaboration_id, &namespace.id_namespace_arn)
        else {
            return Err(namespace.clone());
        };
        sources.push(IdMappingTableInputSource {
            id_namespace_association_id: held.association.id.clone(),
            // The role the namespace plays in the mapping: the workflow's declared type where
            // it has one, else the namespace's own, as [`WorkflowIdNamespace`] resolves it.
            // A namespace declaring neither is reported with the type the association holds
            // for it, which is the namespace's type as Entity Resolution answered it when the
            // association was created.
            r#type: namespace.id_namespace_type.clone().unwrap_or_else(|| {
                held.association
                    .input_reference_properties
                    .id_namespace_type
                    .clone()
            }),
        });
    }
    Ok(IdMappingTableInputReferenceProperties {
        id_mapping_table_input_source: sources,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use crate::state::test_emulator::{at, error_code, error_message, Emulator};

    /// Every `IdNamespaceType` the model declares
    /// (`smithy_query(query="shape",shape="IdNamespaceType")`: SOURCE | TARGET), which is
    /// also the catalog an ID mapping table's input sources report a type from.
    const ALL_ID_NAMESPACE_TYPES: [&str; 2] = ["SOURCE", "TARGET"];

    /// A collaboration and a membership in it, as every row below needs.
    async fn collaboration_and_membership(emulator: &Emulator, name: &str) -> (String, String) {
        let (status, collaboration) = emulator
            .cleanrooms(
                "POST",
                "/collaborations",
                Some(json!({
                    "name": name,
                    "creatorDisplayName": "mapping-owner",
                    "creatorMemberAbilities": ["CAN_QUERY", "CAN_RECEIVE_RESULTS"],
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

    /// Create one Entity Resolution ID namespace, in the service that owns it, and answer
    /// the ARN it minted.
    async fn id_namespace(emulator: &Emulator, name: &str, namespace_type: &str) -> String {
        let (status, created) = emulator
            .entity_resolution(
                "POST",
                "/idnamespaces",
                Some(json!({ "idNamespaceName": name, "type": namespace_type })),
            )
            .await;
        assert_eq!(status, 200, "CreateIdNamespace({name:?}) answered {created}");
        at(&created, "/idNamespaceArn").to_string()
    }

    /// Create one Entity Resolution ID mapping workflow over `namespaces` — each an ID
    /// namespace ARN and, where the workflow declares one, the role it plays in the mapping
    /// — and answer the workflow ARN it minted.
    async fn id_mapping_workflow(
        emulator: &Emulator,
        name: &str,
        namespaces: &[(String, Option<&str>)],
    ) -> String {
        let sources: Vec<Value> = namespaces
            .iter()
            .map(|(arn, namespace_type)| {
                let mut source = json!({ "inputSourceARN": arn, "schemaName": "people" });
                if let Some(namespace_type) = namespace_type {
                    source["type"] = json!(namespace_type);
                }
                source
            })
            .collect();
        let (status, created) = emulator
            .entity_resolution(
                "POST",
                "/idmappingworkflows",
                Some(json!({
                    "workflowName": name,
                    "inputSourceConfig": sources,
                    "idMappingTechniques": { "idMappingType": "PROVIDER" },
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateIdMappingWorkflow({name:?}) answered {created}"
        );
        at(&created, "/workflowArn").to_string()
    }

    /// Associate the ID namespace `namespace_arn` with the collaboration behind
    /// `membership_id`, and answer the association id.
    async fn associate(
        emulator: &Emulator,
        membership_id: &str,
        name: &str,
        namespace_arn: &str,
    ) -> String {
        let (status, created) = emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/idnamespaceassociations"),
                Some(json!({
                    "name": name,
                    "inputReferenceConfig": {
                        "inputReferenceArn": namespace_arn,
                        "manageResourcePolicies": true,
                    },
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateIdNamespaceAssociation({name:?}) answered {created}"
        );
        at(&created, "/idNamespaceAssociation/id").to_string()
    }

    /// The create request for an ID mapping table over `workflow_arn`.
    fn table(name: &str, workflow_arn: &str, description: Option<&str>) -> Value {
        let mut body = json!({
            "name": name,
            "inputReferenceConfig": {
                "inputReferenceArn": workflow_arn,
                "manageResourcePolicies": true,
            },
        });
        if let Some(description) = description {
            body["description"] = json!(description);
        }
        body
    }

    /// The ID mapping tables the membership-scoped listing serves, by `(id, name)`.
    async fn listed(emulator: &Emulator, membership_id: &str) -> Vec<(String, String)> {
        let (status, body) = emulator
            .cleanrooms(
                "GET",
                &format!("/memberships/{membership_id}/idmappingtables"),
                None,
            )
            .await;
        assert_eq!(status, 200, "ListIdMappingTables answered {body}");
        body.pointer("/idMappingTableSummaries")
            .and_then(Value::as_array)
            .map(|summaries| {
                summaries
                    .iter()
                    .map(|summary| {
                        (
                            at(summary, "/id").to_string(),
                            at(summary, "/name").to_string(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The `(association id, type)` pairs an answered table reports as its input sources.
    fn reported_sources(body: &Value, pointer: &str) -> Vec<(String, String)> {
        body.pointer(pointer)
            .and_then(Value::as_array)
            .map(|sources| {
                sources
                    .iter()
                    .map(|source| {
                        (
                            at(source, "/idNamespaceAssociationId").to_string(),
                            at(source, "/type").to_string(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// One row of the create-and-read-back table: how the referenced workflow names its two
    /// ID namespaces, and what the created table must therefore report.
    struct Row {
        label: &'static str,
        /// `(namespace name, the namespace's own type, the type the WORKFLOW declares for
        /// it)` — a workflow that declares none still maps a namespace that has one.
        namespaces: [(&'static str, &'static str, Option<&'static str>); 2],
        description: Option<&'static str>,
    }

    /// RULE: a create whose reference resolves stores the table and reports, as its input
    /// sources, one entry per ID namespace the referenced workflow maps — each naming the ID
    /// namespace association through which that namespace entered the collaboration, in the
    /// workflow's own order — and every read of the membership serves that stored record.
    ///
    /// The rows span what the rule generalises over: the order the workflow lists its source
    /// and target namespaces in, whether the workflow restates each namespace's type, and
    /// whether the request carries the optional description.
    #[tokio::test]
    async fn a_table_reports_the_associations_of_the_namespaces_its_workflow_maps() {
        let emulator = Emulator::new();
        let (collaboration_id, membership_id) =
            collaboration_and_membership(&emulator, "mapping-tables").await;

        let rows = [
            Row {
                label: "a workflow listing source then target, each typed",
                namespaces: [
                    ("people-source", ALL_ID_NAMESPACE_TYPES[0], Some("SOURCE")),
                    ("people-target", ALL_ID_NAMESPACE_TYPES[1], Some("TARGET")),
                ],
                description: Some("the first mapping"),
            },
            Row {
                label: "a workflow listing target first and declaring no types",
                namespaces: [
                    ("other-target", ALL_ID_NAMESPACE_TYPES[1], None),
                    ("other-source", ALL_ID_NAMESPACE_TYPES[0], None),
                ],
                description: None,
            },
        ];

        let mut created: Vec<(String, String)> = Vec::new();
        for row in rows {
            let Row {
                label,
                namespaces,
                description,
            } = row;

            // The namespaces, their associations with the collaboration, and the workflow
            // that maps them.
            let mut referenced: Vec<(String, Option<&str>)> = Vec::new();
            let mut expected_sources: Vec<(String, String)> = Vec::new();
            for (namespace, namespace_type, declared) in namespaces {
                let namespace_arn = id_namespace(&emulator, namespace, namespace_type).await;
                let association_id = associate(
                    &emulator,
                    &membership_id,
                    &format!("link-to-{namespace}"),
                    &namespace_arn,
                )
                .await;
                referenced.push((namespace_arn, declared));
                expected_sources.push((association_id, namespace_type.to_string()));
            }
            let workflow_arn = id_mapping_workflow(
                &emulator,
                &format!("workflow-{}", namespaces[0].0),
                &referenced,
            )
            .await;

            let name = format!("table-{}", namespaces[0].0);
            let (status, answered) = emulator
                .cleanrooms(
                    "POST",
                    &format!("/memberships/{membership_id}/idmappingtables"),
                    Some(table(&name, &workflow_arn, description)),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected HTTP 200, got {status}: {answered}"
            );

            let id = at(&answered, "/idMappingTable/id").to_string();
            let arn = at(&answered, "/idMappingTable/arn").to_string();
            for (pointer, expected) in [
                ("/idMappingTable/name", name.as_str()),
                ("/idMappingTable/membershipId", membership_id.as_str()),
                ("/idMappingTable/collaborationId", collaboration_id.as_str()),
                (
                    "/idMappingTable/inputReferenceConfig/inputReferenceArn",
                    workflow_arn.as_str(),
                ),
                ("/idMappingTable/description", description.unwrap_or("<absent>")),
            ] {
                let answered_value = at(&answered, pointer);
                assert_eq!(
                    answered_value, expected,
                    "case {label:?}: expected {pointer} to be {expected:?}, got \
                     {answered_value:?}"
                );
            }
            let expected_arn = super::id_mapping_table_arn(
                crate::state::test_emulator::REGION,
                &membership_id,
                &id,
            );
            assert_eq!(
                arn, expected_arn,
                "case {label:?}: expected the ARN {expected_arn:?}, got {arn:?}"
            );
            let sources = reported_sources(
                &answered,
                "/idMappingTable/inputReferenceProperties/idMappingTableInputSource",
            );
            assert_eq!(
                sources, expected_sources,
                "case {label:?}: expected the input sources {expected_sources:?}, got \
                 {sources:?}"
            );

            // Read back through the implemented reader: the response is the stored record.
            let (status, read) = emulator
                .cleanrooms(
                    "GET",
                    &format!("/memberships/{membership_id}/idmappingtables/{id}"),
                    None,
                )
                .await;
            assert_eq!(
                status, 200,
                "case {label:?}: GetIdMappingTable answered {status}: {read}"
            );
            assert_eq!(
                read.pointer("/idMappingTable"),
                answered.pointer("/idMappingTable"),
                "case {label:?}: the read must serve the created table"
            );

            created.push((id, name));
        }

        // The listing serves every stored table of the membership, in creation order, and
        // nothing else.
        let served = listed(&emulator, &membership_id).await;
        assert_eq!(
            served, created,
            "expected the listing to serve {created:?}, got {served:?}"
        );
    }

    /// RULE: the name identifies a table within its membership, so a repeat create under one
    /// is the conflict and not a second resource; and a deleted table is gone — every
    /// operation that addresses it answers the same not-found a read of it answers.
    #[tokio::test]
    async fn a_name_is_unique_in_its_membership_and_a_deleted_table_is_gone() {
        let emulator = Emulator::new();
        let (_, membership_id) = collaboration_and_membership(&emulator, "mapping-lifecycle").await;
        let source = id_namespace(&emulator, "people-source", "SOURCE").await;
        let target = id_namespace(&emulator, "people-target", "TARGET").await;
        associate(&emulator, &membership_id, "link-source", &source).await;
        associate(&emulator, &membership_id, "link-target", &target).await;
        let workflow_arn = id_mapping_workflow(
            &emulator,
            "people-workflow",
            &[(source, Some("SOURCE")), (target, Some("TARGET"))],
        )
        .await;

        let (status, created) = emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/idmappingtables"),
                Some(table("people", &workflow_arn, None)),
            )
            .await;
        assert_eq!(status, 200, "CreateIdMappingTable answered {created}");
        let id = at(&created, "/idMappingTable/id").to_string();
        let arn = at(&created, "/idMappingTable/arn").to_string();

        let (status, answered) = emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/idmappingtables"),
                Some(table("people", &workflow_arn, Some("a second table"))),
            )
            .await;
        assert_eq!(
            status, 409,
            "a repeat create under one name must conflict, got {status}: {answered}"
        );
        let code = error_code(&answered);
        assert_eq!(
            code, "ConflictException",
            "expected ConflictException, got {code:?}"
        );
        let stated = error_message(&answered);
        let expected = super::id_mapping_table_exists_message(&id, &membership_id);
        assert_eq!(stated, expected, "expected {expected:?}, got {stated:?}");
        assert_eq!(
            listed(&emulator, &membership_id).await.len(),
            1,
            "a refused repeat create must store nothing"
        );

        let (status, answered) = emulator
            .cleanrooms(
                "DELETE",
                &format!("/memberships/{membership_id}/idmappingtables/{id}"),
                None,
            )
            .await;
        assert_eq!(
            status, 204,
            "DeleteIdMappingTable answered {status}: {answered}"
        );
        assert!(
            listed(&emulator, &membership_id).await.is_empty(),
            "a deleted table must leave the membership with none"
        );
        assert!(
            !emulator.store().lock().holds_resource_at_arn(&arn),
            "no resource may be held at {arn} once the table is deleted"
        );

        // Every operation that addresses the deleted table reports the same not-found, which
        // is also what a repeat delete reports.
        let expected = super::id_mapping_table_not_found_message(&id, &membership_id);
        for (label, method) in [("the read", "GET"), ("a repeat delete", "DELETE")] {
            let (status, answered) = emulator
                .cleanrooms(
                    method,
                    &format!("/memberships/{membership_id}/idmappingtables/{id}"),
                    None,
                )
                .await;
            assert_eq!(
                status, 404,
                "case {label:?}: expected HTTP 404, got {status}: {answered}"
            );
            let code = error_code(&answered);
            assert_eq!(
                code, "ResourceNotFoundException",
                "case {label:?}: expected ResourceNotFoundException, got {code:?}"
            );
            let stated = error_message(&answered);
            assert_eq!(
                stated, expected,
                "case {label:?}: expected {expected:?}, got {stated:?}"
            );
        }

        // The name is free again once the table that held it is gone.
        let (status, recreated) = emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/idmappingtables"),
                Some(table("people", &workflow_arn, None)),
            )
            .await;
        assert_eq!(
            status, 200,
            "the name of a deleted table must be free again, got {status}: {recreated}"
        );
    }

    /// RULE: a create whose reference names a resource of another service that does not
    /// exist is refused with the not-found that service's read answers — HTTP 404,
    /// `ResourceNotFoundException`, naming the ARN and the read it was resolved by — and
    /// nothing is stored for it. The rows span the ways an ARN can name no ID mapping
    /// workflow: a name nothing created, and the ARN of a workflow that DOES exist with
    /// another region or another account in it.
    #[tokio::test]
    async fn a_reference_to_a_workflow_that_does_not_exist_is_refused() {
        let emulator = Emulator::new();
        let (_, membership_id) = collaboration_and_membership(&emulator, "missing-workflow").await;
        let source = id_namespace(&emulator, "people-source", "SOURCE").await;
        let target = id_namespace(&emulator, "people-target", "TARGET").await;
        associate(&emulator, &membership_id, "link-source", &source).await;
        associate(&emulator, &membership_id, "link-target", &target).await;
        let held = id_mapping_workflow(
            &emulator,
            "people-held",
            &[(source, Some("SOURCE")), (target, Some("TARGET"))],
        )
        .await;

        let rows: [(&str, String); 4] = [
            (
                "a workflow name nothing created",
                held.replace("people-held", "absent-people"),
            ),
            (
                "a mistyped workflow name",
                held.replace("people-held", "people-held-2"),
            ),
            (
                "the held workflow's ARN in another region",
                held.replace("us-east-1", "eu-west-1"),
            ),
            (
                "the held workflow's ARN in another account",
                held.replace(::engine::emulator_account_id(), "210987654321"),
            ),
        ];

        for (label, workflow_arn) in rows {
            let (status, answered) = emulator
                .cleanrooms(
                    "POST",
                    &format!("/memberships/{membership_id}/idmappingtables"),
                    Some(table("people", &workflow_arn, None)),
                )
                .await;
            assert_eq!(
                status, 404,
                "case {label:?}: expected HTTP 404, got {status}: {answered}"
            );
            let code = error_code(&answered);
            assert_eq!(
                code, "ResourceNotFoundException",
                "case {label:?}: expected ResourceNotFoundException, got {code:?}"
            );
            let stated = error_message(&answered);
            let expected = crate::state::referenced_resource_not_found_message(
                &workflow_arn,
                super::ID_MAPPING_WORKFLOW_READ_ACTION,
            );
            assert_eq!(
                stated, expected,
                "case {label:?}: expected {expected:?}, got {stated:?}"
            );
            assert!(
                emulator.store().lock().id_mapping_tables.is_empty(),
                "case {label:?}: a refused create must store nothing"
            );
        }
    }

    /// RULE: a table's input sources ARE the collaboration's ID namespace associations, so a
    /// create whose referenced workflow maps an ID namespace the collaboration holds no
    /// association for is refused — HTTP 400 `ValidationException`, naming the role the
    /// namespace that is in no association of it plays in the mapping — and nothing is stored
    /// for it.
    ///
    /// The rows span which of the workflow's namespaces is missing (the target, the source,
    /// both) and a namespace that IS associated, but with ANOTHER collaboration — an
    /// association of one collaboration is not one of another's.
    #[tokio::test]
    async fn a_namespace_the_collaboration_has_not_associated_is_refused() {
        let emulator = Emulator::new();
        let (_, membership_id) =
            collaboration_and_membership(&emulator, "unassociated-namespaces").await;
        // A second collaboration, whose own associations are not this one's.
        let (_, other_membership_id) =
            collaboration_and_membership(&emulator, "other-collaboration").await;

        let mut rows: Vec<(&str, String, &str)> = Vec::new();
        for (label, associated_source, associated_target, elsewhere) in [
            ("the target is not associated", true, false, false),
            ("the source is not associated", false, true, false),
            ("neither namespace is associated", false, false, false),
            (
                "the target is associated with another collaboration",
                true,
                false,
                true,
            ),
        ] {
            let suffix = rows.len();
            let source = id_namespace(&emulator, &format!("source-{suffix}"), "SOURCE").await;
            let target = id_namespace(&emulator, &format!("target-{suffix}"), "TARGET").await;
            if associated_source {
                associate(
                    &emulator,
                    &membership_id,
                    &format!("link-source-{suffix}"),
                    &source,
                )
                .await;
            }
            if associated_target {
                associate(
                    &emulator,
                    &membership_id,
                    &format!("link-target-{suffix}"),
                    &target,
                )
                .await;
            }
            if elsewhere {
                associate(
                    &emulator,
                    &other_membership_id,
                    &format!("link-elsewhere-{suffix}"),
                    &target,
                )
                .await;
            }
            // The first namespace the workflow maps that the collaboration has no
            // association for is the one the refusal names.
            let missing_type = if associated_source { "TARGET" } else { "SOURCE" };
            let workflow_arn = id_mapping_workflow(
                &emulator,
                &format!("workflow-{suffix}"),
                &[(source, Some("SOURCE")), (target, Some("TARGET"))],
            )
            .await;
            rows.push((label, workflow_arn, missing_type));
        }

        for (label, workflow_arn, missing_type) in rows {
            let (status, answered) = emulator
                .cleanrooms(
                    "POST",
                    &format!("/memberships/{membership_id}/idmappingtables"),
                    Some(table("people", &workflow_arn, None)),
                )
                .await;
            assert_eq!(
                status, 400,
                "case {label:?}: expected HTTP 400, got {status}: {answered}"
            );
            let code = error_code(&answered);
            assert_eq!(
                code, "ValidationException",
                "case {label:?}: expected ValidationException, got {code:?}"
            );
            let stated = error_message(&answered);
            let expected = super::id_namespace_not_associated_message(Some(missing_type));
            assert_eq!(
                stated, expected,
                "case {label:?}: expected {expected:?}, got {stated:?}"
            );
            assert!(
                emulator.store().lock().id_mapping_tables.is_empty(),
                "case {label:?}: a refused create must store nothing"
            );
        }
    }

    /// RULE: every operation that addresses an ID mapping table addresses it under the
    /// membership that holds it, so a membership this account holds no record of reaches no
    /// table at all — each of them answers the membership not-found.
    #[tokio::test]
    async fn an_unknown_membership_reaches_no_table() {
        let emulator = Emulator::new();
        let (_, membership_id) = collaboration_and_membership(&emulator, "known-membership").await;
        // A well-formed `MembershipIdentifier` (the modelled pattern) nothing created.
        let absent = "00000000-0000-4000-8000-000000000000";
        let table_id = "11111111-1111-4111-8111-111111111111";
        let expected =
            crate::state::membership_not_found_message(absent, ::engine::emulator_account_id());

        let rows: [(&str, &str, String, Option<Value>); 4] = [
            (
                "the create",
                "POST",
                format!("/memberships/{absent}/idmappingtables"),
                Some(table(
                    "people",
                    &format!(
                        "arn:aws:entityresolution:us-east-1:{}:idmappingworkflow/people",
                        ::engine::emulator_account_id()
                    ),
                    None,
                )),
            ),
            (
                "the listing",
                "GET",
                format!("/memberships/{absent}/idmappingtables"),
                None,
            ),
            (
                "the read",
                "GET",
                format!("/memberships/{absent}/idmappingtables/{table_id}"),
                None,
            ),
            (
                "the delete",
                "DELETE",
                format!("/memberships/{absent}/idmappingtables/{table_id}"),
                None,
            ),
        ];

        for (label, method, path, body) in rows {
            let (status, answered) = emulator.cleanrooms(method, &path, body).await;
            assert_eq!(
                status, 404,
                "case {label:?}: expected HTTP 404, got {status}: {answered}"
            );
            let code = error_code(&answered);
            assert_eq!(
                code, "ResourceNotFoundException",
                "case {label:?}: expected ResourceNotFoundException, got {code:?}"
            );
            let stated = error_message(&answered);
            assert_eq!(
                stated, expected,
                "case {label:?}: expected {expected:?}, got {stated:?}"
            );
        }

        // The known membership holds no table either, which is an empty listing and not a
        // refusal.
        assert!(
            listed(&emulator, &membership_id).await.is_empty(),
            "a membership that holds no table must serve an empty listing"
        );
    }

    /// Create one ID mapping table in `membership_id`, over a workflow of two freshly
    /// associated ID namespaces named with `suffix`, and answer its id.
    async fn table_in(emulator: &Emulator, membership_id: &str, suffix: &str) -> String {
        let source = id_namespace(emulator, &format!("wording-source-{suffix}"), "SOURCE").await;
        let target = id_namespace(emulator, &format!("wording-target-{suffix}"), "TARGET").await;
        associate(
            emulator,
            membership_id,
            &format!("wording-link-source-{suffix}"),
            &source,
        )
        .await;
        associate(
            emulator,
            membership_id,
            &format!("wording-link-target-{suffix}"),
            &target,
        )
        .await;
        let workflow_arn = id_mapping_workflow(
            emulator,
            &format!("wording-workflow-{suffix}"),
            &[(source, Some("SOURCE")), (target, Some("TARGET"))],
        )
        .await;
        let (status, created) = emulator
            .cleanrooms(
                "POST",
                &format!("/memberships/{membership_id}/idmappingtables"),
                Some(table("people", &workflow_arn, None)),
            )
            .await;
        assert_eq!(status, 200, "CreateIdMappingTable answered {created}");
        at(&created, "/idMappingTable/id").to_string()
    }

    /// RULE: an identifier that names no ID mapping table under the membership in the path is
    /// refused with the one sentence the service states that miss in — `The ID mapping table:
    /// <table id> does not exist for membership: <membership id>. Confirm the ID mapping
    /// table exists and try again.` — whose only variable parts are the request path's two
    /// identifiers, verbatim and in that order, and which closes with its remediation
    /// sentence and the period that ends it.
    ///
    /// The rows span the ways an identifier reaches no table of the membership — one nothing
    /// ever created, one a delete removed, and one that names a table of ANOTHER membership —
    /// crossed with every operation that addresses a table by its identifier.
    #[tokio::test]
    async fn an_identifier_that_names_no_table_is_refused_in_the_service_wording() {
        let emulator = Emulator::new();
        let (_, membership_id) = collaboration_and_membership(&emulator, "wording-held").await;
        let (_, other_membership_id) =
            collaboration_and_membership(&emulator, "wording-other").await;

        // A table of another membership, which must stay readable there.
        let elsewhere = table_in(&emulator, &other_membership_id, "elsewhere").await;
        // A table of THIS membership that a delete removed.
        let deleted = table_in(&emulator, &membership_id, "deleted").await;
        let (status, answered) = emulator
            .cleanrooms(
                "DELETE",
                &format!("/memberships/{membership_id}/idmappingtables/{deleted}"),
                None,
            )
            .await;
        assert_eq!(
            status, 204,
            "DeleteIdMappingTable answered {status}: {answered}"
        );

        let rows: [(&str, String); 3] = [
            (
                "an identifier nothing created",
                "3fa85f64-5717-4562-b3fc-2c963f66afa6".to_string(),
            ),
            ("the identifier of a deleted table", deleted),
            ("the identifier of another membership's table", elsewhere),
        ];

        for (row, id_mapping_table_id) in rows {
            // The sentence as the service words it, written out here rather than asked of
            // the code under test.
            let expected = format!(
                "The ID mapping table: {id_mapping_table_id} does not exist for membership: \
                 {membership_id}. Confirm the ID mapping table exists and try again."
            );
            for method in ["GET", "DELETE"] {
                let case = format!("{row}, {method}");
                let (status, answered) = emulator
                    .cleanrooms(
                        method,
                        &format!(
                            "/memberships/{membership_id}/idmappingtables/{id_mapping_table_id}"
                        ),
                        None,
                    )
                    .await;
                assert_eq!(
                    status, 404,
                    "case {case:?}: expected HTTP 404, got {status}: {answered}"
                );
                let code = error_code(&answered);
                assert_eq!(
                    code, "ResourceNotFoundException",
                    "case {case:?}: expected ResourceNotFoundException, got {code:?}"
                );
                let stated = error_message(&answered);
                assert_eq!(
                    stated, expected,
                    "case {case:?}: expected {expected:?}, got {stated:?}"
                );
            }
        }

        // A refusal about another membership's table leaves that table where it is.
        let served = listed(&emulator, &other_membership_id).await;
        assert_eq!(
            served.len(),
            1,
            "the other membership must still hold its table, got {served:?}"
        );
    }

    /// The sentence `CreateIdMappingTable` reports when the unassociated ID namespace is the
    /// TARGET of the referenced mapping, verbatim.
    const UNASSOCIATED_TARGET: &str = "You can't associate an ID mapping workflow to the \
         collaboration because the referenced TARGET ID namespace is not associated to the \
         collaboration.";

    /// The same sentence when it is the SOURCE namespace that the collaboration holds no
    /// association for.
    const UNASSOCIATED_SOURCE: &str = "You can't associate an ID mapping workflow to the \
         collaboration because the referenced SOURCE ID namespace is not associated to the \
         collaboration.";

    /// RULE: the refusal of a create whose referenced workflow maps an ID namespace the
    /// collaboration holds no association for is FIXED text that names only the role that
    /// namespace plays in the mapping — nothing of the request (the namespace ARN, the
    /// collaboration, the table name) appears in it, so two creates that fail this way for
    /// the same role report the identical sentence.
    ///
    /// The rows span the role of the unassociated namespace (TARGET, SOURCE) crossed with the
    /// collaboration the create is scoped to, which the sentence must not vary with.
    #[tokio::test]
    async fn the_unassociated_namespace_refusal_is_one_fixed_sentence() {
        let emulator = Emulator::new();
        let (_, first) = collaboration_and_membership(&emulator, "fixed-sentence-one").await;
        let (_, second) = collaboration_and_membership(&emulator, "fixed-sentence-two").await;

        let mut rows: Vec<(&str, String, String, &str)> = Vec::new();
        for (label, membership_id, associate_source, expected) in [
            (
                "the target is unassociated, one collaboration",
                &first,
                true,
                UNASSOCIATED_TARGET,
            ),
            (
                "the source is unassociated, one collaboration",
                &first,
                false,
                UNASSOCIATED_SOURCE,
            ),
            (
                "the target is unassociated, another collaboration",
                &second,
                true,
                UNASSOCIATED_TARGET,
            ),
            (
                "the source is unassociated, another collaboration",
                &second,
                false,
                UNASSOCIATED_SOURCE,
            ),
        ] {
            let suffix = rows.len();
            let source = id_namespace(&emulator, &format!("fixed-source-{suffix}"), "SOURCE").await;
            let target = id_namespace(&emulator, &format!("fixed-target-{suffix}"), "TARGET").await;
            // Exactly one of the two namespaces enters the collaboration, so the other is the
            // one the workflow maps that no association of it brought in.
            let associated = if associate_source { &source } else { &target };
            associate(
                &emulator,
                membership_id,
                &format!("fixed-link-{suffix}"),
                associated,
            )
            .await;
            let workflow_arn = id_mapping_workflow(
                &emulator,
                &format!("fixed-workflow-{suffix}"),
                &[(source, Some("SOURCE")), (target, Some("TARGET"))],
            )
            .await;
            rows.push((label, membership_id.clone(), workflow_arn, expected));
        }

        for (case, membership_id, workflow_arn, expected) in rows {
            let (status, answered) = emulator
                .cleanrooms(
                    "POST",
                    &format!("/memberships/{membership_id}/idmappingtables"),
                    Some(table("people", &workflow_arn, None)),
                )
                .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status}: {answered}"
            );
            let code = error_code(&answered);
            assert_eq!(
                code, "ValidationException",
                "case {case:?}: expected ValidationException, got {code:?}"
            );
            let stated = error_message(&answered);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            assert!(
                emulator.store().lock().id_mapping_tables.is_empty(),
                "case {case:?}: a refused create must store nothing"
            );
        }
    }
}
