// SPDX-License-Identifier: CC0-1.0

//! Restoring an application STACK's template: the CHANGE SET a restore of a `CloudFormation`
//! recovery point creates.
//!
//! # The rule this module implements
//!
//! A restore re-creates what the recovery point holds in the service that OWNS it, and what a
//! `CloudFormation` recovery point holds is the stack's TEMPLATE, captured with the parameter
//! values the stack carried ([`super::composite_backup`]). CloudFormation takes a template back
//! as a CHANGE SET — the proposal of that template against a stack, which a client reviews and
//! then executes — so the restore of a template point is that service's own `CreateChangeSet`,
//! carrying the captured template and the parameters the restore metadata hands back, and what
//! the restore reports created is the change set that service answered with. Nothing is
//! composed here: a change set this emulator could not create is a restore that created
//! nothing.
//!
//! The stack the change set is proposed against, and the name the change set carries, are the
//! RESTORE's own rather than the recovery point's — neither is a property of the backed-up
//! template — which is why a start whose metadata names neither is refused before anything is
//! stored ([`super::rejected_restore_metadata`]).

use smithy_server_runtime::EmbeddedEmulator;

/// The `Metadata` keys a restore of a `CloudFormation` recovery point reads: the stack the
/// captured template is proposed against and the name of the change set that proposal is
/// recorded as, both REQUIRED ([`super::rejected_restore_metadata`]), and the description the
/// change set carries, which is optional as `CreateChangeSet$Description` is.
///
/// SOURCE: the per-resource metadata AWS publishes for a restore (AWS Backup, *Metadata for
/// CloudFormation*, which the model's doc for `StartRestoreJob$Metadata` links), whose names
/// are the members of `CreateChangeSet` they travel to. Matched case-insensitively, like every
/// other restore-metadata key ([`super::metadata_value`]).
pub const METADATA_CHANGE_SET_NAME: &str = "ChangeSetName";
pub const METADATA_STACK_NAME: &str = "StackName";
pub const METADATA_CHANGE_SET_DESCRIPTION: &str = "ChangeSetDescription";

/// Propose the captured template as a change set on the stack the restore metadata names, and
/// answer what that came to.
///
/// Called with NO state lock held, like every other restore arm: the calls below are awaits.
pub async fn restore_stack_template(
    callback: &EmbeddedEmulator,
    restore: &super::RestoreRequest<'_>,
) -> super::RestoreOutcome {
    let (Some(stack_name), Some(change_set_name)) = (
        super::metadata_value(restore.metadata, METADATA_STACK_NAME),
        super::metadata_value(restore.metadata, METADATA_CHANGE_SET_NAME),
    ) else {
        // A start whose metadata names neither is refused when it is made
        // ([`super::rejected_restore_metadata`]), so no stored job reaches here without
        // both; a restore that has no target still creates nothing rather than choosing a
        // stack or a name of its own.
        return super::RestoreOutcome::Failed(format!(
            "the restore metadata names no {METADATA_STACK_NAME} and {METADATA_CHANGE_SET_NAME}, \
             so there is no change set to create"
        ));
    };
    let Some(template_body) = restore.contents.cloudformation_template.as_deref() else {
        return super::RestoreOutcome::Failed(
            "the recovery point holds no stack template, so there is nothing to propose"
                .to_string(),
        );
    };

    let client = cloudformation_client(callback, restore.region);
    // Which KIND of change set this is, as the stack it proposes against decides: "to create a
    // change set for a new stack, specify CREATE. To create a change set for an existing
    // stack, specify UPDATE" (the model's doc for `CreateChangeSet$ChangeSetType`). The
    // question is put to CloudFormation itself — the only component that knows whether it
    // holds the stack — and a stack it does not report is one this proposal would create.
    let holds_stack = client
        .describe_stacks()
        .stack_name(stack_name)
        .send()
        .await
        .is_ok_and(|answer| !answer.stacks().is_empty());
    let change_set_type = match holds_stack {
        true => ::aws_sdk_cloudformation::types::ChangeSetType::Update,
        false => ::aws_sdk_cloudformation::types::ChangeSetType::Create,
    };
    let mut proposal = client
        .create_change_set()
        .stack_name(stack_name)
        .change_set_name(change_set_name)
        .template_body(template_body)
        .change_set_type(change_set_type);
    if let Some(description) =
        super::metadata_value(restore.metadata, METADATA_CHANGE_SET_DESCRIPTION)
    {
        proposal = proposal.description(description);
    }
    // The parameter values the restore metadata hands back, which the backup captured from the
    // stack ([`super::METADATA_STACK_PARAMETERS`]): the change set proposes the template WITH
    // the values the stack was deployed with, so a client that hands the metadata back
    // unchanged proposes the stack as it was. A client that edited them proposes those.
    for (key, value) in captured_parameters(restore.metadata) {
        proposal = proposal.parameters(
            ::aws_sdk_cloudformation::types::Parameter::builder()
                .parameter_key(key)
                .parameter_value(value)
                .build(),
        );
    }
    let answered = match proposal.send().await {
        Ok(answered) => answered,
        Err(error) => {
            return super::RestoreOutcome::Failed(format!(
                "the change set the restore proposes could not be created: {}",
                ::aws_smithy_types::error::display::DisplayErrorContext(&error)
            ))
        }
    };
    // The identity reported is the one CloudFormation answered with, so what this restore says
    // it created is a change set that service holds.
    match answered.id {
        Some(id) => super::RestoreOutcome::Created(id),
        None => super::RestoreOutcome::Failed(
            "the change set was created but its own service reported no identity for it"
                .to_string(),
        ),
    }
}

