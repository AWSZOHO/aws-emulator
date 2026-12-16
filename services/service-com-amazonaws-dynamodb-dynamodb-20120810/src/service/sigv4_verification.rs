// SPDX-License-Identifier: CC0-1.0

//! Whether THIS endpoint authenticated the request it is serving, by verifying the signature
//! over the BYTES its signed headers arrived with.
//!
//! The emulator verifies every signature centrally and a service never checks one itself. For
//! ONE class of request that verifier cannot build the canonical request its sender signed: it
//! re-signs through the SDK's signer, which folds only a run of SPACES inside a signed header's
//! value and is handed each value as TEXT. The canonical request a signature is taken over
//! states each signed header's value "trimmed of excess white space before and after, with
//! sequential spaces converted into a single space" (AWS General Reference, *Create a canonical
//! request*) — every interior run of the white space a field value may carry, the horizontal
//! tab included, folded into ONE space — so a client that sends such a value signs a canonical
//! request this emulator's verifier does not rebuild, and no correctly signed request carrying
//! one can verify. The rule, the reading of it and everything it declines to judge are the
//! tree's ([`::service_common::sigv4_sent_bytes`], whose module docs carry them).
//!
//! What belongs to this endpoint, and so what lives here, is the VERDICT about the request
//! being served: the seam that states how a request is authenticated
//! ([`::smithy_server_runtime::ErasedOperation::auth_schemes`]) is handed no request, so the
//! answer is recorded for the length of one dispatch and read by the two seams that state it
//! ([`super::OperationScopedClauseForm::auth_schemes`] and
//! [`SelfVerifiedDefinition::routing_table`]).
//!
//! Nothing here reads a credential, a secret or any of this service's state.

use ::std::cell::Cell;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::ProtocolError;
use ::smithy_server_runtime::{
    ErasedServiceDefinition, OperationRoutingTable, Refused, ServerHttpProtocol, ServiceIdentity,
    WireProtocol,
};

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

/// A service's model-derived half whose routing table names NO operation while this endpoint
/// is serving a request whose signature it verified ITSELF.
///
/// What the framework reads that table for, between selecting the service and running the
/// operation, is the AUTH SCHEMES of the modelled operation the request's routing key names:
/// those schemes are what its own verifier re-signs the request under, and for this one class
/// of request that verifier reads a signed header's value differently from the sender. Naming no
/// operation leaves the statement of how the request is authenticated to the operation this
/// service's routing seam resolved for it ([`super::OperationScopedClauseForm::auth_schemes`]),
/// which is the seam that holds the verdict. Every other request gets the wrapped table
/// unchanged, so a wrong signature is still refused for the signature.
///
/// Identity, the protocol and every rendering come from the wrapped definition untouched.
/// Generic over that definition rather than over an engine, so this module names no generated
/// type.
pub struct SelfVerifiedDefinition<D> {
    inner: D,
    /// The table naming no operation, handed back for exactly that one class of request.
    none: OperationRoutingTable,
}

impl<D: ErasedServiceDefinition> SelfVerifiedDefinition<D> {
    /// Wrap a definition, answering no operation while this endpoint verified the request.
    pub fn new(inner: D) -> Self {
        Self {
            inner,
            none: OperationRoutingTable::new(),
        }
    }
}

impl<D: ErasedServiceDefinition> ErasedServiceDefinition for SelfVerifiedDefinition<D> {
    fn identity(&self) -> &ServiceIdentity {
        self.inner.identity()
    }

    fn protocol(&self) -> &dyn ServerHttpProtocol {
        self.inner.protocol()
    }

    fn routing_table(&self) -> &OperationRoutingTable {
        // The wrapped table, except while this endpoint is serving a request whose signature it
        // verified ITSELF (see this type's docs). The framework's own fallback LOOKUP through
        // this table is never reached: every request this service serves is resolved by
        // `Service::override_operation`, and the seam that runs the modelled operation
        // (`super::OperationScopedClauseForm::run`) forgets the verdict before it reads the
        // table.
        match verified_here() {
            true => &self.none,
            false => self.inner.routing_table(),
        }
    }

    fn routing_error_response(&self, req: &RtRequest) -> RtResponse {
        self.inner.routing_error_response(req)
    }

    fn framework_error_response(&self, error: ProtocolError, req: &RtRequest) -> RtResponse {
        self.inner.framework_error_response(error, req)
    }

    fn refusal_response(
        &self,
        error: ProtocolError,
        chosen: Option<Refused>,
        req: &RtRequest,
    ) -> RtResponse {
        self.inner.refusal_response(error, chosen, req)
    }

    fn wire_protocol(&self, req: &RtRequest) -> WireProtocol<'_> {
        self.inner.wire_protocol(req)
    }
}

#[cfg(test)]
mod tests {
    use super::{forget, verified_here, VERIFIED_HERE};

    /// The verdict admits nobody until something records one, and is forgotten at either end of
    /// a dispatch.
    #[test]
    fn the_verdict_admits_nobody_until_this_endpoint_verified_the_request() {
        forget();
        assert!(
            !verified_here(),
            "case a verdict nothing recorded: expected it to admit nobody, got true"
        );
        VERIFIED_HERE.with(|note| note.set(true));
        assert!(
            verified_here(),
            "case a recorded verdict: expected the note to hold it, got false"
        );
        forget();
        assert!(
            !verified_here(),
            "case the end of a dispatch: expected the verdict forgotten, got true"
        );
    }
}
