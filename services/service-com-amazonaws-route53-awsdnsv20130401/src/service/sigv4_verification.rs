// SPDX-License-Identifier: CC0-1.0

//! Whether THIS endpoint authenticated the request it is serving, by verifying the signature
//! over the BYTES its signed headers arrived with.
//!
//! The emulator verifies every signature centrally and a service never checks one itself. For
//! ONE class of request that verifier cannot build the canonical request its sender signed: it
//! re-signs through the SDK's signer, which is handed each signed header's value as TEXT, so a
//! value carrying a byte outside ASCII — an ISO-8859-1 (latin-1) spelling among them — drops out
//! of its canonical request while the sender signed that header and named it in `SignedHeaders`,
//! and no correctly signed request carrying such a value can verify. The rule, the reading of it
//! and everything it declines to judge are the tree's
//! ([`::service_common::sigv4_sent_bytes`], whose module docs carry them).
//!
//! What belongs to this endpoint, and so what lives here, is the VERDICT about the request being
//! served: the seam that states how a request is authenticated
//! ([`::smithy_server_runtime::ErasedOperation::auth_schemes`]) is handed no request, so the
//! answer is recorded for the length of one dispatch and read by the two seams that state it
//! ([`super::envelope::ErrorEnvelope::auth_schemes`] and
//! [`super::envelope::Route53Definition::routing_table`]).
//!
//! Nothing here reads a credential, a secret or any state.

use ::std::cell::Cell;

use ::aws_smithy_runtime_api::http::Request as RtRequest;

thread_local! {
    /// Whether THIS endpoint verified the signature of the request this thread is serving.
    ///
    /// Not state: a request-scoped note, needed because the seam that states an operation's auth
    /// schemes is handed no request. Three things make it safe to read:
    ///
    /// * the DEFAULT is "nobody verified it", so a note nothing wrote admits nobody;
    /// * it is FORGOTTEN at both ends of a dispatch — when this service is offered the request
    ///   ([`forget`], called from the seam the framework reaches first) and again once the
    ///   decision has been taken and the operation runs — so a request that unwound before the
    ///   verdict was taken reads the default rather than another request's note;
    /// * it is only ever SET for a request whose signature was recomputed and matched.
    ///
    /// So the only way it can be wrong is conservative: the framework verifies a signature this
    /// endpoint would have admitted, which refuses a caller rather than serving one.
    static VERIFIED_HERE: Cell<bool> = const { Cell::new(false) };
}

/// Forget whatever verdict this thread holds, putting it back to "nobody verified it".
pub fn forget() {
    VERIFIED_HERE.with(|note| note.set(false));
}

/// Whether this endpoint verified the signature of the request this thread is serving.
#[must_use]
pub fn verified_here() -> bool {
    VERIFIED_HERE.with(Cell::get)
}

/// Record the verdict for `req`, a request this service has claimed: whether its signature is
/// the one SigV4 fixes for it over the bytes its signed headers arrived with, as the tree's one
/// reading of that question answers it.
///
/// `signing_name` is the name this endpoint verifies a signature for.
pub fn judge(req: &RtRequest, signing_name: &str) {
    let verified = ::service_common::sigv4_sent_bytes::verifies_the_bytes_it_sent(
        req,
        signing_name,
        ::std::time::SystemTime::now(),
    );
    VERIFIED_HERE.with(|note| note.set(verified));
}

#[cfg(test)]
mod tests {
    use super::{forget, verified_here, VERIFIED_HERE};

    /// The verdict admits nobody until something records one, and is forgotten at either end of
    /// a dispatch.
    #[test]
    fn the_verdict_admits_nobody_until_this_endpoint_verified_the_request() {
        forget();
        assert!(!verified_here(), "a verdict nothing recorded must admit nobody");
        VERIFIED_HERE.with(|note| note.set(true));
        assert!(verified_here(), "the note must hold the verdict it was handed");
        forget();
        assert!(!verified_here(), "the verdict must be forgotten at the end of a dispatch");
    }

    /// EVERY exit a request can leave this endpoint by forgets the verdict, not only the
    /// dispatch: a request answered by one of the renderers that never reaches a dispatch —
    /// one that names no modelled operation, one whose transport failed, and one the
    /// boundary refused — must leave the note behind cleared, or the next request on this
    /// thread would be served with no scheme to authenticate it under.
    ///
    /// The rows are the three renderers; each is asked with the verdict set, and each must
    /// clear it.
    #[test]
    fn every_exit_of_a_request_forgets_the_verdict() {
        use ::aws_smithy_runtime_api::http::Request as RtRequest;
        use ::aws_smithy_types::body::SdkBody;
        use ::smithy_server_runtime::ErasedServiceDefinition as _;

        let definition = crate::service::envelope::Route53Definition::new(::std::sync::Arc::new(
            ::engine::InMemoryEngine::new(),
        ));
        let request = || {
            let mut req = RtRequest::new(SdkBody::empty());
            req.set_method("GET").expect("the method must be valid");
            req.set_uri("/2013-04-01/hostedzone")
                .expect("the uri must be valid");
            req
        };

        let exits: [(&str, &dyn Fn()); 3] = [
            ("a request naming no modelled operation", &|| {
                let _ = definition.routing_error_response(&request());
            }),
            ("a transport-level failure", &|| {
                let _ = definition.framework_error_response(
                    ::aws_smithy_schema_server::ProtocolError::Invalid(Vec::new()),
                    &request(),
                );
            }),
            ("a refusal the boundary made", &|| {
                let _ = definition.refusal_response(
                    ::aws_smithy_schema_server::ProtocolError::Invalid(Vec::new()),
                    None,
                    &request(),
                );
            }),
        ];

        for (case, answered) in exits {
            VERIFIED_HERE.with(|note| note.set(true));
            answered();
            assert!(
                !verified_here(),
                "case {case:?}: the verdict must be forgotten on every exit, so the next \
                 request is held to the schemes its operation declares"
            );
        }
    }
}
