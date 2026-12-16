// SPDX-License-Identifier: CC0-1.0

//! @op DeleteCertificate
//!
//! Takes one SSL certificate off the account, answering with the record it removed — and
//! refuses while an endpoint still names that certificate, because deleting it would leave
//! that endpoint pointing at material the account no longer holds.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `DeleteCertificate`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/smithy-model/com-amazonaws-databasemigrationservice-amazondmsv20160101.json")
//! ```
//!
//! Deletes the specified certificate.
//!
//! ## Input
//!
//! * `CertificateArn` (String) **required** — The Amazon Resource Name (ARN) of the
//!   certificate.
//!
//! ## Output
//!
//! * `Certificate` (Certificate) — The Secure Sockets Layer (SSL) certificate.
//!
//! ## Errors
//!
//! * `InvalidResourceStateFault` (HTTP 400) — The resource is in a state that prevents it
//!   from being used for database migration.
//! * `ResourceNotFoundFault` (HTTP 400) — The resource could not be found.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `DeleteCertificateError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-databasemigrationservice-amazondmsv20160101.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `DeleteCertificateError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.databasemigrationservice#DeleteCertificate")]
#[derive(Debug)]
pub enum DeleteCertificateErrorModeled {
    InvalidResourceStateFault(InvalidResourceStateFault),
    ResourceNotFoundFault(ResourceNotFoundFault),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::delete_certificate::DeleteCertificateError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type DeleteCertificateError = crate::scaffolded::Scaffolded<DeleteCertificateErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<DeleteCertificateErrorModeled> for DeleteCertificateError {
    fn from(modeled: DeleteCertificateErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `DeleteCertificate` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct DeleteCertificate<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DeleteCertificate<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DeleteCertificate<Eng>
{
    type Input = DeleteCertificateInput;
    type Output = DeleteCertificateOutput;
    type Error = DeleteCertificateError;

    const NAME: &'static str = "DeleteCertificate";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::DELETE_CERTIFICATE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::DELETE_CERTIFICATE_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // The certificate is addressed by ARN alone, so the request's Region plays no part
        // in resolving it: `ctx` carries nothing this operation needs.
        let _ = ctx;
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(invalid_state(
                "the dms emulator is mounted on an engine that holds no state for it"
                    .to_string(),
            ));
        };

        let mut store = state.lock();
        store.settle(::std::time::SystemTime::now());

        if !store.certificates.contains_key(&input.certificate_arn) {
            return Err(DeleteCertificateErrorModeled::ResourceNotFoundFault(
                ResourceNotFoundFault {
                    message: Some(crate::state::certificate_not_found_message(
                        &input.certificate_arn,
                    )),
                },
            )
            .into());
        }

        // `Endpoint$CertificateArn` is "the Amazon Resource Name (ARN) used for SSL
        // connection to the endpoint", so an endpoint naming this certificate is using it:
        // the certificate stays until no endpoint of the account names it.
        if store
            .endpoints
            .values()
            .any(|endpoint| endpoint.certificate_arn.as_deref() == Some(&input.certificate_arn))
        {
            return Err(invalid_state(crate::state::certificate_in_use_message(
                &input.certificate_arn,
            )));
        }

        // Nothing is provisioned for a certificate and nothing is torn down for one — the
        // modelled `Certificate` shape declares no status member — so the account does not
        // hold it once this answer is served, and the answer is the record as it stood,
        // through the one projection every operation that answers with a certificate goes
        // through.
        let removed = store
            .certificates
            .remove(&input.certificate_arn)
            .map(|record| record.to_shape());

        Ok(DeleteCertificateOutput {
            certificate: removed,
        })
    }
}

/// The error this operation models for a resource that cannot be used for a database
/// migration in the state it is in. The DMS model declares no server-side fault, so the
/// unreachable "no store" branch uses it too rather than a 501, which would claim the
/// operation is unimplemented.
fn invalid_state(message: String) -> DeleteCertificateError {
    DeleteCertificateErrorModeled::InvalidResourceStateFault(InvalidResourceStateFault {
        message: Some(message),
    })
    .into()
}
