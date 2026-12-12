// SPDX-License-Identifier: CC0-1.0

//! The build environment's variables that name a SYSTEMS MANAGER PARAMETER: what a
//! `PARAMETER_STORE` environment variable is worth inside the build.
//!
//! # The rule this module implements
//!
//! `EnvironmentVariable$type` `PARAMETER_STORE` is "an environment variable stored in Systems
//! Manager Parameter Store. For environment variables of this type, specify the name of the
//! parameter as the `value` of the EnvironmentVariable. The parameter value will be substituted
//! for the name at runtime" — so the build's shell sees the parameter's VALUE under that
//! variable's name, never the name the value was referenced by.
//!
//! The substitution is made for the build, not by it, exactly as the Secrets Manager half of
//! the same environment is made ([`super::build_secrets`]): it happens as the build environment
//! is provisioned, before the first command of any phase runs, and the read is made AS the
//! project's service role (`Project$serviceRole` is "the ARN of the IAM role that enables
//! CodeBuild to interact with dependent Amazon Web Services services on behalf of the Amazon
//! Web Services account"). A build whose role may not read the parameter is a build whose
//! environment cannot be provisioned: it FAILS in that phase, reports what the owning service
//! answered, and runs no command.
//!
//! Every verdict the retrieval turns on is the OWNING service's: whether the role may read the
//! parameter, whether this endpoint holds a value to read, and whether the key a `SecureString`
//! is sealed under would open it for that role are answered by Systems Manager's own gate over
//! its own store
//! ([`::service_com_amazonaws_ssm_amazonssm::state::parameter_retrieval`]), and the VALUE by
//! that service's own `GetParameter` over the emulator's in-process transport. So what the build
//! sees is what a client reads back from the service that holds it, and nothing is fetched for a
//! reference that service would refuse.
//!
//! The reference is resolved at the endpoint the build's own Region names — a parameter is
//! reached through the endpoint it is asked for, so a reference written as an ARN of another
//! Region or another account names nothing the build can read, which is the owning service's own
//! rule for every name it resolves.
//!
//! The read is made WITH DECRYPTION, because what the build's shell is given is the parameter's
//! value rather than its ciphertext.
//!
//! The reference stays the reference: nothing resolved here is written into this service's store,
//! so `BatchGetProjects` and `BatchGetBuilds` keep reporting the typed reference the caller gave,
//! and no value reaches a response or a log.
//!
//! LOCK ORDER: the gate below takes the Systems Manager store's lock (which takes IAM's and
//! KMS's) and the read is a call to another service, so this is called with NO guard of this
//! service's store held — the contract [`super::build_run`] already keeps for every step of a
//! build's run, and the one [`super::build_secrets::resolve_environment`] reaches this under.

use ::service_com_amazonaws_ssm_amazonssm::state::parameter_retrieval;
use ::smithy_server_runtime::EmbeddedEmulator;

/// The `EnvironmentVariableType` whose value names a parameter of Systems Manager Parameter
/// Store.
pub const PARAMETER_STORE_VARIABLE_TYPE: &str = "PARAMETER_STORE";

/// The error class an unauthorized retrieval is refused with, which is the AWS common
/// `AccessDeniedException` — what Systems Manager answers a read no policy in force permits,
/// and what KMS answers a decrypt its key does not permit.
const ACCESS_DENIED_CLASS: &str = "AccessDeniedException";

/// The error class Systems Manager answers a read of a name it holds no parameter for with
/// (`ParameterNotFound`, its own model).
const PARAMETER_NOT_FOUND_CLASS: &str = "ParameterNotFound";

/// The VALUE the variable `name` holds inside the build, read from the parameter `reference`
/// names in `region` as the project's service role.
///
/// `role_arn` is that role and `session_arn` the session CodeBuild assumed it in
/// ([`super::build_secrets::role_session_arn`]); a build that names no service role states no
/// principal for a policy to be read against, and the retrieval is then decided on what the
/// endpoint holds and on the key's state alone.
///
/// `Err` carries the sentence the phase that provisions the build environment reports instead of
/// running the build ([`super::build_secrets::resolve_environment`] wraps it into that phase's
/// context). The value is never logged, and nothing of it is kept in this service's store.
///
/// Called with no guard of this service's store held (see the module docs).
pub async fn resolved_parameter<Eng: Send + Sync + 'static>(
    callback: &EmbeddedEmulator,
    engine: &Eng,
    region: &str,
    role_arn: Option<&str>,
    session_arn: Option<&str>,
    name: &str,
    reference: &str,
) -> Result<String, String> {
    if reference.is_empty() {
        return Err(no_parameter_named_message(name));
    }
    let principal = role_arn.map(|role_arn| parameter_retrieval::RetrievalPrincipal {
        role_arn,
        session_arn,
    });
    // WHETHER the role may read it, whether there is a value to read, and whether the key it is
    // sealed under would open it are the owning service's answers.
    parameter_retrieval::serve_parameter_retrieval(engine, region, reference, principal)
        .map_err(|refusal| refusal_message(&refusal))?;
    retrieved_value(callback, region, reference).await
}

