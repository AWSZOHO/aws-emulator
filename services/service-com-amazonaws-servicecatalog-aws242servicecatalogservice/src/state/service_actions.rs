// SPDX-License-Identifier: CC0-1.0

//! The EXECUTION of a self-service action on a provisioned product.
//!
//! Which actions can be executed on a provisioned product is decided by the association
//! `AssociateServiceActionWithProvisioningArtifact` stores on a product VERSION
//! ([`super::ProvisioningArtifact::service_action_ids`]): a provisioned product carries the
//! version it was provisioned from, so the actions available on it are the ones associated
//! with that version, and an action associated with none of them is not available on it
//! ([`service_action_not_associated_message`]).
//!
//! What such an execution RUNS is not this service's work — it is the Systems Manager
//! automation the action's definition names ([`super::service_action_automation`]) — so the
//! record of one reports that automation and settles on what that service answered for it.

use std::time::SystemTime;

use crate::ops::types::RecordOutput;

use super::{
    AutomationProgress, ComAmazonawsServicecatalogAws242servicecatalogserviceState as CatalogState,
    Record,
};

/// The `ProvisionedProductStatus` values a provisioned product must be in for a
/// self-service action to be executed on it: the two stable ones.
///
/// The action is performed on the RESOURCES the provisioning stood up, and the model
/// documents the transitive statuses as exactly the ones to wait out — `UNDER_CHANGE`:
/// "operations performed might not have valid results. Wait for an AVAILABLE status before
/// performing operations", `PLAN_IN_PROGRESS`: "resources have not yet been created" — and
/// `ERROR` as a provisioned product whose "stack is not running". So an execution is
/// accepted from the stable statuses and refused from every other
/// ([`service_action_not_executable_message`]).
pub const SERVICE_ACTION_EXECUTABLE_PROVISIONED_PRODUCT_STATUSES: &[&str] = &[
    super::PROVISIONED_PRODUCT_STATUS_AVAILABLE,
    super::PROVISIONED_PRODUCT_STATUS_TAINTED,
];

/// Why an execution of a self-service action whose definition names no Systems Manager
/// document could not run: there is nothing to run, which this service decides from its
/// own record of the action and so words itself, no call having been made.
pub const NO_AUTOMATION_ADDRESSED: &str =
    "The self-service action names no Systems Manager automation document.";

/// The `OutputKey` the record of an execution of a self-service action reports the action
/// it ran under.
///
/// A record's outputs are "information about the product created as the result of a
/// request", and what an execution of a self-service action reports is the action that was
/// executed and the automation it started: RECORDED BEHAVIOUR (corpus
/// `simparity-behavioral-aws-v1`, check
/// `servicecatalog.execute-service-action-not-associated-with-artifact-rejected`).
pub const RECORD_OUTPUT_PROVISIONED_PRODUCT_ACTION_ID: &str = "ProvisionedProductActionId";

/// The `Description` the action entry carries: "the description of the output", which for
/// this entry is Service Catalog's own fixed text rather than anything a template declares,
/// so every execution reports the same sentence for it.
pub const RECORD_OUTPUT_PROVISIONED_PRODUCT_ACTION_ID_DESCRIPTION: &str =
    "The id of provisioned product action.";

/// The `OutputKey` the same record reports the AUTOMATION that execution started under; see
/// [`RECORD_OUTPUT_PROVISIONED_PRODUCT_ACTION_ID`] for where both keys come from.
pub const RECORD_OUTPUT_AUTOMATION_EXECUTION_ID: &str = "AutomationExecutionID";

/// The `Description` the automation entry carries, Service Catalog's own fixed text the same
/// way [`RECORD_OUTPUT_PROVISIONED_PRODUCT_ACTION_ID_DESCRIPTION`] is.
pub const RECORD_OUTPUT_AUTOMATION_EXECUTION_ID_DESCRIPTION: &str =
    "The execution id for SSM automation.";

