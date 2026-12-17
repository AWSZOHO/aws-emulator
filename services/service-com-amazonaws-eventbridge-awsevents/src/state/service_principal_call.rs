// SPDX-License-Identifier: CC0-1.0

//! One call this service makes to ANOTHER service's API AS ITS OWN SERVICE PRINCIPAL, on
//! behalf of one of its own resources.
//!
//! Some of the calls EventBridge makes are not the customer's calls at all: the secret a
//! CONNECTION's credential lives in is written by this service for that connection
//! ([`super::connection_secret`]), and the execution a rule's PIPELINE target starts is
//! started by this service for that rule ([`crate::ops::put_events`]). AWS makes each of
//! them as the `events.amazonaws.com` service principal with the resource it is made for
//! named by `aws:SourceArn`, which is exactly how a policy written for such a call scopes
//! its grant — and how the service SERVING it tells that call apart from a client's own.
//!
//! WHICH credential the call presents is what says so, as it does for every other
//! cross-service call an emulated service makes as its own principal
//! ([`::service_common::service_principal_calls`], the one directory in the shared engine
//! both sides read): a credential is minted in the emulator's own credential store for the
//! ONE call, the principal and the resource are recorded under that credential's access key
//! id, and the service serving the call reads the record back for the access key id the
//! request's signature was verified against — the one thing about a request a client cannot
//! choose for itself. A client can therefore neither author such a call nor pass itself off
//! as the service making one.
//!
//! The guard below is what ENDS a record: dropping it forgets the record and deletes the
//! credential, so an identity nothing holds can sign nothing. Nothing here constructs an
//! access key id or a secret, and neither is ever reported to a caller, written to a file or
//! logged.

use ::std::time::{Duration, SystemTime};

/// How long a record of one in-flight call stays readable when nothing has dropped it.
///
/// The guard below is what ENDS a record; this is the floor that bounds one nothing
/// dropped. It is far above the time an in-process call takes (there is no socket and no
/// retry) and far below any human timescale, so a record can neither expire while the
/// serving handler is still deciding the call nor accumulate.
const IN_FLIGHT_RECORD_TTL: Duration = Duration::from_secs(60);

/// What the SDK records as the source of the credential such a call signs with: this
/// emulator, which is what minted it.
pub const CALL_PROVIDER_NAME: &str = "aws-emulator";

/// One call this service is making as its own service principal: the credential it is
/// signed with, and the record that says whose call it is.
pub struct ServicePrincipalCall<'a, Eng: Send + Sync + 'static> {
    engine: &'a Eng,
    credentials: &'a ::emulator_server::CredentialStore,
    /// The access key id of the credential minted for this one call.
    access_key_id: String,
    /// Its secret, which signs this one call and goes nowhere else.
    secret: String,
}

/// Prints the access key id of the credential, never its secret.
impl<Eng: Send + Sync + 'static> ::std::fmt::Debug for ServicePrincipalCall<'_, Eng> {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("ServicePrincipalCall")
            .field("access_key_id", &self.access_key_id)
            .finish_non_exhaustive()
    }
}

impl<'a, Eng: Send + Sync + 'static> ServicePrincipalCall<'a, Eng> {
    /// Begin a call made as this service's own service principal
    /// ([`super::SERVICE_PRINCIPAL`]) on behalf of the resource `source_arn` names.
    ///
    /// `None` when the call cannot be made that way: an engine carrying no directory of
    /// such calls, a resource ARN naming no account (no record could carry the account a
    /// reader matches on), or a directory already holding as many in-flight calls as it
    /// records. The caller then makes its call with the credential the framework hands this
    /// emulator's handlers, which speaks for the emulator rather than for this service.
    pub fn begin(
        engine: &'a Eng,
        credentials: &'a ::emulator_server::CredentialStore,
        source_arn: &str,
    ) -> Option<Self> {
        let directory = in_flight_calls(engine)?;
        let source_account = ::service_common::arn::parse(source_arn)
            .map(|arn| arn.account.to_string())
            .filter(|account| !account.is_empty())?;
        let minted = credentials.create(&::emulator_server::aws_credentials::AWS_ACCESS_KEY);
        let secret = minted
            .secret(::emulator_server::aws_credentials::SECRET_ACCESS_KEY)
            .map(str::to_string);
        let Some(secret) = secret else {
            let _ = credentials.delete(&minted.id);
            return None;
        };
        let now = SystemTime::now();
        let recorded = directory.lock().remember(
            minted.id.clone(),
            ::service_common::service_principal_calls::ServicePrincipalCall {
                principal: super::SERVICE_PRINCIPAL.to_string(),
                source_arn: source_arn.to_string(),
                source_account,
                expires_at: now + IN_FLIGHT_RECORD_TTL,
            },
            now,
        );
        if !recorded {
            let _ = credentials.delete(&minted.id);
            return None;
        }
        Some(Self {
            engine,
            credentials,
            access_key_id: minted.id,
            secret,
        })
    }

    /// The access key id of this call's credential, and its secret — what an SDK client
    /// signing this one call is configured with, so the service serving it resolves the
    /// record written above.
    #[must_use]
    pub fn signing_pair(&self) -> (&str, &str) {
        (&self.access_key_id, &self.secret)
    }
}

/// Dropping the call forgets its record and DELETES its credential: an identity nothing
/// holds can sign nothing, and a record nothing holds decides nothing.
impl<Eng: Send + Sync + 'static> Drop for ServicePrincipalCall<'_, Eng> {
    fn drop(&mut self) {
        if let Some(directory) = in_flight_calls(self.engine) {
            directory.lock().forget(&self.access_key_id);
        }
        let _ = self.credentials.delete(&self.access_key_id);
    }
}

/// The shared directory of the calls a service is making as its own service principal, in
/// the one shared engine: written here and read by the service serving the call.
fn in_flight_calls<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<::service_common::service_principal_calls::ServicePrincipalCalls>>
{
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(
            ::engine::InMemoryEngine::state::<
                ::service_common::service_principal_calls::ServicePrincipalCalls,
            >,
        )
}
