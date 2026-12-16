// SPDX-License-Identifier: CC0-1.0

//! @op UpdateAutomatedReasoningPolicyAnnotations
//!
//! REPLACES the ANNOTATION SET of a stored Automated Reasoning policy build workflow in
//! [`crate::state`]: the corrections to the policy's rules, variables and types the workflow
//! carries become exactly the ones this request submits, so the set
//! `GetAutomatedReasoningPolicyAnnotations` reports afterwards is the set this call wrote,
//! and the hash both operations report is the hash of that set
//! ([`crate::state::annotation_set_hash`]).
//!
//! The write is held against `lastUpdatedAnnotationSetHash`, the optimistic-concurrency
//! token that member documents: the set is replaced only while that hash is the hash of the
//! set the workflow currently holds, so an update issued against a set that has moved on
//! since the caller read it is refused with `ConflictException`
//! ([`crate::state::AUTOMATED_REASONING_POLICY_ANNOTATION_SET_HASH_CONFLICT`]) instead of
//! overwriting the other writer's corrections.
//!
//! The set is addressed by the PAIR, exactly as a read of it is: an ARN naming no policy of
//! this account, and an id no start minted under that policy, are both refused with
//! `ResourceNotFoundException`, each in the sentence this service answers that miss with.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `UpdateAutomatedReasoningPolicyAnnotations`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json")
//! ```
//!
//! Updates the annotations for an Automated Reasoning policy build workflow. This allows
//! you to modify extracted rules, variables, and types before finalizing the policy.
//!
//! ## Input
//!
//! * `annotations` (AutomatedReasoningPolicyAnnotationList, len 0..10) **required** — The
//!   updated annotations containing modified rules, variables, and types for the policy.
//! * `buildWorkflowId` (AutomatedReasoningPolicyBuildWorkflowId, len ..36, pattern
//!   ^[a-f0-9]{8}-?[a-f0-9]{4}-?4[a-f0-9]{3}-?[89ab][a-f0-9]{3}-?[a-f0-9]{12}$) **required**
//!   — The unique identifier of the build workflow whose annotations you want to update.
//! * `lastUpdatedAnnotationSetHash` (AutomatedReasoningPolicyHash, len 128..128, pattern
//!   ^[0-9a-z]{128}$) **required** — The hash value of the annotation set that you're
//!   updating. This is used for optimistic concurrency control to prevent conflicting
//!   updates.
//! * `policyArn` (AutomatedReasoningPolicyArn, len 1..2048, pattern
//!   ^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?$)
//!   **required** — The Amazon Resource Name (ARN) of the Automated Reasoning policy whose
//!   annotations you want to update.
//!
//! ## Output
//!
//! * `annotationSetHash` (AutomatedReasoningPolicyHash, len 128..128, pattern
//!   ^[0-9a-z]{128}$) **required** — The new hash value representing the updated state of the
//!   annotations.
//! * `buildWorkflowId` (AutomatedReasoningPolicyBuildWorkflowId, len ..36, pattern
//!   ^[a-f0-9]{8}-?[a-f0-9]{4}-?4[a-f0-9]{3}-?[89ab][a-f0-9]{3}-?[a-f0-9]{12}$) **required**
//!   — The unique identifier of the build workflow.
//! * `policyArn` (AutomatedReasoningPolicyArn, len 1..2048, pattern
//!   ^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?$)
//!   **required** — The Amazon Resource Name (ARN) of the Automated Reasoning policy.
//! * `updatedAt` (Timestamp) **required** — The timestamp when the annotations were updated.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — The request is denied because of missing access
//!   permissions.
//! * `ConflictException` (HTTP 400) — Error occurred because of a conflict while performing
//!   an operation.
//! * `InternalServerException` (HTTP 500) — An internal server error occurred. Retry your
//!   request.
//! * `ResourceNotFoundException` (HTTP 404) — The specified resource Amazon Resource Name
//!   (ARN) was not found. Check the Amazon Resource Name (ARN) and try your request again.
//! * `ThrottlingException` (HTTP 429) — The number of requests exceeds the limit. Resubmit
//!   your request later.
//! * `ValidationException` (HTTP 400) — Input validation failed. Check your request
//!   parameters and retry the request.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `UpdateAutomatedReasoningPolicyAnnotationsError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `UpdateAutomatedReasoningPolicyAnnotationsError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.bedrock#UpdateAutomatedReasoningPolicyAnnotations")]
#[derive(Debug)]
pub enum UpdateAutomatedReasoningPolicyAnnotationsErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::update_automated_reasoning_policy_annotations::UpdateAutomatedReasoningPolicyAnnotationsError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type UpdateAutomatedReasoningPolicyAnnotationsError = crate::scaffolded::Scaffolded<UpdateAutomatedReasoningPolicyAnnotationsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<UpdateAutomatedReasoningPolicyAnnotationsErrorModeled> for UpdateAutomatedReasoningPolicyAnnotationsError {
    fn from(modeled: UpdateAutomatedReasoningPolicyAnnotationsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `UpdateAutomatedReasoningPolicyAnnotations` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct UpdateAutomatedReasoningPolicyAnnotations<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> UpdateAutomatedReasoningPolicyAnnotations<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for UpdateAutomatedReasoningPolicyAnnotations<Eng>
{
    type Input = UpdateAutomatedReasoningPolicyAnnotationsInput;
    type Output = UpdateAutomatedReasoningPolicyAnnotationsOutput;
    type Error = UpdateAutomatedReasoningPolicyAnnotationsError;

    const NAME: &'static str = "UpdateAutomatedReasoningPolicyAnnotations";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::UPDATE_AUTOMATED_REASONING_POLICY_ANNOTATIONS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::UPDATE_AUTOMATED_REASONING_POLICY_ANNOTATIONS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let _ = ctx;
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(
                UpdateAutomatedReasoningPolicyAnnotationsErrorModeled::InternalServerException(
                    InternalServerException {
                        message: Some(
                            "automated reasoning policy state is not available on this engine"
                                .to_string(),
                        ),
                    },
                )
                .into(),
            );
        };
        let now = ::std::time::SystemTime::now();
        let mut store = state.lock();

        // The policy ARN is matched as the caller spelled it, exactly as a read of this
        // annotation set matches it, and the workflow is then looked up under that policy —
        // so an id minted under another policy names no set to write here.
        if store
            .automated_reasoning_policy(&input.policy_arn)
            .is_none()
        {
            return Err(not_found(crate::state::AUTOMATED_REASONING_POLICY_NOT_FOUND));
        }
        let Some(workflow) = store.automated_reasoning_policy_build_workflow(
            &input.policy_arn,
            &input.build_workflow_id,
            now,
        ) else {
            return Err(not_found(crate::state::build_workflow_not_found_message()));
        };

        // The concurrency token is the hash of the set the workflow holds NOW — derived from
        // that set rather than held beside it, so the hash this write is tested against is
        // exactly the one the read this update was based on handed the caller.
        if input.last_updated_annotation_set_hash
            != crate::state::annotation_set_hash(&workflow.annotations)
        {
            return Err(
                UpdateAutomatedReasoningPolicyAnnotationsErrorModeled::ConflictException(
                    ConflictException {
                        message: Some(
                            crate::state::AUTOMATED_REASONING_POLICY_ANNOTATION_SET_HASH_CONFLICT
                                .to_string(),
                        ),
                    },
                )
                .into(),
            );
        }

        // The set is REPLACED, not merged: the request carries the whole annotation list
        // (`@length(min: 0, max: 10)`), so the corrections the workflow carries afterwards
        // are exactly the ones submitted, and the empty list clears the set. The instant of
        // the write moves with it, and so does the token the next write is held against,
        // which is what makes this request's own hash stale for a second writer.
        workflow.annotations = input.annotations;
        workflow.annotations_updated_at = now;

        // Answered out of the STORED record, so what the caller is told is exactly what a
        // later `GetAutomatedReasoningPolicyAnnotations` of this pair will find.
        Ok(UpdateAutomatedReasoningPolicyAnnotationsOutput {
            policy_arn: workflow.policy_arn.clone(),
            build_workflow_id: workflow.id.clone(),
            annotation_set_hash: crate::state::annotation_set_hash(&workflow.annotations),
            updated_at: crate::state::date_time(workflow.annotations_updated_at),
        })
    }
}

/// The modelled 404 this operation answers for a policy or a build workflow this account
/// holds none of — the annotation set is addressed by the PAIR, so either half missing is
/// "the resource was not found". The wording is the service's own for each resource
/// ([`crate::state::AUTOMATED_REASONING_POLICY_NOT_FOUND`],
/// [`crate::state::build_workflow_not_found_message`]), so a request addressing one is
/// refused with the same sentence whichever operation addressed it.
fn not_found(message: &str) -> UpdateAutomatedReasoningPolicyAnnotationsError {
    UpdateAutomatedReasoningPolicyAnnotationsErrorModeled::ResourceNotFoundException(
        ResourceNotFoundException {
            message: Some(message.to_string()),
        },
    )
    .into()
}
