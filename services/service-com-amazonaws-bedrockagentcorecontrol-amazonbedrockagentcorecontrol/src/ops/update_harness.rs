// SPDX-License-Identifier: CC0-1.0

//! @op UpdateHarness
//!
//! Publishes the next version of a stored harness: the configuration the request changes
//! becomes version N+1 of the record [`crate::ops::create_harness`] wrote at version 1
//! ([`crate::state::HarnessRecord`]), and the clock owes the harness its `UPDATING` ->
//! `READY` transition. Every later read of the harness ([`crate::ops::get_harness`]) comes
//! from that one record.
//!
//! What an update CHANGES is what the request carries: a member it names replaces the
//! stored one, a member it omits is "retained when not specified" as the model documents,
//! and the three `Updated*` wrappers carry PATCH semantics of their own — the wrapper
//! present with `optionalValue` sets the member, present without it CLEARS the member, and
//! the wrapper absent leaves it alone.
//!
//! HAND-AUTHORED, not generated: the scaffold's op-stub generator declined all four
//! harness operations ("shape missing from model: smithy.api#Unit"), so `UpdateHarness`
//! was not in the service's `operations(..)` allow-list at all — and a route the model
//! binds but the service does not wire is claimed by no service, which the router answers
//! `404 UnknownService` in its own envelope, an error neither this operation nor any AWS
//! model declares. This file puts `PATCH /harnesses/{harnessId}` back on the routing table.
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `UpdateHarness::new(engine)` and drives it through the centralized request walk:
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
//! ---
//!
//! # Modeled contract for `UpdateHarness`
//!
//! From this service's Smithy model
//! (`smithy_query(query="operation",operation="UpdateHarness",model_path="services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json")`).
//!
//! Operation to update a harness. `PATCH /harnesses/{harnessId}`, success status 200.
//!
//! ## Input
//!
//! * `harnessId` (HarnessId, @httpLabel, pattern
//!   ^[a-zA-Z][a-zA-Z0-9_]{0,39}-[a-zA-Z0-9]{10}$) **required** — the harness to update.
//! * `clientToken` (ClientToken, len 33..256, @idempotencyToken)
//! * `executionRoleArn` (RoleArn, len 1..2048) — retained when not specified.
//! * `environment` (HarnessEnvironmentProviderRequest) — retained when not specified.
//! * `environmentArtifact` (UpdatedHarnessEnvironmentArtifact) — PATCH wrapper.
//! * `environmentVariables` (EnvironmentVariablesMap, len 0..50) — replaces all when given.
//! * `authorizerConfiguration` (UpdatedAuthorizerConfiguration) — PATCH wrapper.
//! * `model` (HarnessModelConfiguration), `systemPrompt`, `tools`, `skills`,
//!   `allowedTools`, `truncation`, `hooks` — each replaces the stored value when given.
//! * `memory` (UpdatedHarnessMemoryConfiguration) — PATCH wrapper.
//! * `maxIterations`, `maxTokens`, `timeoutSeconds` (Integer) — retained when not given.
//!
//! ## Output
//!
//! * `harness` (Harness) **required** — the updated harness.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — the request is denied per access permissions.
//! * `ConflictException` (HTTP 409) — the request conflicts with the resource's state.
//! * `InternalServerException` (HTTP 500) — an unexpected error during processing.
//! * `ResourceNotFoundException` (HTTP 404) — a resource the operation references does not
//!   exist.
//! * `ServiceQuotaExceededException` (HTTP 402) — a service quota was exceeded.
//! * `ThrottlingException` (HTTP 429) — the number of requests exceeds the limit.
//! * `ValidationException` (HTTP 400) — the input fails to satisfy the service's
//!   constraints.

#[allow(unused_imports)]
use super::types::*;
// The harness shapes the scaffold's generator declined; see `crate::ops::types_local`.
#[allow(unused_imports)]
use super::types_local::harness_types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json");

