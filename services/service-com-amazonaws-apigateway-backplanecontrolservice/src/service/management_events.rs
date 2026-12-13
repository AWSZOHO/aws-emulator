// SPDX-License-Identifier: CC0-1.0

//! This control plane's AUDIT leg: every call it serves — accepted and REFUSED alike — is a
//! management event of `apigateway.amazonaws.com`, recorded in the account's shared
//! management-event log, which is the one store CloudTrail's `LookupEvents` reports and the
//! one each LOGGING trail of the call's Region is delivered a log file from.
//!
//! Every control-plane call of an account is a management event, read-only calls included,
//! which makes the recording a property of SERVING a call and not of any one operation — so
//! it is not written per handler: an operation that records its own call records the same
//! facts as its neighbour, and an operation nobody remembered to edit records nothing at
//! all. The shared wrapper ([`service_common::audited_operation`]) is handed the
//! deserialized input before the handler runs, the handler's own `Result` after, and the
//! rendered response last; this module is only what THIS service contributes to each
//! record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]);
//! * the Region and the account the call was served for;
//! * the request and response members whose values its records WITHHOLD
//!   ([`ApiGatewayAudit::withheld_from`]); and
//! * which operations REPORT state and which CHANGE it — the one fact a record cannot read
//!   off a request, so it is stated per operation in [`audited_table`].
//!
//! Every modelled request this service serves reaches that table, because it is the table
//! `Service::override_operation` resolves every modelled operation from, so no modelled
//! request can be served by a path that records nothing. The operation this table serves
//! stays wrapped in the per-operation layer this service already served it behind
//! ([`super::StatedPerOperation`]), INSIDE which the audited call sits: a record reports the
//! operation's own input and output, so the wording of a refusal and the rendering of a
//! template cannot change the document a reader of the trail is given.
//!
//! A call this emulator has not implemented answers 501 and is NOT recorded: the wrapper
//! drops it, because event history is the record of the calls an account's APIs actually
//! served. Neither is a call to this service's `execute-api` DATA plane — an invoke of a
//! deployed stage is no control-plane call of the account, so no management event is one of
//! it.
//!
//! # What bounds the recording
//!
//! Every served call appends ONE record to the account's log, so the log is a store a caller
//! can grow per request. It is not this module's to bound and it is bounded where it lives:
//! `service_common::management_events` caps it twice over on its WRITE path — by count
//! (`MAX_RECORDED_EVENTS`, oldest dropped first) and by age (`EVENT_RETENTION`, the 90-day
//! window `LookupEvents` serves) — so a caller looping on any control-plane call cannot grow
//! it without end. What one record itself holds is capped there too, and the values a record
//! must not carry at all are stated below.

use std::sync::Arc;

use service_common::audited_operation::{AuditedService, AuditedTable, CallKind};
use service_common::management_events::{
    ManagementEventLog, RecordedSession, ServedApiCall, WithheldFromRecord,
};
use smithy_server_runtime::{OperationContext, OperationRoutingTable, PreDispatchProtocol};

/// The `eventSource` every record of this service carries.
///
/// The model's own answer and not a name assembled here:
/// `smithy_query(query="service_info")` reports
/// `awsService.cloudTrailEventSource: apigateway.amazonaws.com` — the same
/// `<endpointPrefix>.amazonaws.com` form CloudTrail stamps on every event.
pub const EVENT_SOURCE: &str = "apigateway.amazonaws.com";

/// The members this service's records carry the redaction literal for on EVERY operation.
///
/// None: this model marks no member `@sensitive` at all
/// (`smithy_query(query="shape", …)` finds the trait nowhere in it), so there is no member
/// whose value the serving API itself withholds. What a record of a particular operation
/// still does not carry is stated per operation in [`ApiGatewayAudit::withheld_from`].
pub const SENSITIVE_MEMBERS: &[&str] = &[];

/// The member an API KEY's own secret travels in: `ApiKey$value`, "the value of the API Key"
/// — the credential a client presents to a method that requires one.
const API_KEY_SECRET_MEMBER: &str = "value";

