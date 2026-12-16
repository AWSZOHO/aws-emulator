// SPDX-License-Identifier: CC0-1.0

//! @op DescribeCertificates
//!
//! Reports the SSL certificates the account holds — the records `ImportCertificate`
//! persisted — narrowed by the filter names the `Filters` member doc publishes and paged
//! by `MaxRecords` and `Marker`.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `DescribeCertificates`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/smithy-model/com-amazonaws-databasemigrationservice-amazondmsv20160101.json")
//! ```
//!
//! Provides a description of the certificate.
//!
//! ## Input
//!
//! * `Filters` (FilterList) — Filters applied to the certificates described in the form of
//!   key-value pairs. Valid values are certificate-arn and certificate-id.
//! * `Marker` (String) — An optional pagination token provided by a previous request. If this
//!   parameter is specified, the response includes only records beyond the marker, up to the
//!   value specified by MaxRecords.
//! * `MaxRecords` (IntegerOptional) — The maximum number of records to include in the
//!   response. If more records exist than the specified MaxRecords value, a pagination token
//!   called a marker is included in the response so that the remaining results can be
//!   retrieved. Default: 10
//!
//! ## Output
//!
//! * `Certificates` (CertificateList) — The Secure Sockets Layer (SSL) certificates
//!   associated with the replication instance.
//! * `Marker` (String) — The pagination token.
//!
//! ## Errors
//!
//! * `ResourceNotFoundFault` (HTTP 400) — The resource could not be found.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `DescribeCertificatesError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-databasemigrationservice-amazondmsv20160101.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `DescribeCertificatesError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.databasemigrationservice#DescribeCertificates")]
#[derive(Debug)]
pub enum DescribeCertificatesErrorModeled {
    ResourceNotFoundFault(ResourceNotFoundFault),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::describe_certificates::DescribeCertificatesError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type DescribeCertificatesError = crate::scaffolded::Scaffolded<DescribeCertificatesErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<DescribeCertificatesErrorModeled> for DescribeCertificatesError {
    fn from(modeled: DescribeCertificatesErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `DescribeCertificates` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct DescribeCertificates<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DescribeCertificates<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DescribeCertificates<Eng>
{
    type Input = DescribeCertificatesInput;
    type Output = DescribeCertificatesOutput;
    type Error = DescribeCertificatesError;

    const NAME: &'static str = "DescribeCertificates";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::DESCRIBE_CERTIFICATES_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::DESCRIBE_CERTIFICATES_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // Reporting only: every answer comes from the store, so `ctx` carries nothing this
        // operation needs. DMS provisions nothing for a certificate — the modelled
        // `Certificate` shape declares no status member — so there is no transition the
        // clock owes one and this read settles nothing.
        let _ = ctx;
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(not_found(
                "the dms emulator is mounted on an engine that holds no state for it"
                    .to_string(),
            ));
        };

        let filters = input.filters.unwrap_or_default();
        crate::state::check_filter_names(&filters, crate::state::CERTIFICATE_FILTERS)?;
        let size = crate::state::certificate_page_size(input.max_records)
            .map_err(crate::scaffolded::Scaffolded::validation)?;

        let store = state.lock();
        let matching: Vec<&crate::state::CertificateRecord> = store
            .ordered_certificates()
            .into_iter()
            .filter(|record| matches_filters(record, &filters))
            .collect();

        // A filtered describe that narrows to nothing is a resource DMS could not find,
        // not an empty answer: it raises the one error this operation models rather than
        // reporting an empty list, so a client resolving a certificate by filter learns
        // from the refusal. An UNFILTERED describe reports what the account holds, which
        // may legitimately be nothing.
        if !filters.is_empty() && matching.is_empty() {
            return Err(not_found(
                crate::state::NO_CERTIFICATE_MATCHES_MESSAGE.to_string(),
            ));
        }

        let (page, marker) =
            crate::state::paginate(&matching, input.marker.as_ref(), size, |record| {
                record.arn.as_str()
            })
            .map_err(crate::scaffolded::Scaffolded::validation)?;

        Ok(DescribeCertificatesOutput {
            certificates: Some(
                matching[page]
                    .iter()
                    .map(|record| record.to_shape())
                    .collect(),
            ),
            marker,
        })
    }
}

/// The one error this operation models. The DMS model declares no server-side fault, so
/// the unreachable "no store" branch uses it too rather than a 501, which would claim the
/// operation is unimplemented.
fn not_found(message: String) -> DescribeCertificatesError {
    DescribeCertificatesErrorModeled::ResourceNotFoundFault(ResourceNotFoundFault {
        message: Some(message),
    })
    .into()
}

/// Whether `record` satisfies every filter the request carries: each filter narrows the
/// answer to the certificates whose matching attribute is one of that filter's values.
///
/// The two names are the ones the `Filters` member doc publishes — "Valid values are
/// certificate-arn and certificate-id" — which are this resource's two handles: the ARN
/// that "uniquely identifies the certificate" and the customer-assigned identifier it was
/// imported under.
fn matches_filters(record: &crate::state::CertificateRecord, filters: &[Filter]) -> bool {
    filters.iter().all(|filter| match filter.name.as_str() {
        "certificate-arn" => filter.values.contains(&record.arn),
        "certificate-id" => filter.values.contains(&record.identifier),
        // `crate::state::check_filter_names` has already refused every other name.
        _ => true,
    })
}