/// What one execution of a self-service action RAN, as the record of it reports it.
#[derive(Debug, Clone)]
pub struct ServiceActionExecution {
    /// The self-service action that was executed.
    pub service_action_id: String,
    /// The Region the automation was started in: the one the provisioned product the
    /// action was executed on lives in, where its own resources are. Stored on the
    /// execution because a record OUTLIVES the provisioned product it describes, so the
    /// automation is read back there however the provisioned product fares.
    pub region: String,
    /// The automation Systems Manager started for it, by the execution id it minted;
    /// `None` until Systems Manager has answered for the automation, and for an execution
    /// it would not run — there being no automation to name.
    pub automation_execution_id: Option<String>,
    /// What that automation PRODUCED, as Systems Manager reported it when the automation
    /// ended ([`super::AutomationOutputs`]): the record of the execution reports those
    /// outputs as its own ([`service_action_record_outputs`]).
    ///
    /// Empty until the automation has ended, and for one that produced nothing. Written
    /// when the execution settles, because the outputs are the ENDED automation's and a
    /// record outlives the automation it reports.
    pub automation_outputs: super::AutomationOutputs,
    /// Whether Systems Manager has answered that the automation ENDED, which is what says
    /// this execution has been settled against the service that ran it
    /// ([`settle_service_action_executions`]).
    ///
    /// `false` for an execution that service has not answered for yet, and for one it would
    /// not run at all — there being no automation to answer for.
    pub automation_ended: bool,
}

/// The `RecordOutputs` of `record`, for the record of an EXECUTION of a self-service
/// action: what that execution affected, what it ran, and what the run produced. Empty for
/// every other record, whose outputs are the ones the stack its launch stood up holds.
///
/// `deployed` is the outputs of the DEPLOYMENT the provisioned product the action was
/// executed on is backed by, as CloudFormation reports them ([`super::launch_outputs`]),
/// which carry that deployment's own handle under [`super::STACK_ARN_OUTPUT`]. An execution
/// is performed on those resources, so the record of one reports the RESOURCE it affected
/// first, then the action, then the outputs the automation produced, then the automation
/// itself — the order Service Catalog reports them in, the model fixing neither the keys nor
/// their order (`smithy_query query="shape" shape="RecordOutput"`). An execution produced no
/// product of its own, so the outputs the stack's own template declares are not among them:
/// what this request produced is what the automation produced.
///
/// A provisioned product nothing stood a deployment up for, and one CloudFormation would not
/// answer for, name no resource here: the record then reports what this service ran and
/// nothing of a deployment it could not read.
///
/// Every value of this service's own entries is read from the stored execution, so a record
/// reports the automation Systems Manager really started for it, the outputs that automation
/// really produced, and nothing before Systems Manager has answered.
pub fn service_action_record_outputs(
    record: &Record,
    deployed: Vec<RecordOutput>,
) -> Vec<RecordOutput> {
    let Some(executed) = record.service_action.as_ref() else {
        return Vec::new();
    };
    // The deployment's own handle, which the reading of a deployment's outputs reports
    // under [`super::STACK_ARN_OUTPUT`]: the resource the action was performed on.
    let mut outputs: Vec<RecordOutput> = deployed
        .into_iter()
        .filter(|output| output.output_key.as_deref() == Some(super::STACK_ARN_OUTPUT))
        .collect();
    outputs.push(RecordOutput {
        output_key: Some(RECORD_OUTPUT_PROVISIONED_PRODUCT_ACTION_ID.to_string()),
        output_value: Some(executed.service_action_id.clone()),
        description: Some(RECORD_OUTPUT_PROVISIONED_PRODUCT_ACTION_ID_DESCRIPTION.to_string()),
    });
    // What the automation produced, under the step-and-output name the runbook defines it
    // by. The values are the automation's own, and a record states each as the LIST it is.
    outputs.extend(
        executed
            .automation_outputs
            .iter()
            .map(|(key, values)| RecordOutput {
                output_key: Some(key.clone()),
                output_value: Some(automation_output_value(values)),
                // The outputs of a runbook's steps carry no description: the runbook
                // defines no text for them, and this service invents none.
                description: None,
            }),
    );
    outputs.extend(
        executed
            .automation_execution_id
            .iter()
            .map(|automation_execution_id| RecordOutput {
                output_key: Some(RECORD_OUTPUT_AUTOMATION_EXECUTION_ID.to_string()),
                output_value: Some(automation_execution_id.clone()),
                description: Some(RECORD_OUTPUT_AUTOMATION_EXECUTION_ID_DESCRIPTION.to_string()),
            }),
    );
    outputs
}

