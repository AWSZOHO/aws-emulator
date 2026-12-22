// SPDX-License-Identifier: CC0-1.0

//! The identity a call this service makes OF ITS OWN presents to the service
//! serving it.
//!
//! The Secrets Manager secret a credential provider's material lives in is not a
//! secret of the CALLER's: this service creates it, owns it and manages it for the
//! provider, which is why it is named in the namespace Secrets Manager reserves for
//! this service's own secrets (`<service>!<path>`,
//! [`super::managed_secrets::managed_secret_name`]) — a name no caller's own
//! `CreateSecret` can mint.
//!
//! WHICH credential the call presents is what says the write is this service's own.
//! This mints one in the emulator's own credential store for the one call, and
//! records under that credential's access key id the principal the call is made as
//! and the ARN of the resource it is made for
//! ([`::service_common::service_principal_calls`], the one directory in the shared
//! engine both sides read). The service serving the call resolves the record from
//! the access key id the request presents — the one thing about a request a client
//! cannot choose for itself — and so serves it as this service's own call.
//!
//! The credential and the record live only as long as the call: the returned value
//! deletes both when it is dropped, which is every path out of the call, and the
//! record carries a deadline of its own ([`IN_FLIGHT_RECORD_TTL`]) so neither
//! outlives the call it describes even if nothing drops it.

use std::time::{Duration, SystemTime};

/// The service principal this service's own calls are made as, whose first label is
/// the id the secrets it manages are namespaced under
/// ([`super::managed_secrets::MANAGED_SECRET_PREFIX`]) and which such a secret
/// reports as the service that owns it.
pub const SERVICE_PRINCIPAL: &str = "credentialbroker.amazonaws.com";

/// How long a record of one in-flight call stays readable when nothing has dropped
/// it.
///
/// The guard below is what ENDS a record; this is the floor that bounds one nothing
/// dropped. It is far above the time an in-process call takes (there is no socket
/// and no retry) and far below any human timescale, so a record can neither expire
/// while the serving handler is still deciding the call nor accumulate.
pub const IN_FLIGHT_RECORD_TTL: Duration = Duration::from_secs(60);

/// One call this service is making as its own service principal: the credential it
/// is signed with, and the record that says whose call it is.
pub struct ServicePrincipalCall<'a> {
    /// The directory the record was written in, which dropping this removes it from.
    directory: ::engine::ServiceState<::service_common::service_principal_calls::ServicePrincipalCalls>,
    credentials: &'a ::emulator_server::CredentialStore,
    /// The access key id of the credential minted for this one call.
    access_key_id: String,
    /// Its secret, which signs this one call and goes nowhere else.
    secret: String,
}

/// Prints the access key id of the credential, never its secret.
impl ::std::fmt::Debug for ServicePrincipalCall<'_> {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("ServicePrincipalCall")
            .field("access_key_id", &self.access_key_id)
            .finish_non_exhaustive()
    }
}

impl<'a> ServicePrincipalCall<'a> {
    /// Begin a call made as this service's own principal ([`SERVICE_PRINCIPAL`]) on
    /// behalf of the resource `source_arn` names.
    ///
    /// `None` when the call cannot be made that way: an engine carrying no directory
    /// of such calls, a resource ARN naming no account (no record could carry the
    /// account a reader matches on), or a directory already holding as many in-flight
    /// calls as it records. The caller then makes the call as its own identity
    /// instead, which is the narrower of the two.
    #[must_use]
    pub fn begin(
        engine: &(dyn ::std::any::Any + Send + Sync),
        ctx: &'a ::smithy_server_runtime::OperationContext<'_>,
        source_arn: &str,
    ) -> Option<Self> {
        let directory = in_flight_calls(engine)?;
        let source_account = ::service_common::arn::parse(source_arn)
            .map(|arn| arn.account.to_string())
            .filter(|account| !account.is_empty())?;
        let minted = ctx
            .credential_store()
            .create(&::emulator_server::aws_credentials::AWS_ACCESS_KEY);
        let secret = minted
            .secret(::emulator_server::aws_credentials::SECRET_ACCESS_KEY)
            .map(str::to_string);
        let Some(secret) = secret else {
            let _ = ctx.credential_store().delete(&minted.id);
            return None;
        };
        let now = SystemTime::now();
        let recorded = directory.lock().remember(
            minted.id.clone(),
            ::service_common::service_principal_calls::ServicePrincipalCall {
                principal: SERVICE_PRINCIPAL.to_string(),
                source_arn: source_arn.to_string(),
                source_account,
                expires_at: now + IN_FLIGHT_RECORD_TTL,
            },
            now,
        );
        if !recorded {
            let _ = ctx.credential_store().delete(&minted.id);
            return None;
        }
        Some(Self {
            directory,
            credentials: ctx.credential_store(),
            access_key_id: minted.id,
            secret,
        })
    }

    /// The credential THIS call signs with: an access key id and its secret.
    #[must_use]
    pub fn credentials(&self) -> (&str, &str) {
        (&self.access_key_id, &self.secret)
    }
}

/// Dropping the call forgets its record and DELETES its credential: an identity
/// nothing holds can sign nothing, and a record nothing holds decides nothing.
impl Drop for ServicePrincipalCall<'_> {
    fn drop(&mut self) {
        self.directory.lock().forget(&self.access_key_id);
        let _ = self.credentials.delete(&self.access_key_id);
    }
}

/// The shared directory of the calls a service is making as its own service
/// principal, in the one shared engine: written here and read by the service
/// serving the call.
fn in_flight_calls(
    engine: &(dyn ::std::any::Any + Send + Sync),
) -> Option<::engine::ServiceState<::service_common::service_principal_calls::ServicePrincipalCalls>>
{
    engine
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(
            ::engine::InMemoryEngine::state::<
                ::service_common::service_principal_calls::ServicePrincipalCalls,
            >,
        )
}
