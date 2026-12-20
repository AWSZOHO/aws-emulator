// SPDX-License-Identifier: CC0-1.0

//! The flow another Amazon Web Services service creates in this account ON A CUSTOMER'S
//! BEHALF.
//!
//! Some services set up an Amazon AppFlow flow as part of configuring themselves — the
//! ingestion a Customer Profiles integration reads through is one — and the flow that
//! results is an ordinary flow OF THIS ACCOUNT: `DescribeFlow` describes it, `ListFlows`
//! lists it, `StartFlow` runs it. So such a flow is stored in the one store every
//! operation of this service reads ([`super::ComAmazonawsAppflowSandstoneconfigurationservicelambdaState::flows`]),
//! through the one entry point below, rather than being tracked by the service that asked
//! for it: a flow the asking service alone knew about would be a flow no AppFlow
//! operation could serve.
//!
//! What the entry point owns is everything AppFlow decides about a flow: its ARN
//! ([`super::flow_arn`]), the containers AppFlow materialises on a stored definition
//! ([`super::materialize_definition_containers`]), the key a flow naming none is
//! encrypted with, the version its data schema is at, and its status. The asking service
//! owns only the definition it hands over — which is the half IT was given.
//!
//! The flow is created AND activated, because the service asking for it is also arming
//! it: a scheduled or event-driven flow is created as a draft by a caller that will
//! activate it later ([`super::initial_flow_status`]), whereas a service that creates a
//! flow as part of configuring its own ingestion has already asked for the transfer to
//! happen, so the flow it leaves behind is one AppFlow runs
//! ([`super::Flow::activate_trigger`]).

use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::ops::types::{
    DestinationFlowConfig, MetadataCatalogConfig, SourceFlowConfig, Task, TriggerConfig,
};

/// The definition another service hands AppFlow for a flow it is having created on a
/// customer's behalf: the halves of a flow that service was given or chose.
///
/// Everything AppFlow itself decides about the flow is absent here and filled in by
/// [`super::ComAmazonawsAppflowSandstoneconfigurationservicelambdaState::put_managed_flow`].
#[derive(Debug, Clone, Default)]
pub struct ManagedFlowDefinition {
    /// `flowName`: the name the flow is addressed by, unique in the account.
    pub flow_name: String,
    /// `description`, as the asking service was given it.
    pub description: Option<String>,
    /// `kmsArn`: the key the flow's data is encrypted with, or `None` to encrypt it with
    /// the key AppFlow manages for the account, exactly as a flow created with no key of
    /// its own is.
    pub kms_arn: Option<String>,
    /// `sourceFlowConfig`: where the flow reads from.
    pub source_flow_config: SourceFlowConfig,
    /// `destinationFlowConfigList`: where the flow writes to — for a service that had the
    /// flow created to feed itself, its own resource.
    pub destination_flow_config_list: Vec<DestinationFlowConfig>,
    /// `tasks`: the mapping the flow applies to the records it moves.
    pub tasks: Vec<Task>,
    /// `triggerConfig`: what runs the flow.
    pub trigger_config: TriggerConfig,
    /// `metadataCatalogConfig`, as the asking service was given it.
    pub metadata_catalog_config: Option<MetadataCatalogConfig>,
    /// `tags`, as the asking service was given them.
    pub tags: BTreeMap<String, String>,
    /// The principal this write is attributed to: the flow's `createdBy`, and its
    /// `lastUpdatedBy` on a re-definition. Resolved by the asking service from the
    /// request it is serving ([`super::caller_arn`]), so the flow names the identity that
    /// asked for it rather than one invented here.
    pub created_by: String,
}

/// What a write of a managed flow did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManagedFlowWrite {
    /// The flow is stored, under the ARN this carries — minted by AppFlow when the flow
    /// was created, and the same ARN on every later re-definition of it.
    Stored(String),
    /// The account already holds a flow of that name which this write was not permitted
    /// to re-define, so nothing was written: a flow name identifies one flow of the
    /// account, whoever created it.
    NameInUse,
    /// The account already holds [`super::MAX_FLOWS_PER_ACCOUNT`] flows, so nothing was
    /// written.
    QuotaExceeded,
}