/// The operation's MODELED errors.
#[smithy_macros::operation_error("com.amazonaws.bedrockagentcorecontrol#UpdateHarness")]
#[derive(Debug)]
pub enum UpdateHarnessErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ServiceQuotaExceededException(ServiceQuotaExceededException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it. Wrapping
/// the modeled enum is what lets a scaffolded operation answer 501.
pub type UpdateHarnessError = crate::scaffolded::Scaffolded<UpdateHarnessErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel.
impl From<UpdateHarnessErrorModeled> for UpdateHarnessError {
    fn from(modeled: UpdateHarnessErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `UpdateHarness` operation.
pub struct UpdateHarness<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> UpdateHarness<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for UpdateHarness<Eng>
{
    type Input = UpdateHarnessInput;
    type Output = UpdateHarnessOutput;
    type Error = UpdateHarnessError;

    const NAME: &'static str = "UpdateHarness";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types_local::harness_types::UPDATE_HARNESS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types_local::harness_types::UPDATE_HARNESS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let _ = ctx;
        // The hook list this update would replace the stored one with holds one hook per
        // name, for the reason `CreateHarness` states: the name is what a decision is
        // reported under, so an update that repeats one is refused before anything is
        // changed.
        if let Some(repeated) = input
            .hooks
            .as_deref()
            .and_then(crate::state::repeated_harness_hook_name)
        {
            return Err(UpdateHarnessErrorModeled::ValidationException(
                crate::state::harness_hook_name_repeated(repeated),
            )
            .into());
        }
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            UpdateHarnessErrorModeled::InternalServerException(InternalServerException {
                message: Some("the harness store is unavailable".to_string()),
            })
        })?;
        let region = crate::state::request_region(ctx.parts());
        let now = ::std::time::SystemTime::now();

        // A replayed request carrying the same `clientToken` answers with the harness that
        // token already changed, rather than publishing a second version, and the resource
        // the PATH addresses has to be there before this operation judges the body: both
        // are decided under their own guard, which is DROPPED before the cross-service call
        // below — a lock is not held across an await — and both are read again under the
        // guard that WRITES, because nothing promises the harness is still there.
        let replayed = {
            let store = state.lock();
            if let Some(harness_id) =
                store.replayed_harness_result(Self::NAME, input.client_token.as_deref())
            {
                store
                    .harnesses
                    .get(&harness_id)
                    .map(|record| UpdateHarnessOutput {
                        harness: record.harness(now),
                    })
            } else if store.harnesses.contains_key(&input.harness_id) {
                None
            } else {
                return Err(UpdateHarnessErrorModeled::ResourceNotFoundException(
                    crate::state::harness_not_found(&input.harness_id),
                )
                .into());
            }
        };
        if let Some(output) = replayed {
            return Ok(output);
        }

        // The harness this request would reconfigure authenticates its inbound callers
        // against the identity provider its `authorizerConfiguration` names, so that
        // provider's discovery document is resolved before anything is written — the same
        // gate `CreateHarness` applies to the configuration it stores, which opens no socket
        // and makes no outbound connection: the document is asked for over the emulator's own
        // in-process transport, only at an address this emulator itself answers, and bounded
        // by the span one in-process call is given. The member is the PATCH wrapper's own, so
        // a refusal names where the request carried the value.
        if let Some(refusal) = crate::state::unfetchable_in_process_discovery_document(
            ctx,
            crate::state::UPDATED_AUTHORIZER_CONFIGURATION_MEMBER,
            input
                .authorizer_configuration
                .as_ref()
                .and_then(|wrapper| wrapper.optional_value.as_ref()),
        )
        .await
        {
            return Err(UpdateHarnessErrorModeled::ValidationException(refusal).into());
        }

        let mut store = state.lock();

        // A replayed request carrying the same `clientToken` answers with the harness that
        // token already changed, rather than publishing a second version.
        if let Some(harness_id) =
            store.replayed_harness_result(Self::NAME, input.client_token.as_deref())
        {
            if let Some(record) = store.harnesses.get(&harness_id) {
                return Ok(UpdateHarnessOutput {
                    harness: record.harness(now),
                });
            }
        }

        let record = store.harnesses.get(&input.harness_id).ok_or_else(|| {
            UpdateHarnessErrorModeled::ResourceNotFoundException(crate::state::harness_not_found(
                &input.harness_id,
            ))
        })?;

        // The versions one harness keeps are bounded, and so is the version number the
        // wire can carry (`HarnessVersion`, pattern `^([1-9][0-9]{0,4})$`), so repeated
        // updates meet the modelled quota rather than publishing a version no response
        // could report or growing this record forever. Checked before anything is changed,
        // so a refused update leaves the harness — and the memory it manages — exactly as
        // it was.
        if record.versions.len() >= crate::state::MAX_VERSIONS_PER_HARNESS
            || record.version >= crate::state::MAX_HARNESS_VERSION
        {
            return Err(UpdateHarnessErrorModeled::ServiceQuotaExceededException(
                ServiceQuotaExceededException {
                    message: Some(crate::state::harness_version_quota_met(&input.harness_id)),
                },
            )
            .into());
        }
        // The identity the memory this harness manages is named and owned by, read off the
        // record before it is borrowed for mutation.
        let harness_arn = record.harness_arn.clone();
        let harness_name = record.harness_name.clone();
        let managed_memory_id = record.managed_memory_id.clone();

        // The `memory` wrapper, resolved against the memory the harness MANAGES: a managed
        // configuration is backed by a memory resource of this account, so one the update
        // asks for either reconfigures the memory the harness already manages or, for a
        // harness that managed none, creates it — the ARN the harness reports is always
        // one `GetMemory` resolves.
        let mut created_memory_id: Option<String> = None;
        let mut released_managed_memory = false;
        let mut memory_store_full = false;
        let memory_change = input.memory.map(|wrapper| {
            let requested = wrapper
                .optional_value
                .as_ref()
                .and_then(crate::state::requested_managed_memory)
                .cloned();
            let Some(requested) = requested else {
                // The update points the harness at another memory, or at none at all: a
                // memory it managed is DISASSOCIATED — left in the account, managed by
                // nothing — rather than left claiming a harness that no longer reports it.
                if let Some(memory_id) = managed_memory_id.as_deref() {
                    store.release_harness_managed_memory(memory_id, Some(false), now);
                    released_managed_memory = true;
                }
                return wrapper.optional_value;
            };
            let reconciled = managed_memory_id.as_deref().and_then(|memory_id| {
                store.reconcile_harness_managed_memory(memory_id, &requested, now)
            });
            let managed = match reconciled {
                Some(managed) => managed,
                None => {
                    // The memory store this would grow is bounded, so a caller looping on
                    // update meets the modelled quota instead of this process's memory limit.
                    match store.create_harness_managed_memory(
                        &region,
                        &harness_arn,
                        &harness_name,
                        &requested,
                        now,
                    ) {
                        Some((memory_id, managed)) => {
                            created_memory_id = Some(memory_id);
                            managed
                        }
                        None => {
                            memory_store_full = true;
                            return None;
                        }
                    }
                }
            };
            Some(HarnessMemoryConfiguration::managedMemoryConfiguration(
                managed,
            ))
        });
        if memory_store_full {
            // Nothing of the harness has changed yet, so the refused update leaves it — and
            // the memory it manages — exactly as they were.
            return Err(UpdateHarnessErrorModeled::ServiceQuotaExceededException(
                ServiceQuotaExceededException {
                    message: Some(crate::state::memory_quota_met()),
                },
            )
            .into());
        }

        // The record cannot have gone: this call still holds the one store lock it was
        // resolved under.
        let record = store.harnesses.get_mut(&input.harness_id).ok_or_else(|| {
            UpdateHarnessErrorModeled::ResourceNotFoundException(crate::state::harness_not_found(
                &input.harness_id,
            ))
        })?;

        // Each member the request names replaces the stored one; each member it omits is
        // "retained when not specified". The three `Updated*` wrappers carry their own PATCH
        // semantics, which `crate::state` states once for every operation that takes one.
        if let Some(execution_role_arn) = input.execution_role_arn {
            record.execution_role_arn = execution_role_arn;
        }
        if let Some(environment) = input.environment {
            record.environment = crate::state::harness_runtime_environment(
                &region,
                &record.harness_id,
                &record.harness_name,
                Some(environment),
            );
        }
        if let Some(environment_variables) = input.environment_variables {
            record.environment_variables = crate::state::sorted_map(Some(environment_variables));
        }
        if let Some(model) = input.model {
            // The same completion the create applies: a Bedrock model configured without
            // an `apiFormat` is stored with the format the service calls it through, so an
            // update cannot leave a harness reporting less than a create does.
            record.model = crate::state::effective_model_configuration(Some(model));
        }
        if let Some(system_prompt) = input.system_prompt {
            record.system_prompt = system_prompt;
        }
        if let Some(tools) = input.tools {
            record.tools = tools;
        }
        if let Some(skills) = input.skills {
            record.skills = skills;
        }
        if let Some(allowed_tools) = input.allowed_tools {
            record.allowed_tools = allowed_tools;
        }
        if let Some(truncation) = input.truncation {
            record.truncation = crate::state::effective_truncation_configuration(Some(truncation));
        }
        if let Some(hooks) = input.hooks {
            record.hooks = hooks;
        }
        if let Some(max_iterations) = input.max_iterations {
            record.max_iterations = Some(max_iterations);
        }
        if let Some(max_tokens) = input.max_tokens {
            record.max_tokens = Some(max_tokens);
        }
        if let Some(timeout_seconds) = input.timeout_seconds {
            record.timeout_seconds = Some(timeout_seconds);
        }
        // The wrapper present SETS or CLEARS the member; absent, it leaves it unchanged.
        if let Some(wrapper) = input.environment_artifact {
            record.environment_artifact = wrapper.optional_value;
        }
        if let Some(wrapper) = input.authorizer_configuration {
            record.authorizer_configuration = wrapper.optional_value;
        }
        if let Some(memory) = memory_change {
            record.memory = memory;
        }
        // The memory this update disassociated is managed by the harness no longer, so the
        // harness stops pointing at it: its own delete has nothing of its own to release.
        if released_managed_memory {
            record.managed_memory_id = None;
        }
        if let Some(memory_id) = created_memory_id.clone() {
            record.managed_memory_id = Some(memory_id);
        }

        // The change is ACCEPTED here and the harness publishes its next version; reaching
        // `READY` again is owed by the clock, not by this call, so a caller polling the
        // harness sees `UPDATING` and then `READY`.
        record.version = record.version.saturating_add(1);
        record.updated_at = now;
        record.transient_status = crate::state::STATUS_UPDATING.to_string();
        record.settled_status = crate::state::STATUS_READY.to_string();
        record.settles_at = now + crate::state::HARNESS_SETTLE_DELAY;
        // The configuration this update stored is PUBLISHED as the harness's next
        // version, so the version it supersedes stays readable at its own number and
        // every endpoint pinned to that number keeps serving it.
        record.publish_version();
        let output = UpdateHarnessOutput {
            harness: record.harness(now),
        };

        store.remember_harness_client_token(Self::NAME, input.client_token, &input.harness_id);
        // A memory container this call created now exists, so the AgentCore DATA plane can
        // resolve it. Taken AFTER this service's own store, the one lock order every reader
        // of the inventory keeps.
        drop(store);
        if let Some(memory_id) = created_memory_id {
            if let Some(inventory) = crate::state::resource_inventory(&*self.engine) {
                inventory.lock().register_memory(&memory_id);
            }
        }

        Ok(output)
    }
}
