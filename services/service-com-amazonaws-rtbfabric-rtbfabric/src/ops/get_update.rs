// SPDX-License-Identifier: CC0-1.0

//! @op GetUpdate
//!
//! Reports ONE change a gateway has accepted, read back out of the ledger each
//! accepting call records it in (`crate::state`) and addressed by the `updateId`
//! that call answered with — the same records the sibling `ListUpdates` pages
//! through.
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `GetUpdate::new(engine)` and drives it through the centralized request walk:
//! deserialize → validate → `handle` → serialize. You write ONLY the `handle` body.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request — so
//! engine access is guaranteed by the time any request runs. Reach the store through
//! [`crate::state::service_state`] and read and write it through the guard it hands back:
//!
//! ```ignore
//!     let state = crate::state::service_state(&*self.engine)
//!         .ok_or(/* a modelled server error */)?;
//!     state.lock().your_field = /* ... */;
//! ```
//!
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata only —
//! headers, URI, method, and anything middleware placed in `ctx.parts().extensions`.
//! The engine is NOT reached through `ctx`.
//!
//! HAND-AUTHORED, not scaffolded: the op-stub generator declined to emit a stub
//! for this operation because the modelled `UpdateTarget` union carries a member
//! whose target is `smithy.api#Unit`, a shape the model does not declare and the
//! generator's union codegen cannot type. This file and
//! `super::types::get_update_types` are written out in the shape the generator
//! renders for a sibling, so a model change has to be carried forward by hand.
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `GetUpdate`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-rtbfabric-rtbfabric/smithy-model/com-amazonaws-rtbfabric-rtbfabric.json")
//! ```
//!
//! Returns ResourceNotFoundException for an updateId past the 90-day retention window,
//! indistinguishable in the response from an id that never existed.
//!
//! ## Input
//!
//! * `gatewayId` (GatewayId, len 8..32, pattern ^rtb-gw-[a-z0-9-]{1,25}$) **required** — The
//!   unique identifier of the gateway.
//! * `updateId` (UpdateId, len 8..64, pattern ^update-[a-z0-9]{1,57}$) **required** — The
//!   unique identifier of the update.
//!
//! ## Output
//!
//! * `update` (Update) **required** — The update.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — The request could not be completed because you do
//!   not have sufficient access to perform this action.
//! * `InternalServerException` (HTTP 500) — The request could not be completed because of an
//!   internal server error. Try your call again.
//! * `ResourceNotFoundException` (HTTP 404) — The request could not be completed because the
//!   resource does not exist.
//! * `ThrottlingException` (HTTP 429) — The request was denied due to request throttling.
//! * `ValidationException` (HTTP 400) — The request could not be completed because it fails
//!   satisfy the constraints specified by the service.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `GetUpdateError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-rtbfabric-rtbfabric.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `GetUpdateError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.rtbfabric#GetUpdate")]
#[derive(Debug)]
pub enum GetUpdateErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::get_update::GetUpdateError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type GetUpdateError = crate::scaffolded::Scaffolded<GetUpdateErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<GetUpdateErrorModeled> for GetUpdateError {
    fn from(modeled: GetUpdateErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `GetUpdate` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct GetUpdate<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> GetUpdate<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for GetUpdate<Eng>
{
    type Input = GetUpdateInput;
    type Output = GetUpdateOutput;
    type Error = GetUpdateError;

    const NAME: &'static str = "GetUpdate";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_UPDATE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::GET_UPDATE_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let _ = ctx;
        let now = ::std::time::SystemTime::now();

        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            GetUpdateErrorModeled::InternalServerException(InternalServerException {
                message: "the rtbfabric emulator has no state store for this request".to_string(),
            })
        })?;
        let mut store = state.lock();
        // Reporting only: the sole write is the commit the clock had already made
        // due at this instant, owed whether or not anybody read.
        store.settle_all(now);

        // The record is addressed through its gateway, exactly as the listing is.
        // An update id this service never minted, one whose record the ledger has
        // let go of, and one minted on another gateway are the SAME not-found —
        // which is what this operation documents for an id past the service's
        // retention window: indistinguishable in the response from an id that
        // never existed. A gateway this service never stored takes that answer
        // too, since it has no ledger to hold the record.
        let Some(update) = store.find_update(&input.gateway_id, &input.update_id) else {
            return Err(GetUpdateErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: crate::state::RESOURCE_NOT_FOUND_MESSAGE.to_string(),
                },
            )
            .into());
        };

        Ok(GetUpdateOutput {
            update: reported(update),
        })
    }
}

/// One ledger record as this operation reports it.
///
/// Every member is read back out of the record, so what this read reports, what
/// the listing summarises and what the accepting call answered are one update
/// rather than three renderings of it.
fn reported(update: &crate::state::Update) -> Update {
    Update {
        update_id: update.update_id.clone(),
        r#type: update.update_type.clone(),
        status: update.status.clone(),
        target: targeted(update),
        created_at: crate::state::timestamp(update.created_at),
        // The causes of a failure are reported only for an update that has
        // failed, and a change this emulator accepts reaches no failed status:
        // the clock owes it its commit, so there is no cause of a failure to
        // report.
        error_details: None,
    }
}

/// Which resource the change was accepted ON, as the modelled `UpdateTarget`.
///
/// Read off the resource the record names rather than off the kind of change,
/// because that is what the record holds: a rule is addressed THROUGH its link,
/// so a record naming a rule names its link too, and a record naming neither is a
/// change to the gateway the ledger belongs to.
fn targeted(update: &crate::state::Update) -> UpdateTarget {
    match (update.link_id.as_deref(), update.rule_id.as_deref()) {
        (Some(link_id), Some(rule_id)) => UpdateTarget::routingRule(RoutingRuleTarget {
            link_id: link_id.to_string(),
            rule_id: rule_id.to_string(),
        }),
        (Some(link_id), None) => UpdateTarget::link(LinkTarget {
            link_id: link_id.to_string(),
        }),
        (None, _) => UpdateTarget::gateway,
    }
}
