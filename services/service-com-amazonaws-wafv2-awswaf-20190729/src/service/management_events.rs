// SPDX-License-Identifier: CC0-1.0

//! This service's AUDIT leg: every call it serves is a management event of
//! `wafv2.amazonaws.com`, recorded in the account's event history where CloudTrail's
//! `LookupEvents` reads it.
//!
//! Every control-plane API call of an account is a management event — event history holds
//! the management calls of every service whether or not a trail exists — which makes the
//! recording a property of SERVING a call and not of any one operation. So it is not
//! written per handler: the shared wrapper ([`service_common::audited_operation`]) is
//! handed the deserialized input before the handler runs, the handler's own `Result`
//! after, and the rendered response last, and this module is only what THIS service
//! contributes to each record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]);
//! * the Region the call was served in and the account it was served for;
//! * the session a call's temporary credential belongs to, so a call made with a role
//!   session is attributed to that session and to the role that issued it;
//! * which values its records withhold ([`SENSITIVE_MEMBERS`]); and
//! * which operations REPORT state and which CHANGE it — the one fact a record cannot
//!   read off a request, so it is stated per operation where the table is built
//!   (`crate::service`).
//!
//! Every request this service claims for a modelled operation reaches that table, because
//! it is the routing table this service's definition answers with
//! ([`service_common::audited_operation::AuditedDefinition`], nested inside this service's
//! request-id wrapper) — so no such request can be served by a path that records nothing.
//! The DATA plane this service also serves (the published CAPTCHA application integration
//! at the path a web ACL's `ApplicationIntegrationURL` names) names no modelled operation
//! and is answered from `Service::override_routing_error` instead: a browser loading that
//! integration makes no API call of the account, so nothing is recorded in event history
//! for one.
//!
//! The id each record carries as its `requestID` is the id the CALLER was answered under:
//! the shared wrapper names the request on the rendered response and writes that same
//! value, so a client holding a response finds the record of that very call.
//!
//! Two kinds of answer are NOT records, both for the shared wrapper's own reason — event
//! history is the record of the calls an account's APIs actually SERVED:
//!
//! * a call the scaffold refused as not implemented (answered 501), which reached no
//!   handler;
//! * a request refused before any handler ran — a body that does not deserialize, a member
//!   outside a modelled constraint, a precondition one of this service's gates takes ahead
//!   of the request boundary (`crate::service::scope_gate`,
//!   `crate::service::reference_gate`) — which is answered without the typed call a record
//!   is built from ever happening. Such a response still names its request: the layer every
//!   row of the table is served behind reports the id on whatever it answered.

use std::sync::Arc;

use service_common::audited_operation::{AuditedService, AuditedTable};
use service_common::management_events::{ManagementEventLog, RecordedSession, ServedApiCall};
use smithy_server_runtime::{OperationContext, PreDispatchProtocol};

/// The `eventSource` every record of this service carries: the value the model itself
/// states for it (`smithy_query(query="service_info")` reports
/// `awsService.cloudTrailEventSource: wafv2.amazonaws.com`, its endpoint prefix in
/// CloudTrail's `<prefix>.amazonaws.com` form).
pub const EVENT_SOURCE: &str = "wafv2.amazonaws.com";

/// The request members this service's records carry the redaction literal for instead of
/// the value the caller sent: NONE. This model declares no `@sensitive` member at all — no
/// shape or member of it carries the trait — so nothing a request carries is withheld from
/// its record.
///
/// The one value of this service that IS a credential — the API key `CreateAPIKey` mints
/// and `GetDecryptedAPIKey` reads back — is left out for the other reason the shared
/// wrapper leaves a value out: `GetDecryptedAPIKey` REPORTS state, and the record of a
/// reporting call carries no `responseElements`.
pub const SENSITIVE_MEMBERS: &[&str] = &[];

/// The envelope a pre-dispatch failure of one of this service's operations renders in:
/// this service speaks `awsJson1_1` (`smithy_query(query="service_info")` reports the one
/// protocol `awsJson1_1`), whose errors carry the fault shape in the body's `__type` rather
/// than in a header — the same values the generated per-operation shim passes, so a refusal
/// raised ahead of a handler reads exactly as it did before.
pub const JSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: "application/x-amz-json-1.1",
    // The awsJson families convey the error type in the body's `__type`, not in a header.
    errortype_header: false,
};

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail's `LookupEvents` reads — so it is generic over the engine type exactly as the
/// service is.
#[derive(Debug)]
pub struct WafV2Audit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> WafV2Audit<Eng> {
    /// Build the recorder from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The account's log in that engine, or `None` for an engine that carries none.
    fn log(&self) -> Option<::engine::ServiceState<ManagementEventLog>> {
        ::service_common::on_behalf_of_calls::management_event_log(&*self.engine)
    }
}

impl<Eng: Send + Sync + 'static> AuditedService for WafV2Audit<Eng> {
    fn record(
        &self,
        call: ServedApiCall,
        answered_as: &str,
    ) -> Option<::service_common::api_call_events::DeliveredApiCall> {
        let Some(log) = self.log() else {
            // Not silent: an unrecorded call leaves no trace in event history by
            // definition, so it leaves one here instead.
            ::tracing::warn!(
                operation = call.event_name,
                "the engine carries no management-event log: the call was served unrecorded"
            );
            return None;
        };
        // The record, and the event the account's CloudTrail fans out for it while a trail
        // of the Region is logging calls of its kind; publishing it is the wrapper's. The
        // guard is BOUND rather than used as a temporary: a local is released before the
        // handle it borrows, which a temporary at the end of this block would not be.
        let mut recording = log.lock();
        recording.record_delivered(
            call,
            ::std::time::SystemTime::now(),
            answered_as.to_string(),
        )
    }

    fn event_source(&self) -> &'static str {
        EVENT_SOURCE
    }

    fn region(&self, ctx: &OperationContext<'_>) -> String {
        // The Region the call was served in, read off the request the way every handler of
        // this service reads it: a regional web ACL lives in the Region its endpoint
        // serves, so a record belongs to the Region its call was signed for.
        crate::service::requests::request_region(ctx.parts())
    }

    fn account_id(&self) -> String {
        ::engine::emulator_account_id().to_string()
    }

    fn sensitive_members(&self) -> &'static [&'static str] {
        SENSITIVE_MEMBERS
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // The account's own session directory, so a call made with a role session is
        // recorded as that session — and as the role that issued it: the shared store the
        // minting service wrote it to.
        ::service_common::on_behalf_of_calls::session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }

    // `resources` is the shared recorder's default: none. The pairs CloudTrail reports in
    // an event's `Resources` name a resource by ARN, and a record naming a resource nothing
    // resolved would be reported to a lookup by `ResourceName` as fact — a request carries
    // the identifier a caller WROTE, which the record already states in its parameters. So
    // a record of a call to this service carries the call, its parameters and its outcome.
}

/// The empty table this service fills, recording into the shared log and rendering a
/// pre-dispatch failure in this service's own envelope.
///
/// The ROWS are stated where the operations are built (`crate::service`), because each of
/// them is served behind the preconditions WAF takes ahead of the request boundary — the
/// `Scope` the request names and the resource it addresses — and only that wiring can name
/// the members those preconditions are about.
pub fn audited_table<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
) -> AuditedTable<WafV2Audit<Eng>> {
    AuditedTable::new(Arc::new(WafV2Audit::new(Arc::clone(engine))), JSON_ENVELOPE)
}
