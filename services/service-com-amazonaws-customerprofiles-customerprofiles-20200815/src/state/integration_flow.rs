// SPDX-License-Identifier: CC0-1.0

//! The Amazon AppFlow flow Customer Profiles has created ON THE CALLER'S BEHALF for an
//! integration whose source it reads through AppFlow.
//!
//! `PutIntegration`'s `FlowDefinition` is "[t]he configurations that control how Customer
//! Profiles retrieves data from the source, Amazon AppFlow. Customer Profiles uses this
//! information to create an AppFlow flow on behalf of customers", so a put carrying one
//! leaves a real flow behind in the account: `appflow:DescribeFlow` describes it,
//! `appflow:ListFlows` lists it, and the flow-level operations manage it. The integration
//! is then addressed by that flow's ARN, because the flow IS the source Customer Profiles
//! reads through.
//!
//! The flow therefore belongs to Amazon AppFlow, not to this service: it is written into
//! the AppFlow store in the SAME shared engine, through that service's own entry point for
//! a flow another service has it create ([`appflow::state::put_managed_flow`]), which is
//! what mints the flow's ARN and decides its status and schema version. Nothing here keeps
//! a flow of its own: the integration record holds only the flow's NAME, so that a later
//! put of the same integration re-defines that same flow.
//!
//! What this module owns is the half Customer Profiles decides: the DESTINATION of the
//! flow, which is this domain and the object type the integration ingests through, and the
//! rendering of the source, tasks and trigger the put was given into the shapes AppFlow
//! declares for them. The two services model those configurations separately — the
//! Customer Profiles copies carry only the connectors it supports — so each member is
//! carried across explicitly below and nothing is invented on the way.
//!
//! [`appflow::state::put_managed_flow`]: ::service_com_amazonaws_appflow_sandstoneconfigurationservicelambda::state::ComAmazonawsAppflowSandstoneconfigurationservicelambdaState::put_managed_flow

use std::collections::HashMap;
use std::time::SystemTime;

use ::service_com_amazonaws_appflow_sandstoneconfigurationservicelambda::ops::types as appflow;
use ::service_com_amazonaws_appflow_sandstoneconfigurationservicelambda::state as appflow_state;

use crate::ops::types as profiles;

/// The `ConnectorType` of the AppFlow destination that writes into a Customer Profiles
/// domain — the destination every flow this service has created carries, because the flow
/// exists to feed this domain.
pub const CUSTOMER_PROFILES_CONNECTOR: &str = "CustomerProfiles";

/// What writing the flow of an integration did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IntegrationFlowWrite {
    /// The flow is stored in Amazon AppFlow, under the ARN that service minted for it —
    /// the `Uri` the integration is addressed by.
    Stored(String),
    /// Amazon AppFlow would not store the flow, carrying the sentence to refuse the put
    /// with: a bad request, because what it refused is the definition the request carried.
    Refused(String),
    /// The AppFlow store could not be reached at all, so no flow could be created — a
    /// fault of this emulator rather than anything the request carried.
    Unavailable,
}

/// WHICH integration the flow is being created for: the resources of this service the
/// flow writes into, and the flow the integration already records.
#[derive(Debug, Clone, Copy)]
pub struct IntegrationFlowTarget<'a> {
    /// The domain the integration belongs to, which the flow's destination names.
    pub domain_name: &'a str,
    /// The profile object type the integration ingests through, which the flow's
    /// destination writes into.
    pub object_type_name: Option<&'a str>,
    /// The flow name the integration already records, so a put that re-states an
    /// integration re-defines the flow it had created instead of colliding with it;
    /// `None` for a put that attaches a new integration.
    pub redefining: Option<&'a str>,
    /// The `Tags` the integration carries, which the flow created for it carries too: the
    /// flow is part of the integration, so the tags that organise and control access to
    /// the integration reach it as well.
    pub tags: Option<&'a HashMap<String, String>>,
}