/// The redaction set of the operations whose records would otherwise carry that secret.
const API_KEY_SECRET: &[&str] = &[API_KEY_SECRET_MEMBER];

/// The operations whose request or answer carries an API key's own secret: `CreateApiKey`,
/// which mints it (and may be handed one to import), and `UpdateApiKey`, whose answer is the
/// whole key record (`smithy_query(query="operation",
/// operation="CreateApiKey,UpdateApiKey")` — both answer `ApiKey`, which holds `value`).
///
/// A record is the account's audit trail and is read by everyone who can read it, so a
/// credential never goes into one: the two calls above are recorded with the literal in
/// place of the secret. The set is by member NAME, as every withholding in this tree is, so
/// an `UpdateApiKey` patch entry's own `value` — the new name, description or enablement the
/// patch sets — is withheld with it; keeping a minted credential out of the trail is worth
/// that, and the patch's `path` still says which attribute the call changed.
const WITHHOLDS_AN_API_KEY_SECRET: &[&str] = &["CreateApiKey", "UpdateApiKey"];

/// The member `ImportApiKeys` carries its payload in: the file of API keys being imported
/// (`ImportApiKeysRequest$body`, the `@httpPayload` blob), every line of which holds a key's
/// own secret.
const IMPORTED_API_KEYS_PAYLOAD: &[&str] = &["body"];

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail reads — so it is generic over the engine type exactly as the service is.
pub struct ApiGatewayAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> ApiGatewayAudit<Eng> {
    /// Build the recorder from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The SAME shared engine this service's operations were built from, for the layer that
    /// is served in front of them and needs it — the IAM decision ahead of dispatch reads
    /// the caller's identity and its policies through it, and that layer already holds this
    /// recorder, so it reaches the one store through it rather than through a second handle.
    pub fn engine(&self) -> &Eng {
        &self.engine
    }

    /// The account's log in that engine, or `None` for an engine that carries none.
    ///
    /// The SHARED reading ([`service_common::on_behalf_of_calls::management_event_log`]), so
    /// a call recorded here lands in the very log CloudTrail's own reader holds.
    fn log(&self) -> Option<::engine::ServiceState<ManagementEventLog>> {
        ::service_common::on_behalf_of_calls::management_event_log(&*self.engine)
    }
}

impl<Eng: Send + Sync + 'static> AuditedService for ApiGatewayAudit<Eng> {
    fn record(
        &self,
        call: ServedApiCall,
        answered_as: &str,
    ) -> Option<::service_common::api_call_events::DeliveredApiCall> {
        let Some(log) = self.log() else {
            // Not silent: an unrecorded call leaves no trace in the log by definition, so
            // it leaves one here instead.
            ::tracing::warn!(
                operation = call.event_name,
                "the engine carries no management-event log: the call was served unrecorded"
            );
            return None;
        };
        // The record, and the event the account's CloudTrail fans out for it while a trail
        // of the Region is logging calls of its kind; publishing it is the wrapper's.
        // The guard is BOUND rather than used as a temporary: a local is released before
        // the handle it borrows, which a temporary at the end of this block would not be.
        let mut recording = log.lock();
        recording.record_delivered(
            call,
            ::std::time::SystemTime::now(),
            answered_as.to_string(),
        )
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // The account's own session directory, so a call made with a role session is
        // recorded as that session: the shared store the minting service wrote it to.
        ::service_common::on_behalf_of_calls::session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }

    fn event_source(&self) -> &'static str {
        EVENT_SOURCE
    }

    fn region(&self, ctx: &OperationContext<'_>) -> String {
        // The Region the call was served in, read the way every handler of this service
        // reads it — which is also the Region of every record the call touches.
        crate::state::request_region(ctx.parts())
    }

    fn account_id(&self) -> String {
        ::engine::emulator_account_id().to_string()
    }

    // `resources` is the shared recorder's default: none. The pairs CloudTrail reports in an
    // event's `Resources` are not this service's to invent — a record naming a resource
    // nothing measured would be reported to a lookup by `ResourceName` as fact — so a record
    // of a call to this service carries the call, its parameters and its outcome, and no
    // resource list.

    fn sensitive_members(&self) -> &'static [&'static str] {
        SENSITIVE_MEMBERS
    }

    fn withheld_from(&self, operation: &str) -> WithheldFromRecord<'static> {
        // Per OPERATION rather than per service, because what a member NAME means here is
        // the operation's fact: `value` is an API key's own secret on the two calls that
        // answer a whole key record, and an ordinary patch value everywhere else.
        if operation == IMPORT_API_KEYS {
            return WithheldFromRecord {
                redacted: SENSITIVE_MEMBERS,
                omitted: IMPORTED_API_KEYS_PAYLOAD,
                redacted_as: None,
            };
        }
        if WITHHOLDS_AN_API_KEY_SECRET.contains(&operation) {
            return WithheldFromRecord {
                redacted: API_KEY_SECRET,
                omitted: &[],
                redacted_as: None,
            };
        }
        WithheldFromRecord {
            redacted: self.sensitive_members(),
            omitted: self.omitted_members(),
            redacted_as: None,
        }
    }
}