/// What the provisioning phase reports for a retrieval the owning service did not serve: that
/// service's own answer, as the error class and the sentence it refuses with — so the withheld
/// action (`ssm:GetParameters`) and the resource it was withheld on are named exactly as Systems
/// Manager names them, and a decrypt the key refused exactly as KMS names it.
///
/// A name that endpoint produces no value for is the class its own `GetParameter` refuses such a
/// read with, which carries no sentence of its own (`ParameterNotFound`'s `message` is optional
/// and that service states none), so what is reported beside the class is the reference the
/// variable named.
fn refusal_message(refusal: &parameter_retrieval::RetrievalRefusal) -> String {
    match refusal {
        parameter_retrieval::RetrievalRefusal::NotAuthorized { message, .. }
        | parameter_retrieval::RetrievalRefusal::NotAuthorizedByKey { message } => {
            format!("{ACCESS_DENIED_CLASS}: {message}")
        }
        parameter_retrieval::RetrievalRefusal::Unresolved { name } => {
            unresolved_parameter_message(name)
        }
    }
}

/// See [`refusal_message`]: what is reported for a reference nothing resolved.
fn unresolved_parameter_message(reference: &str) -> String {
    format!("{PARAMETER_NOT_FOUND_CLASS}: {reference}")
}

/// What is reported for a variable whose value names no parameter at all — the empty value,
/// which addresses nothing in any store.
///
/// AWS publishes no sentence for it (it is a variable no caller of real CodeBuild can store), so
/// it states the condition in this service's own terms, with the variable and the type taken
/// from the request. Where the OWNING service has an answer, that answer is what is reported
/// instead ([`refusal_message`]).
fn no_parameter_named_message(name: &str) -> String {
    format!(
        "The environment variable {name} of type {PARAMETER_STORE_VARIABLE_TYPE} names no \
         parameter to substitute"
    )
}

/// The value `reference` substitutes, read through Systems Manager's OWN `GetParameter` with
/// decryption over the emulator's in-process callback — so what the build's shell sees is what a
/// client reads back from the service that holds it.
///
/// `Err` carries what the provisioning phase reports for a read that produced no value.
async fn retrieved_value(
    callback: &EmbeddedEmulator,
    region: &str,
    reference: &str,
) -> Result<String, String> {
    use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

    // The ONE construction of the in-process Systems Manager client an emulated service drives:
    // the transport routes in process, so no socket is opened and no name is resolved, and the
    // credentials it carries are the emulator's own — WHICH role may read the parameter is
    // decided ahead of the read, against that role's own documents ([`resolved_parameter`]).
    let answer = ::service_common::ssm_client::ssm_client(callback, region)
        .get_parameter()
        .name(reference)
        .with_decryption(true)
        .send()
        .await;
    let answer = match answer {
        Ok(answer) => answer,
        Err(error) => {
            // Visible to an operator: this is why the build was not provisioned. The reference
            // is named; no value is.
            ::tracing::warn!(
                parameter = %reference,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "a parameter a build's environment references could not be read, so the build \
                 runs nothing"
            );
            return Err(match (error.code(), error.message()) {
                (Some(class), Some(message)) => format!("{class}: {message}"),
                (Some(class), None) => format!("{class}: {reference}"),
                (None, _) => unresolved_parameter_message(reference),
            });
        }
    };
    answer
        .parameter()
        .and_then(|parameter| parameter.value())
        .map(ToString::to_string)
        .ok_or_else(|| unresolved_parameter_message(reference))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: what the provisioning phase reports for a retrieval the owning service did not
    /// serve is that service's own answer — its error class and the sentence it refuses with.
    ///
    /// The rows differ along what the rule generalises over: which refusal the owning service
    /// gave, and whether that refusal carries a sentence of its own.
    #[test]
    fn a_refused_retrieval_reports_the_owning_services_answer() {
        // (case, the refusal that service gave, what the phase reports)
        let rows: Vec<(&str, parameter_retrieval::RetrievalRefusal, String)> = vec![
            (
                "no policy in force permits the read",
                parameter_retrieval::RetrievalRefusal::NotAuthorized {
                    action: "ssm:GetParameters".to_string(),
                    message: "is not authorized to perform: ssm:GetParameters".to_string(),
                },
                "AccessDeniedException: is not authorized to perform: ssm:GetParameters"
                    .to_string(),
            ),
            (
                "the key the value is sealed under permits no decrypt",
                parameter_retrieval::RetrievalRefusal::NotAuthorizedByKey {
                    message: "is not authorized to perform: kms:Decrypt".to_string(),
                },
                "AccessDeniedException: is not authorized to perform: kms:Decrypt".to_string(),
            ),
            (
                "the endpoint produces no value for the reference",
                parameter_retrieval::RetrievalRefusal::Unresolved {
                    name: "/build/absent".to_string(),
                },
                "ParameterNotFound: /build/absent".to_string(),
            ),
        ];
        for (case, refusal, expected) in rows {
            let reported = refusal_message(&refusal);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }
}