/// The parameter values the restore metadata carries under
/// [`super::METADATA_STACK_PARAMETERS`], as `(ParameterKey, ParameterValue)` pairs.
///
/// The document the capture wrote is a JSON object keyed by parameter key
/// ([`super::composite_backup`]), and a client hands it back as it received it — or with the
/// values it wants proposed. Anything that is not such a document carries no parameters at all,
/// which is what a stack with none is: the change set then proposes the template's own
/// defaults, rather than a parameter set read out of malformed text.
fn captured_parameters(
    metadata: &::std::collections::BTreeMap<String, String>,
) -> Vec<(String, String)> {
    let Some(document) = super::metadata_value(metadata, super::METADATA_STACK_PARAMETERS) else {
        return Vec::new();
    };
    let Ok(::serde_json::Value::Object(parameters)) =
        ::serde_json::from_str::<::serde_json::Value>(document)
    else {
        return Vec::new();
    };
    parameters
        .into_iter()
        .filter_map(|(key, value)| match value {
            ::serde_json::Value::String(value) => Some((key, value)),
            // A value that is not text is no `ParameterValue`: that member is a string, so
            // anything else is not a value this proposal can carry.
            _ => None,
        })
        .collect()
}

/// The CloudFormation client a template restore is performed through.
///
/// Configured exactly as this service's other in-process clients are
/// ([`super::dynamodb_client`]): the callback routes IN PROCESS to this emulator's own inbound
/// listener, so the endpoint URL is addressing for that transport rather than a host anything
/// connects to; `region` is the Region the restore runs in; and the credentials are the
/// callback's, which sign this hop and never appear in a response.
fn cloudformation_client(
    callback: &EmbeddedEmulator,
    region: &str,
) -> ::aws_sdk_cloudformation::Client {
    let config = ::aws_sdk_cloudformation::Config::builder()
        .behavior_version(::aws_sdk_cloudformation::config::BehaviorVersion::latest())
        .region(::aws_sdk_cloudformation::config::Region::new(
            region.to_string(),
        ))
        .endpoint_url(format!("https://cloudformation.{region}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_cloudformation::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_cloudformation::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_cloudformation::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_cloudformation::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_cloudformation::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever the backup's capture wrote, a restore reads the same pairs back out of it: the
    /// document is what a client hands back to the change set the restore proposes, so the two
    /// sides of one contract cannot drift apart.
    ///
    /// The rows span what the rule generalises over: how many parameters the stack carried, and
    /// values that are not plain words (empty, spaced, carrying the characters JSON escapes).
    #[test]
    fn a_restore_reads_back_the_parameters_the_capture_wrote() {
        for (case, parameters) in [
            ("a stack with no parameters", &[][..]),
            ("one parameter", &[("Flavour", "vanilla")][..]),
            (
                "several, one empty, one spaced and one escaped",
                &[
                    ("Empty", ""),
                    ("Quoted", "a \"b\" \\ c"),
                    ("Size", "extra large"),
                ][..],
            ),
        ] {
            let written: Vec<(String, String)> = parameters
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect();
            let mut metadata = ::std::collections::BTreeMap::new();
            metadata.insert(
                super::super::METADATA_STACK_PARAMETERS.to_string(),
                super::super::stack_parameters_document(&written),
            );
            let read = captured_parameters(&metadata);
            assert_eq!(
                read, written,
                "case {case:?}: expected the pairs the capture wrote, got {read:?}"
            );
        }
    }

    /// Metadata that carries no parameter document, and one carrying something that is not a
    /// parameter object, propose NO parameters: the change set then carries the template's own
    /// defaults rather than a set read out of text that states none.
    #[test]
    fn text_that_states_no_parameters_proposes_none() {
        for (case, document) in [
            ("no document at all", None),
            ("an empty document", Some("")),
            ("a document that is not JSON", Some("not a document")),
            ("a JSON array", Some("[\"Flavour\"]")),
            ("a value that is not text", Some("{\"Flavour\":7}")),
        ] {
            let mut metadata = ::std::collections::BTreeMap::new();
            if let Some(document) = document {
                metadata.insert(
                    super::super::METADATA_STACK_PARAMETERS.to_string(),
                    document.to_string(),
                );
            }
            let read = captured_parameters(&metadata);
            assert!(
                read.is_empty(),
                "case {case:?}: expected no parameters, got {read:?}"
            );
        }
    }
}