/// The operation whose whole payload is a file of API keys, named once for the withholding
/// above and for the table's own row.
const IMPORT_API_KEYS: &str = "ImportApiKeys";

/// Record the call the layer in front of the operations REFUSED before any handler ran — a
/// caller IAM allows none of this action, a query value that cannot be converted to its
/// member's modelled type, a member outside a modelled constraint.
///
/// Such a call reached no handler, so the shared wrapper never sees it — and it is still a
/// control-plane call this account's API answered, which is what a management event records.
/// The record carries the code and the sentence the CALLER was answered with, the operation's
/// own read/write kind (`kind`: a refused read is recorded as a read) and NO
/// `requestParameters`: those report what a call that was authorized and DISPATCHED carried,
/// and this one was neither.
///
/// It is HELD rather than written, exactly as the wrapper holds its own: it names the request
/// by the id the CALLER was answered under, and that id exists only once the response has
/// been rendered. The layer every audited row of this service is served behind takes it from
/// there, writes it with that id and makes the deliveries the account's CloudTrail makes for
/// it. Called as the LAST thing before the refusal is answered, with nothing awaited in
/// between, which is what that hand-off rests on.
pub fn record_refused_before_dispatch<Eng: Send + Sync + 'static>(
    recorder: &ApiGatewayAudit<Eng>,
    ctx: &OperationContext<'_>,
    operation: &'static str,
    kind: CallKind,
    error_code: &str,
    error_message: &str,
) {
    ::service_common::audited_operation::hold_refused_before_dispatch(
        recorder,
        ctx,
        operation,
        kind,
        error_code,
        error_message,
    );
}

/// The envelope a pre-dispatch failure of one of this service's operations renders in: this
/// service speaks `restJson1` (`smithy_query(query="service_info")`), which is the same
/// value the generated per-operation shim passes.
const RESTJSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: "application/json",
    // restJson1 is the one protocol family that resolves an error shape from
    // `x-amzn-errortype`.
    errortype_header: true,
};

/// A call that only REPORTS state, as the table's rows name that kind.
const fn reports() -> CallKind {
    CallKind::Reporting
}

/// A call that CHANGES the account's resources.
const fn mutates() -> CallKind {
    CallKind::Mutating
}

/// Serve one operation of this service audited, as a call of the stated kind: `reports`
/// for an operation that only REPORTS state, `mutates` for one that CHANGES the account's
/// resources — which is the event's `readOnly`, and what a lookup can filter on.
///
/// The audited operation stays INSIDE the per-operation layer this service serves every
/// modelled operation behind ([`super::StatedPerOperation`]), which is handed this
/// operation's own kind so a call IT refuses ahead of dispatch is recorded as a call of that
/// same kind.
macro_rules! audited {
    (
        $table:expr, $engine:expr, $recorder:expr,
        $( $module:ident :: $operation:ident => $kind:ident ),* $(,)?
    ) => {{
        $(
            $table.serve_behind(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                $kind(),
                |audited, _envelope| {
                    super::StatedPerOperation::new(
                        audited,
                        ::std::sync::Arc::clone($recorder),
                        $kind(),
                    )
                },
            );
        )*
    }};
}

