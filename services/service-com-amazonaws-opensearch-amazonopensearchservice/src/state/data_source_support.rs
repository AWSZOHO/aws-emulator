// SPDX-License-Identifier: CC0-1.0

//! Whether the domain a DIRECT-QUERY DATA SOURCE call addresses runs software that serves
//! those calls at all — the ONE statement of that gate, so `AddDataSource`, `GetDataSource`,
//! `UpdateDataSource`, `DeleteDataSource` and `ListDataSources` judge a domain alike.
//!
//! A data source of a domain is a catalog the domain QUERIES DIRECTLY — the records
//! [`super::domains`] holds on the domain and the five operations above read and write — and
//! direct query is a feature of the OpenSearch engine: the Elasticsearch engine this service
//! also offers has none of it at any release it publishes, so a domain running that engine
//! serves none of those calls. A caller is then told the OPERATION is unavailable for the
//! domain, not that the data source it named is missing: the call stays unavailable until the
//! domain is upgraded, so an answer about a data source would send the caller to create one
//! that could not be read either.
//!
//! Nothing here reads the clock or writes: the gate is a pure function of the domain's
//! recorded engine version, so the same domain decides the same way twice.

use super::{engine_type_of, Domain, ENGINE_TYPE_OPENSEARCH};
use crate::ops::types::DisabledOperationException;

/// The engine that serves the direct-query data-source operations, for the reason this
/// module's docs give.
pub const DATA_SOURCE_ENGINE_TYPE: &str = ENGINE_TYPE_OPENSEARCH;

/// Whether a domain running `engine_version` serves them: its engine has to be
/// [`DATA_SOURCE_ENGINE_TYPE`].
///
/// Read off the `EngineVersion` through [`engine_type_of`], this service's one reading of
/// which engine a version names, so a release added to the published catalog needs nothing
/// restated here.
#[must_use]
pub fn serves_data_sources(engine_version: &str) -> bool {
    engine_type_of(engine_version) == Some(DATA_SOURCE_ENGINE_TYPE)
}

/// How this service states that the software a domain runs does not serve the operation the
/// request named: one fixed sentence, naming neither the domain, nor its version, nor the
/// resource the request was about.
///
/// What it states is a fact of the DOMAIN rather than of the request, and the same fact for
/// every operation gated on it, so a client can tell this gate from a verdict on what it
/// asked for.
pub const OPERATION_UNSUPPORTED_FOR_DOMAIN_VERSION: &str =
    "This operation is not supported for this domain version.";

/// That sentence as the refusal the model carries for an operation the client cannot have
/// ("an error occured because the client wanted to access an unsupported operation",
/// `DisabledOperationException`, `@httpError(409)`).
#[must_use]
pub fn operation_unsupported_for_domain_version() -> DisabledOperationException {
    DisabledOperationException {
        message: Some(OPERATION_UNSUPPORTED_FOR_DOMAIN_VERSION.to_string()),
    }
}

/// The refusal a data-source operation answers a domain whose engine does not serve those
/// operations with, or `None` for a domain that does.
///
/// Decided from the DOMAIN alone, so it is answered as soon as the domain is resolved and
/// BEFORE the data source the request names is looked up: an operation the domain does not
/// offer never reached a data source at all.
#[must_use]
pub fn data_source_support_refusal(domain: &Domain) -> Option<DisabledOperationException> {
    (!serves_data_sources(&domain.engine_version)).then(operation_unsupported_for_domain_version)
}