/// One automation output as a record states it: the LIST of values that step produced,
/// each quoted, as one `OutputValue`.
///
/// An automation's output is a list (`AutomationExecution$Outputs` maps each output name to
/// "the list of execution outputs") and a `RecordOutput$OutputValue` is one string, so the
/// list is stated as a list. RECORDED BEHAVIOUR: Service Catalog states it in the bracketed,
/// single-quoted form (corpus `simparity-wire-aws-v1`, fixture
/// `servicecatalog-service-action-execute-on-provisioned-product`); the model fixes no
/// rendering, and the VALUES are the automation's own.
fn automation_output_value(values: &[String]) -> String {
    let stated: Vec<String> = values.iter().map(|value| format!("'{value}'")).collect();
    format!("[{}]", stated.join(", "))
}

/// The sentence an execution of a self-service action on a provisioned product is refused
/// with when that action is associated with none of the provisioned product's versions:
/// the action is not available there, so there is nothing of that name to execute on it.
///
/// AWS names both resources of the pair that does not exist — the action asked for and the
/// provisioned product it was asked for on — and those two ids are the only variable
/// parts.
pub fn service_action_not_associated_message(
    service_action_id: &str,
    provisioned_product_id: &str,
) -> String {
    format!(
        "ServiceAction: {service_action_id} is not associated with ProvisionedProduct \
         {provisioned_product_id}"
    )
}

/// The sentence an execution of a self-service action is refused with when the provisioned
/// product it was asked for is not in a status that allows actions
/// ([`SERVICE_ACTION_EXECUTABLE_PROVISIONED_PRODUCT_STATUSES`]): the operation its last
/// record describes is still in flight, or its resources are not standing.
///
/// One sentence covers the whole class — it names both reasons — and the only variable part
/// is the action the request asked to execute.
pub fn service_action_not_executable_message(service_action_id: &str) -> String {
    format!(
        "Can't execute action {service_action_id} because it's still under change or its \
         status does not allow Actions."
    )
}

/// Materialise what Systems Manager has done with the automation of every execution of a
/// self-service action this store still reports as in flight.
///
/// An execution of a self-service action is complete when the automation it started is, and
/// what that automation came to — when it ended, whether it succeeded and what it produced —
/// is Systems Manager's work: so a reader whose answer depends on such an execution asks
/// Systems Manager how far it has got and WRITES what it answered into the record,
/// materialising an outcome the other service's clock had already made due, which was owed
/// whether or not anybody asked.
///
/// A record that already reports a terminal status is settled and is not asked about again,
/// nor is an execution Systems Manager has already answered for
/// ([`ServiceActionExecution::automation_ended`]); an automation nothing answered for leaves
/// the execution as it stands.
///
/// The store's lock is not held across the calls: the unsettled executions are collected
/// under it, each is asked for on its own, and what they answered is written under it again.
pub async fn settle_service_action_executions(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    state: &::engine::ServiceState<CatalogState>,
    now: SystemTime,
) {
    let in_flight: Vec<(String, String, String)> = {
        let held = state.lock();
        held.records
            .values()
            .filter(|record| record.status(now) == super::RECORD_STATUS_CREATED)
            .filter_map(|record| {
                let executed = record.service_action.as_ref()?;
                if executed.automation_ended {
                    return None;
                }
                let automation_execution_id = executed.automation_execution_id.clone()?;
                Some((
                    record.id.clone(),
                    executed.region.clone(),
                    automation_execution_id,
                ))
            })
            .collect()
    };
    for (record_id, region, automation_execution_id) in in_flight {
        let progress =
            super::automation_progress(ctx, &region, &automation_execution_id).await;
        state
            .lock()
            .settle_service_action_execution(&record_id, &progress, now);
    }
}