/// Every modelled operation of this service, each constructed from the shared engine and
/// served behind the audit recorder.
///
/// EVERY one is here — the 124 the model declares, one per file in `src/ops/` — because the
/// recording is the SERVICE's and not one operation's; the suite in `super`'s own tests
/// reads the operation names off the model, so an operation missing from this list fails
/// there rather than silently answering a call nothing records.
///
/// The kind per row is the operation's own semantics: `reports` for the `Get*` readers,
/// which answer what the account holds and change none of it, and `mutates` for every
/// operation that creates, imports, changes, flushes, tags, generates or removes something
/// the account then holds — the two `TestInvoke*` calls included, since each PERFORMS the
/// authorizer or the integration the method declares rather than reporting what is
/// configured.
pub fn audited_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let recorder = Arc::new(ApiGatewayAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(Arc::clone(&recorder), RESTJSON_ENVELOPE);
    let recorder = &recorder;
    audited!(
        table, engine, recorder,
        create_api_key::CreateApiKey => mutates,
        create_authorizer::CreateAuthorizer => mutates,
        create_base_path_mapping::CreateBasePathMapping => mutates,
        create_deployment::CreateDeployment => mutates,
        create_documentation_part::CreateDocumentationPart => mutates,
        create_documentation_version::CreateDocumentationVersion => mutates,
        create_domain_name::CreateDomainName => mutates,
        create_domain_name_access_association::CreateDomainNameAccessAssociation => mutates,
        create_model::CreateModel => mutates,
        create_request_validator::CreateRequestValidator => mutates,
        create_resource::CreateResource => mutates,
        create_rest_api::CreateRestApi => mutates,
        create_stage::CreateStage => mutates,
        create_usage_plan::CreateUsagePlan => mutates,
        create_usage_plan_key::CreateUsagePlanKey => mutates,
        create_vpc_link::CreateVpcLink => mutates,
        delete_api_key::DeleteApiKey => mutates,
        delete_authorizer::DeleteAuthorizer => mutates,
        delete_base_path_mapping::DeleteBasePathMapping => mutates,
        delete_client_certificate::DeleteClientCertificate => mutates,
        delete_deployment::DeleteDeployment => mutates,
        delete_documentation_part::DeleteDocumentationPart => mutates,
        delete_documentation_version::DeleteDocumentationVersion => mutates,
        delete_domain_name::DeleteDomainName => mutates,
        delete_domain_name_access_association::DeleteDomainNameAccessAssociation => mutates,
        delete_gateway_response::DeleteGatewayResponse => mutates,
        delete_integration::DeleteIntegration => mutates,
        delete_integration_response::DeleteIntegrationResponse => mutates,
        delete_method::DeleteMethod => mutates,
        delete_method_response::DeleteMethodResponse => mutates,
        delete_model::DeleteModel => mutates,
        delete_request_validator::DeleteRequestValidator => mutates,
        delete_resource::DeleteResource => mutates,
        delete_rest_api::DeleteRestApi => mutates,
        delete_stage::DeleteStage => mutates,
        delete_usage_plan::DeleteUsagePlan => mutates,
        delete_usage_plan_key::DeleteUsagePlanKey => mutates,
        delete_vpc_link::DeleteVpcLink => mutates,
        flush_stage_authorizers_cache::FlushStageAuthorizersCache => mutates,
        flush_stage_cache::FlushStageCache => mutates,
        generate_client_certificate::GenerateClientCertificate => mutates,
        get_account::GetAccount => reports,
        get_api_key::GetApiKey => reports,
        get_api_keys::GetApiKeys => reports,
        get_authorizer::GetAuthorizer => reports,
        get_authorizers::GetAuthorizers => reports,
        get_base_path_mapping::GetBasePathMapping => reports,
        get_base_path_mappings::GetBasePathMappings => reports,
        get_client_certificate::GetClientCertificate => reports,
        get_client_certificates::GetClientCertificates => reports,
        get_deployment::GetDeployment => reports,
        get_deployments::GetDeployments => reports,
        get_documentation_part::GetDocumentationPart => reports,
        get_documentation_parts::GetDocumentationParts => reports,
        get_documentation_version::GetDocumentationVersion => reports,
        get_documentation_versions::GetDocumentationVersions => reports,
        get_domain_name::GetDomainName => reports,
        get_domain_name_access_associations::GetDomainNameAccessAssociations => reports,
        get_domain_names::GetDomainNames => reports,
        get_export::GetExport => reports,
        get_gateway_response::GetGatewayResponse => reports,
        get_gateway_responses::GetGatewayResponses => reports,
        get_integration::GetIntegration => reports,
        get_integration_response::GetIntegrationResponse => reports,
        get_method::GetMethod => reports,
        get_method_response::GetMethodResponse => reports,
        get_model::GetModel => reports,
        get_model_template::GetModelTemplate => reports,
        get_models::GetModels => reports,
        get_request_validator::GetRequestValidator => reports,
        get_request_validators::GetRequestValidators => reports,
        get_resource::GetResource => reports,
        get_resources::GetResources => reports,
        get_rest_api::GetRestApi => reports,
        get_rest_apis::GetRestApis => reports,
        get_sdk::GetSdk => reports,
        get_sdk_type::GetSdkType => reports,
        get_sdk_types::GetSdkTypes => reports,
        get_stage::GetStage => reports,
        get_stages::GetStages => reports,
        get_tags::GetTags => reports,
        get_usage::GetUsage => reports,
        get_usage_plan::GetUsagePlan => reports,
        get_usage_plan_key::GetUsagePlanKey => reports,
        get_usage_plan_keys::GetUsagePlanKeys => reports,
        get_usage_plans::GetUsagePlans => reports,
        get_vpc_link::GetVpcLink => reports,
        get_vpc_links::GetVpcLinks => reports,
        import_api_keys::ImportApiKeys => mutates,
        import_documentation_parts::ImportDocumentationParts => mutates,
        import_rest_api::ImportRestApi => mutates,
        put_gateway_response::PutGatewayResponse => mutates,
        put_integration::PutIntegration => mutates,
        put_integration_response::PutIntegrationResponse => mutates,
        put_method::PutMethod => mutates,
        put_method_response::PutMethodResponse => mutates,
        put_rest_api::PutRestApi => mutates,
        reject_domain_name_access_association::RejectDomainNameAccessAssociation => mutates,
        tag_resource::TagResource => mutates,
        test_invoke_authorizer::TestInvokeAuthorizer => mutates,
        test_invoke_method::TestInvokeMethod => mutates,
        untag_resource::UntagResource => mutates,
        update_account::UpdateAccount => mutates,
        update_api_key::UpdateApiKey => mutates,
        update_authorizer::UpdateAuthorizer => mutates,
        update_base_path_mapping::UpdateBasePathMapping => mutates,
        update_client_certificate::UpdateClientCertificate => mutates,
        update_deployment::UpdateDeployment => mutates,
        update_documentation_part::UpdateDocumentationPart => mutates,
        update_documentation_version::UpdateDocumentationVersion => mutates,
        update_domain_name::UpdateDomainName => mutates,
        update_gateway_response::UpdateGatewayResponse => mutates,
        update_integration::UpdateIntegration => mutates,
        update_integration_response::UpdateIntegrationResponse => mutates,
        update_method::UpdateMethod => mutates,
        update_method_response::UpdateMethodResponse => mutates,
        update_model::UpdateModel => mutates,
        update_request_validator::UpdateRequestValidator => mutates,
        update_resource::UpdateResource => mutates,
        update_rest_api::UpdateRestApi => mutates,
        update_stage::UpdateStage => mutates,
        update_usage::UpdateUsage => mutates,
        update_usage_plan::UpdateUsagePlan => mutates,
        update_vpc_link::UpdateVpcLink => mutates,
    );
    table.finish()
}
