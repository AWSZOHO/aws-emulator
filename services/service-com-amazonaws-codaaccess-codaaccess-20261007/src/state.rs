// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-codaaccess-codaaccess-20261007 service.

/// Per-service state for com-amazonaws-codaaccess-codaaccess-20261007. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsCodaaccessCodaaccess20261007State {
    // TODO: add service-specific state fields
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsCodaaccessCodaaccess20261007State>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsCodaaccessCodaaccess20261007State>)
}