/// Create (or re-define) the Amazon AppFlow flow `flow` describes for the integration
/// `target` names, answering the ARN AppFlow minted for it.
pub fn put_integration_flow<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    now: SystemTime,
    target: IntegrationFlowTarget<'_>,
    flow: &profiles::FlowDefinition,
) -> IntegrationFlowWrite {
    let Some(flows) = appflow_state::service_state(engine) else {
        return IntegrationFlowWrite::Unavailable;
    };
    let definition = appflow_state::ManagedFlowDefinition {
        flow_name: flow.flow_name.clone(),
        description: flow.description.clone(),
        // `FlowDefinition$KmsArn` is required, so the flow is always encrypted with the key
        // the integration named rather than with the key AppFlow manages for the account.
        kms_arn: Some(flow.kms_arn.clone()),
        source_flow_config: source_flow_config(&flow.source_flow_config),
        destination_flow_config_list: vec![customer_profiles_destination(
            target.domain_name,
            target.object_type_name,
        )],
        tasks: flow.tasks.iter().map(task).collect(),
        trigger_config: trigger_config(&flow.trigger_config),
        // `FlowDefinition` carries no metadata catalog configuration, so the flow is
        // created with none; AppFlow materialises the container itself.
        metadata_catalog_config: None,
        // `FlowDefinition` carries no tags of its own: the flow created for an integration
        // carries the INTEGRATION's tags, which is what a read of that flow reports.
        tags: target
            .tags
            .map(|tags| {
                tags.iter()
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect()
            })
            .unwrap_or_default(),
        // The flow is created on the caller's behalf, so it records the identity that
        // asked for the integration — resolved by AppFlow's own reading of the request's
        // credential, the reading a flow created directly through that service gets.
        created_by: appflow_state::caller_arn(engine, ctx),
    };
    let written = flows
        .lock()
        .put_managed_flow(engine, region, now, target.redefining, definition);
    match written {
        appflow_state::ManagedFlowWrite::Stored(flow_arn) => {
            IntegrationFlowWrite::Stored(flow_arn)
        }
        appflow_state::ManagedFlowWrite::NameInUse => {
            IntegrationFlowWrite::Refused(flow_name_in_use(&flow.flow_name))
        }
        appflow_state::ManagedFlowWrite::QuotaExceeded => {
            IntegrationFlowWrite::Refused(FLOW_QUOTA_EXCEEDED.to_string())
        }
    }
}

/// Drop the Amazon AppFlow flow an integration read its source through, for an integration
/// that has been deleted: the flow was created to feed that integration, so it goes with
/// it. Answers whether AppFlow held such a flow.
pub fn delete_integration_flow<Eng: Send + Sync + 'static>(engine: &Eng, flow_name: &str) -> bool {
    appflow_state::service_state(engine)
        .is_some_and(|flows| flows.lock().delete_managed_flow(engine, flow_name))
}

/// The `BadRequestException` message for a put whose flow name is one the account already
/// holds a different flow under: the flow cannot be created, so the integration is not
/// attached. Its only variable part is the `FlowName` the request's `FlowDefinition`
/// carried.
pub fn flow_name_in_use(flow_name: &str) -> String {
    format!("Flow with name {flow_name} already exists")
}

/// The `BadRequestException` message for a put whose flow the account has no room left
/// for: the flow quota Amazon AppFlow enforces is reached, so there is no flow to attach
/// the integration to. Fixed text, interpolating nothing.
pub const FLOW_QUOTA_EXCEEDED: &str =
    "The flow for this integration could not be created because the account has reached \
     its Amazon AppFlow flow quota";

