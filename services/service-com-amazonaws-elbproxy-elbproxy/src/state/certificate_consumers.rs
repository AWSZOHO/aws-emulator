// SPDX-License-Identifier: CC0-1.0

//! Which Certificate Manager certificates a PROXY of this service presents, as the service
//! that HOLDS those certificates has to see it.
//!
//! A proxy presents a certificate this service does not own: the certificate is Certificate
//! Manager's resource, and that service reports the resources using one and protects it
//! while any of them does. It cannot see this store, so the fact has to be written where it
//! can read it — the ONE shared directory
//! ([`::service_common::acm_certificate_associations::CertificateAssociationDirectory`]),
//! which the engine keys by TYPE, so a copy of its own in this service's state would be
//! invisible to the reader.
//!
//! One call rewrites a proxy's WHOLE set ([`record_certificate_consumers`]) from the record
//! the store now holds, so every operation that changes which certificates a proxy presents
//! — an association made, and the proxy removed, which takes its associations with it —
//! leaves exactly the references this store still holds.
//!
//! A reference a proxy gives up stays accounted for for [`super::PROXY_READY_AFTER`]: a
//! proxy that was serving the certificate has to stop before it is really free, and this
//! service accepts that work rather than completing it inside the call — the same span its
//! other clock-owed moves take. Nothing sleeps for it.
//!
//! LOCK ORDER: the caller holds this service's own store and this module takes the
//! directory under it, never the other way round, so two services cannot invert the order
//! between them.

use std::time::SystemTime;

use super::{ComAmazonawsElbproxyElbproxyState, Proxy, PROXY_READY_AFTER};

/// The SHARED certificate-association directory in the shared engine: call it with a
/// handler's `&*self.engine`.
///
/// Answer `None` by leaving the directory unwritten: the record is an aid to the service
/// that holds the certificate, never part of this operation's own answer, so an engine
/// carrying no directory still serves the call.
pub fn certificate_association_directory<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<
    ::engine::ServiceState<
        ::service_common::acm_certificate_associations::CertificateAssociationDirectory,
    >,
> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(
            ::engine::InMemoryEngine::state::<
                ::service_common::acm_certificate_associations::CertificateAssociationDirectory,
            >,
        )
}

/// Record in the shared directory exactly which certificates the proxy `proxy_arn` presents,
/// as `store` now holds it.
///
/// Called with this service's own store already locked and holding the result of the change.
/// The directory entry is REPLACED, so a reference the store no longer holds cannot survive
/// the call, and a proxy this store holds nothing for — one just deleted — ends up
/// presenting nothing.
pub fn record_certificate_consumers<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &ComAmazonawsElbproxyElbproxyState,
    proxy_arn: &str,
    now: SystemTime,
) {
    let Some(directory) = certificate_association_directory(engine) else {
        return;
    };
    let presented = store
        .proxy(proxy_arn)
        .map(Proxy::presented_certificate_arns)
        .unwrap_or_default();
    directory
        .lock()
        .record_resource(proxy_arn, presented, now, PROXY_READY_AFTER);
}