impl CatalogState {
    /// Write what Systems Manager answered about the automation the execution `record_id`
    /// describes started ([`settle_service_action_executions`]).
    ///
    /// The automation ended: the execution ended with it, at the instant Systems Manager
    /// gave, carrying that service's own failure if the automation did not succeed and the
    /// outputs it produced. The automation is still running: the execution is still in
    /// flight, however long this service's own span was, so the instant its completion falls
    /// due is kept ahead of now. Nothing answered: nothing is written.
    pub fn settle_service_action_execution(
        &mut self,
        record_id: &str,
        progress: &AutomationProgress,
        now: SystemTime,
    ) {
        let Some(record) = self.records.get_mut(record_id) else {
            return;
        };
        match progress {
            AutomationProgress::Ended {
                at,
                failure,
                outputs,
            } => {
                record.completed_at = *at;
                record.failure = failure.clone();
                if let Some(executed) = record.service_action.as_mut() {
                    executed.automation_outputs = outputs.clone();
                    executed.automation_ended = true;
                }
            }
            AutomationProgress::Running => {
                let still_running = now + super::PROVISIONING_COMPLETES_AFTER;
                record.completed_at = record.completed_at.max(still_running);
            }
            AutomationProgress::Unknown(reason) => ::tracing::debug!(
                record = %record_id,
                %reason,
                "nothing answered for the automation this execution started"
            ),
        }
    }

    /// Record WHICH automation Systems Manager started for the execution `record_id`
    /// describes, by the execution id it minted.
    ///
    /// The automation is asked for after the request has been accepted, so this is where
    /// what Systems Manager answered is written: the record then reports that automation as
    /// one of its outputs ([`service_action_record_outputs`]). Nothing is written for a
    /// record the store no longer holds, nor for one that is not the record of an
    /// execution.
    pub fn record_service_action_automation(
        &mut self,
        record_id: &str,
        automation_execution_id: String,
    ) {
        if let Some(executed) = self
            .records
            .get_mut(record_id)
            .and_then(|record| record.service_action.as_mut())
        {
            executed.automation_execution_id = Some(automation_execution_id);
        }
    }

    /// Whether `service_action_id` is associated with the product version
    /// `provisioning_artifact_id` of `product_id`.
    ///
    /// The one reading of that triple — the association is stored on the version
    /// ([`super::ProvisioningArtifact::service_action_ids`]) — so the execution of an
    /// action and every report of a version's associations agree about it. `false` when
    /// this account holds no such product, or no such version of it.
    pub fn service_action_associated(
        &self,
        product_id: &str,
        provisioning_artifact_id: &str,
        service_action_id: &str,
    ) -> bool {
        self.products
            .get(product_id)
            .and_then(|product| {
                product
                    .provisioning_artifacts
                    .get(provisioning_artifact_id)
            })
            .is_some_and(|artifact| artifact.service_action_ids.contains(service_action_id))
    }

    /// The record of the execution a request carrying `token` already started, if that
    /// record's provisioned product still resolves at `now`.
    ///
    /// `ExecuteToken` is `@idempotencyToken` and required: "an idempotency token that
    /// uniquely identifies the execute request", so a repeat of that request is the SAME
    /// execution and answers its record rather than running the action a second time.
    /// `None` for an unseen token, or one whose provisioned product has been terminated —
    /// which is no longer a replay, exactly as a provisioning token whose provisioned
    /// product is gone is not ([`CatalogState::replayed_provision_record`]).
    pub fn replayed_service_action_execution(
        &self,
        token: &str,
        now: SystemTime,
    ) -> Option<&Record> {
        let record = self
            .records
            .get(self.service_action_execution_idempotency.get(token)?)?;
        self.provisioned_product(&record.provisioned_product_id, now)
            .map(|_| record)
    }

    /// Remember an `ExecuteToken` so a repeat replays `record_id`, bounded exactly as the
    /// other token maps of this store are: every entry whose record the store no longer
    /// holds, or whose record names a provisioned product it no longer holds, is dropped
    /// first, so the map holds at most one entry per stored record.
    pub fn remember_service_action_execution_token(&mut self, token: String, record_id: String) {
        let records = &self.records;
        let provisioned = &self.provisioned_products;
        self.service_action_execution_idempotency.retain(|_, id| {
            records
                .get(id)
                .is_some_and(|record| provisioned.contains_key(&record.provisioned_product_id))
        });
        self.service_action_execution_idempotency
            .insert(token, record_id);
    }
}