/// The flow's Customer Profiles destination: this domain, and the object type the
/// integration ingests through.
fn customer_profiles_destination(
    domain_name: &str,
    object_type_name: Option<&str>,
) -> appflow::DestinationFlowConfig {
    appflow::DestinationFlowConfig {
        connector_type: CUSTOMER_PROFILES_CONNECTOR.to_string(),
        destination_connector_properties: appflow::DestinationConnectorProperties {
            customer_profiles: Some(appflow::CustomerProfilesDestinationProperties {
                domain_name: domain_name.to_string(),
                object_type_name: object_type_name.map(str::to_string),
            }),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// The flow's source, as AppFlow declares one: the connector the integration reads, the
/// profile that connector is reached through, and the properties of the one connector the
/// configuration names.
fn source_flow_config(source: &profiles::SourceFlowConfig) -> appflow::SourceFlowConfig {
    appflow::SourceFlowConfig {
        connector_type: source.connector_type.clone(),
        connector_profile_name: source.connector_profile_name.clone(),
        source_connector_properties: appflow::SourceConnectorProperties {
            marketo: source.source_connector_properties.marketo.as_ref().map(
                |marketo| appflow::MarketoSourceProperties {
                    object: marketo.object.clone(),
                },
            ),
            s3: source
                .source_connector_properties
                .s3
                .as_ref()
                .map(|s3| appflow::S3SourceProperties {
                    bucket_name: s3.bucket_name.clone(),
                    bucket_prefix: s3.bucket_prefix.clone(),
                    // The Customer Profiles copy of the source properties declares no
                    // input format, so the flow is created with none and the source is
                    // read in AppFlow's own default format for a file.
                    s3_input_format_config: None,
                }),
            salesforce: source.source_connector_properties.salesforce.as_ref().map(
                |salesforce| appflow::SalesforceSourceProperties {
                    object: salesforce.object.clone(),
                    enable_dynamic_field_update: salesforce.enable_dynamic_field_update,
                    include_deleted_records: salesforce.include_deleted_records,
                    // Not declared by the Customer Profiles copy either.
                    data_transfer_api: None,
                },
            ),
            service_now: source.source_connector_properties.service_now.as_ref().map(
                |service_now| appflow::ServiceNowSourceProperties {
                    object: service_now.object.clone(),
                },
            ),
            zendesk: source.source_connector_properties.zendesk.as_ref().map(
                |zendesk| appflow::ZendeskSourceProperties {
                    object: zendesk.object.clone(),
                },
            ),
            ..Default::default()
        },
        incremental_pull_config: source.incremental_pull_config.as_ref().map(|incremental| {
            appflow::IncrementalPullConfig {
                datetime_type_field_name: incremental.datetime_type_field_name.clone(),
            }
        }),
        ..Default::default()
    }
}

/// One task of the flow, as AppFlow declares one.
fn task(task: &profiles::Task) -> appflow::Task {
    appflow::Task {
        source_fields: task.source_fields.clone(),
        connector_operator: task.connector_operator.as_ref().map(|operator| {
            appflow::ConnectorOperator {
                marketo: operator.marketo.clone(),
                s3: operator.s3.clone(),
                salesforce: operator.salesforce.clone(),
                service_now: operator.service_now.clone(),
                zendesk: operator.zendesk.clone(),
                ..Default::default()
            }
        }),
        destination_field: task.destination_field.clone(),
        task_type: task.task_type.clone(),
        task_properties: task.task_properties.clone(),
    }
}

/// What runs the flow, as AppFlow declares it.
fn trigger_config(trigger: &profiles::TriggerConfig) -> appflow::TriggerConfig {
    appflow::TriggerConfig {
        trigger_type: trigger.trigger_type.clone(),
        trigger_properties: trigger.trigger_properties.as_ref().map(|properties| {
            appflow::TriggerProperties {
                scheduled: properties.scheduled.as_ref().map(|scheduled| {
                    appflow::ScheduledTriggerProperties {
                        schedule_expression: scheduled.schedule_expression.clone(),
                        data_pull_mode: scheduled.data_pull_mode.clone(),
                        schedule_start_time: scheduled.schedule_start_time,
                        schedule_end_time: scheduled.schedule_end_time,
                        timezone: scheduled.timezone.clone(),
                        schedule_offset: scheduled.schedule_offset,
                        first_execution_from: scheduled.first_execution_from,
                        // The Customer Profiles copy of the scheduled properties declares
                        // no deactivation threshold, so the flow is created with none.
                        flow_error_deactivation_threshold: None,
                    }
                }),
            }
        }),
    }
}

/// Whether `trigger` is a schedule-run trigger carrying no schedule, which is a definition
/// Amazon AppFlow cannot store a flow from — asked of the rendered trigger through that
/// service's own reading of it, so the two services cannot disagree about which definitions
/// are usable.
pub fn integration_flow_trigger_incomplete(trigger: &profiles::TriggerConfig) -> bool {
    appflow_state::scheduled_trigger_missing_schedule(&trigger_config(trigger))
}

/// The `BadRequestException` message for a put whose flow runs on a schedule but states
/// none. Fixed text, interpolating nothing.
pub const FLOW_SCHEDULE_MISSING: &str =
    "TriggerProperties.Scheduled must be specified when TriggerType is Scheduled";