impl super::ComAmazonawsAppflowSandstoneconfigurationservicelambdaState {
    /// Store the flow `definition` describes as a flow of this account, answering its ARN.
    ///
    /// `engine` is the shared engine this store lives on, so a definition naming no `kmsArn`
    /// is encrypted under the same Amazon Web Services managed key a flow created through
    /// `CreateFlow` is ([`super::managed_kms_key_arn`]) rather than under a second key only
    /// this path knows.
    ///
    /// `redefining` is the flow name this write may REPLACE the definition of: the name
    /// the asking service's own record already says it had this flow created under, or
    /// `None` for a write that may only create. A name the account holds and this write
    /// may not replace is [`ManagedFlowWrite::NameInUse`] — the flow of another definition
    /// is not overwritten because a second service asked for a flow of the same name.
    ///
    /// A re-definition keeps what identifies the flow — its ARN, the instant it was
    /// created, the principal that created it and the runs it has recorded — and advances
    /// `schemaVersion` only when the data schema itself changed, exactly as a caller's own
    /// `UpdateFlow` does.
    pub fn put_managed_flow<Eng: Send + Sync + 'static>(
        &mut self,
        engine: &Eng,
        region: &str,
        now: SystemTime,
        redefining: Option<&str>,
        definition: ManagedFlowDefinition,
    ) -> ManagedFlowWrite {
        let ManagedFlowDefinition {
            flow_name,
            description,
            kms_arn,
            source_flow_config,
            mut destination_flow_config_list,
            mut tasks,
            mut trigger_config,
            mut metadata_catalog_config,
            tags,
            created_by,
        } = definition;
        // The definition AppFlow STORES rather than the sparse one it was handed, so a
        // read of this flow answers with the containers every stored flow carries.
        super::materialize_definition_containers(
            &mut trigger_config,
            &mut destination_flow_config_list,
            &mut tasks,
            &mut metadata_catalog_config,
        );
        let kms_arn = Some(match kms_arn {
            Some(named) => named,
            None => super::managed_kms_key_arn(engine, self, region),
        });

        if let Some(held) = self.flows.get_mut(&flow_name) {
            if redefining != Some(flow_name.as_str()) {
                return ManagedFlowWrite::NameInUse;
            }
            // `schemaVersion` counts a change to the data schema and nothing else, so the
            // schema is compared BEFORE the new definition is stored.
            let schema_changed =
                super::schema_descriptor(&tasks) != held.schema_descriptor();
            // The key this flow was encrypted under BEFORE the re-definition, which may be
            // another than the one it is encrypted under after it.
            let previous_key = held.kms_arn.clone();
            held.description = description;
            held.kms_arn = kms_arn.clone();
            held.trigger_config = trigger_config;
            held.source_flow_config = source_flow_config;
            held.destination_flow_config_list = destination_flow_config_list;
            held.tasks = tasks;
            held.tags = tags;
            held.metadata_catalog_config = metadata_catalog_config;
            // The re-definition is stamped as LATER than the definition it replaces,
            // whichever millisecond this host performed the two writes in.
            held.last_updated_at = super::stamped_after(now, held.last_updated_at);
            held.last_updated_by = created_by;
            if schema_changed {
                held.schema_version += 1;
            }
            // The service that re-defined the flow is arming it too, so a flow left as a
            // draft or suspended is active again; a status the flow's own lifecycle moved
            // it to otherwise is not reset.
            held.activate_trigger();
            let flow_arn = held.flow_arn.clone();
            self.settle_flow_key_grants(engine, kms_arn.as_deref(), previous_key.as_deref());
            return ManagedFlowWrite::Stored(flow_arn);
        }

        if self.flows.len() >= super::MAX_FLOWS_PER_ACCOUNT {
            return ManagedFlowWrite::QuotaExceeded;
        }

        let mut flow = super::Flow {
            flow_arn: super::flow_arn(region, &flow_name),
            flow_name: flow_name.clone(),
            // No `CreateFlow` stored this flow and no `UpdateFlow` has re-defined it, so
            // it carries neither call's idempotency token.
            client_token: None,
            last_update_client_token: None,
            description,
            kms_arn: kms_arn.clone(),
            flow_status: super::initial_flow_status(&trigger_config),
            flow_status_message: None,
            trigger_config,
            source_flow_config,
            destination_flow_config_list,
            tasks,
            tags,
            metadata_catalog_config,
            created_at: now,
            last_updated_at: now,
            created_by: created_by.clone(),
            last_updated_by: created_by,
            // The first version of this flow's definition.
            schema_version: 1,
            executions: Vec::new(),
        };
        // Created AND activated: see this module's header.
        flow.activate_trigger();
        let flow_arn = flow.flow_arn.clone();
        self.flows.insert(flow_name, flow);
        self.settle_flow_key_grants(engine, kms_arn.as_deref(), None);
        ManagedFlowWrite::Stored(flow_arn)
    }

    /// Bring the permission AppFlow holds on a managed flow's key into line with the key the
    /// flow is encrypted under AFTER the write: `holds` is that key, and `released` the key
    /// it was encrypted under before, if the write moved it.
    ///
    /// A flow this service stores is encrypted under a KMS key whichever call stored it, and
    /// a run of it asks that key for the data key its output is sealed under, so AppFlow
    /// holds the same standing permission here as it does on the key a caller's own
    /// `CreateFlow` named (`super::flow_encryption_key`) — and a key this account's flows no
    /// longer name holds none.
    fn settle_flow_key_grants<Eng: Send + Sync + 'static>(
        &self,
        engine: &Eng,
        holds: Option<&str>,
        released: Option<&str>,
    ) {
        if let Some(flow_key) = holds {
            super::grant_appflow_use_of_key(engine, flow_key);
        }
        if let Some(released) = released.filter(|released| Some(*released) != holds) {
            if !self.any_flow_encrypted_under(released) {
                super::retire_appflow_use_of_key(engine, released);
            }
        }
    }

    /// Drop the managed flow of this name, answering whether the account held one.
    ///
    /// For the service that had the flow created, when the resource the flow was created
    /// FOR is gone: the flow exists to feed that resource, so it goes with it. The flow is
    /// removed whatever state it is in — the caller's own `DeleteFlow` asks for
    /// `forceDelete` to destroy a flow that is in use, and a flow whose reason to exist has
    /// been deleted is exactly that case — and with it the runs it recorded.
    ///
    /// `engine` is the shared engine this store lives on, so the permission AppFlow held on
    /// the deleted flow's key goes back when no flow of the account names that key any more
    /// ([`Self::settle_flow_key_grants`]).
    pub fn delete_managed_flow<Eng: Send + Sync + 'static>(
        &mut self,
        engine: &Eng,
        flow_name: &str,
    ) -> bool {
        let Some(flow) = self.flows.remove(flow_name) else {
            return false;
        };
        self.settle_flow_key_grants(engine, None, flow.kms_arn.as_deref());
        true
    }
}
