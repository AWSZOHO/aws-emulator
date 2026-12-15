// SPDX-License-Identifier: CC0-1.0

//! The AWS credential a request on the address a collection PUBLISHES presents, and whether
//! this emulator ACCEPTS it.
//!
//! The emulator's front door verifies a signed request before any service serves it: the
//! router asks its own authenticator for every request it NAMES AN OPERATION for, and a
//! request whose signature does not check out never reaches a handler. A collection publishes
//! a listener of its own ([`crate::state::collection_plane`]) and the core hands that socket's
//! requests straight to the handler — the core owns the socket and its TLS, and the handler
//! owns the credential — so that surface has to ask the SAME question itself. Without it, a
//! caller that merely wrote the SigV4 scheme into an `Authorization` header would be read as
//! the principal the access key id in it names, which is a caller the front door refuses.
//!
//! So the reading this module performs for the published address is: ask the emulator's own
//! authenticator ([`SigV4Authenticator`], the very one the router is built with) to verify the
//! request — over the method, the URI, the headers and the body as they arrived, against the
//! CREDENTIALS THAT EMULATOR HOLDS — and answer what the credential counts for.
//!
//! Three answers, because a request presenting credential material and a request presenting
//! none are in different positions. [`Presented`] is opaque and the enum it wraps is private,
//! so no caller can declare a credential accepted: the presence of a scheme in a header is not
//! a verification.
//!
//! * NONE — no SigV4 credential material in either presentation. Such a request named no
//!   caller at all, and is answered the missing-credential refusal
//!   ([`super::authorization::missing_credential`]).
//! * VERIFIED — credential material this emulator accepted. Who it speaks for is then the
//!   collection's own policies' question ([`super::authorization`]).
//! * REFUSED — credential material this emulator does NOT accept: an access key id it never
//!   minted, a signature that credential's secret did not produce, or a session token that is
//!   not that credential's own. It is never promoted to the principal its key id names — the
//!   fail-closed direction — and it is refused with the class the emulator's own front door
//!   answers that same credential with.
//!
//! What a credential counts for here is about its SECRET half alone, and never about which
//! signing service its scope names. A SigV4 signature is computed over the credential scope the
//! request itself declares, so the scope a signature is checked against is that same declared
//! one ([`verified`]); whether the signing service it names is one this endpoint answers for is
//! a question the endpoint's own authorization layer takes, and words in this plane's error
//! document ([`super::authorization`]). Checking a signature against a scope the request did not
//! declare would answer that question as an unusable credential instead, and in the wrong
//! sentence.
//!
//! The credentials it is verified against are the ones the EMULATOR SERVING the request holds:
//! its published key pair and every credential its operations created — the session an
//! `sts:AssumeRole` vended among them, which is what a client of a collection whose data access
//! policy names a role signs with. They are reached through the handle onto that emulator the
//! listener was opened with ([`crate::state::collection_plane`]), because a request on this
//! surface has no operation context of its own: the framework's own context constructor over
//! that handle is what vends the credential store. Verifying against anything less would refuse
//! every credential this emulator itself minted, which is every caller such a collection has.
//!
//! Two configurations, and the answer tracks the front door in both:
//!
//! * request authentication ON: the signature is verified here, as the router verifies it
//!   there, against the same credentials;
//! * request authentication OFF: nothing verifies a signature anywhere in the emulator — the
//!   router registers no authenticator at all — so the credential a request presents is read
//!   here exactly as the front door reads it, by the presentation it carries.
//!
//! Which of the two this is, is asked of the HANDLE onto the emulator serving the request
//! rather than of the process: a host that embeds this emulator switches request
//! authentication on its own router, and a surface reading the process-wide switch instead
//! would check a signature no front door of that emulator checks, or skip one it does. A
//! surface holding no handle can verify nothing, so where signatures are checked at all it
//! refuses the credential — the fail-closed direction.

use ::emulator_server::request_authentication::ACCESS_DENIED;
use ::emulator_server::{Denied, RequestAuthenticator, SigV4Authenticator, VendedCredentials};
use ::service_common::sigv4_presentation::presents_a_credential;
use ::smithy_server_runtime::{EmbeddedEmulator, OperationContext, ServiceIdentity};

/// This service's own identity, as its model publishes it (`smithy_query(query="service_info")`:
/// the service shape and its `sigv4Name`). It names the context this module builds to reach the
/// credentials the emulator serving the request holds; nothing of it travels on the wire.
const SERVICE_SHAPE_ID: &str = "com.amazonaws.opensearchserverless#OpenSearchServerless";

/// What the AWS credential a request to a collection's published address counts for: see the
/// module docs.
#[derive(Debug)]
pub(super) struct Presented(Credential);

/// The three positions a request can be in, kept private so only this module produces one.
#[derive(Debug)]
enum Credential {
    /// Neither SigV4 presentation carried a credential.
    None,
    /// Credential material this emulator accepted.
    Verified,
    /// Credential material this emulator does not accept, with the refusal its own
    /// authenticator words.
    Refused(Denied),
}

impl Presented {
    /// Whether the request presents a credential this emulator accepts, which is what the
    /// collection's own policy decisions are then taken for.
    pub(super) fn admitted(&self) -> bool {
        matches!(self.0, Credential::Verified)
    }

    /// The refusal the credential earned, where this emulator does not accept it; `None` for
    /// a request that presented no credential material at all, which is the
    /// missing-credential class rather than a refused credential.
    pub(super) fn refusal(&self) -> Option<&Denied> {
        match &self.0 {
            Credential::Refused(denied) => Some(denied),
            Credential::None | Credential::Verified => None,
        }
    }
}

/// What `req`, which arrived on a collection's own listener, presents: see the module docs.
///
/// `signing_name` is the credential scope a client signs a request to this address with, which
/// is the one the address was published under ([`crate::state::collection_plane`]).
///
/// `served_through` is the handle onto the emulator serving the request — the one the listener
/// was opened with — and `None` only for a caller that holds none, which can verify nothing.
pub(super) fn presented(
    req: &::http::Request<Vec<u8>>,
    signing_name: &'static str,
    served_through: Option<&EmbeddedEmulator>,
) -> Presented {
    let presents = presents_a_credential(
        req.headers()
            .get("authorization")
            .and_then(|value| value.to_str().ok()),
        req.uri().query(),
    );
    if !presents {
        return Presented(Credential::None);
    }
    if !verifies_signatures(served_through) {
        return Presented(Credential::Verified);
    }
    // Past this guard the emulator DOES check signatures, so a surface that cannot check one
    // is not the surface that admits: the credential is refused rather than resolved to the
    // principal its access key id names.
    let Some(served_through) = served_through else {
        return Presented(Credential::Refused(ACCESS_DENIED));
    };
    match verified(req, signing_name, served_through) {
        Ok(()) => Presented(Credential::Verified),
        Err(denied) => Presented(Credential::Refused(denied)),
    }
}

/// Whether the emulator `served_through` reaches verifies a SIGNATURE at all: one of the
/// credentials it VENDS is an AWS access key, which is what a SigV4 signature is verified
/// against.
///
/// `false` for an emulator that vends none — one serving with request authentication off,
/// where every credential is accepted as presented and no signature is checked anywhere.
/// `None` is a caller holding no handle onto any emulator, where the process-wide switch is
/// all that is left to ask.
fn verifies_signatures(served_through: Option<&EmbeddedEmulator>) -> bool {
    match served_through {
        Some(served_through) => served_through
            .credentials()
            .iter()
            .any(|credential| matches!(credential, VendedCredentials::AwsAccessKey { .. })),
        None => ::emulator_server::request_authentication::authentication_enabled(),
    }
}

/// The verification itself: the emulator's own authenticator, over the request as it arrived
/// and against the credentials the emulator serving it holds — and the refusal that
/// authenticator words where it does not accept the credential.
fn verified(
    req: &::http::Request<Vec<u8>>,
    signing_name: &'static str,
    served_through: &EmbeddedEmulator,
) -> Result<(), Denied> {
    // The authenticator the router itself is built with, so one credential is verified against
    // one set of keys however it arrives. A process that registered none can accept no
    // credential at all.
    let Some(authenticator) = SigV4Authenticator::minted_credentials() else {
        return Err(ACCESS_DENIED);
    };
    let Some(parts) = signed_parts(req) else {
        return Err(ACCESS_DENIED);
    };
    // The credential store of the emulator serving this request, reached through the
    // framework's own context constructor over the handle this surface holds (see the module
    // docs): the store is vended by an operation context, and a request on a collection's own
    // listener has none of its own.
    let identity = ServiceIdentity::new(SERVICE_SHAPE_ID, signing_name);
    let ctx = OperationContext::new(&parts, &identity, served_through.clone());
    // Against the scope the request DECLARES, which is the scope its signature was computed
    // over (see the module docs): a credential scoped to another signing service is one whose
    // signature can still be checked, and refusing it is the endpoint's own authorization
    // decision rather than this one. A request declaring no scope at all declares nothing to
    // check against, and is checked against the name this address is published under.
    let declared = super::authorization::scoped_for(
        req.headers()
            .get("authorization")
            .and_then(|value| value.to_str().ok()),
        req.uri().query().unwrap_or_default(),
    );
    let scoped_for = declared.as_deref().unwrap_or(signing_name);
    authenticator.verify(&parts, req.body(), scoped_for, ctx.credential_store())
}

/// The request AS IT ARRIVED, in the form the authenticator verifies: its method, its URI and
/// its headers, which are what a signature covers beside the body.
///
/// Rebuilt rather than cloned because the request is borrowed and `http::Request` is not
/// `Clone`; a request this rebuild cannot take apart is one no signature could be checked
/// over, and whose credential is therefore not one this emulator accepts.
fn signed_parts(req: &::http::Request<Vec<u8>>) -> Option<::http::request::Parts> {
    let mut rebuilt = ::http::Request::builder()
        .method(req.method().clone())
        .uri(req.uri().clone());
    for (name, value) in req.headers() {
        rebuilt = rebuilt.header(name, value);
    }
    Some(rebuilt.body(()).ok()?.into_parts().0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A request to a collection's listener carrying `authorization`, with the body and path a
    /// client of this plane sends.
    fn request_presenting(authorization: Option<&str>) -> ::http::Request<Vec<u8>> {
        let mut rebuilt = ::http::Request::builder()
            .method("POST")
            .uri("/catalog-books/_search");
        if let Some(authorization) = authorization {
            rebuilt = rebuilt.header("authorization", authorization);
        }
        rebuilt
            .body(b"{}".to_vec())
            .expect("the request is well formed")
    }

    /// A handle onto an emulator whose request authentication is `enabled`, which is what
    /// decides whether this surface verifies a signature at all.
    fn served_through(enabled: bool) -> EmbeddedEmulator {
        let mut router = ::smithy_server_runtime::MultiServiceRouter::new();
        router.set_request_authentication(enabled);
        EmbeddedEmulator::from_router(router)
    }

    /// RULE: where the emulator serving the request DOES verify signatures, credential material
    /// it does not accept is REFUSED rather than read as the principal its access key id names,
    /// while a request presenting no credential material at all presents none.
    ///
    /// The rows present credential FIELDS rather than real signatures; what a real signature
    /// over this surface earns is driven end to end by
    /// `tests/all/published_endpoint_authentication.rs`.
    #[test]
    fn a_credential_that_does_not_verify_is_refused() {
        let served = served_through(true);
        let own_key = format!(
            "AWS4-HMAC-SHA256 Credential={}/20260101/us-east-1/aoss/aws4_request, \
             SignedHeaders=host, Signature=0",
            SigV4Authenticator::for_this_process().access_key_id
        );
        // (case, what the request presents, whether it presented nothing, whether it is
        // admitted)
        let rows: [(&str, Option<String>, bool, bool); 5] = [
            ("no Authorization header at all", None, true, false),
            (
                "a Basic credential, which is no SigV4 presentation",
                Some("Basic dXNlcjpwYXNz".to_string()),
                true,
                false,
            ),
            (
                "a SigV4 credential naming a key this emulator never minted",
                Some(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/aoss/aws4_request, \
                     SignedHeaders=host, Signature=0"
                        .to_string(),
                ),
                false,
                false,
            ),
            (
                "a SigV4 credential naming another service's scope, for a key never minted",
                Some(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/s3/aws4_request, \
                     SignedHeaders=host, Signature=0"
                        .to_string(),
                ),
                false,
                false,
            ),
            (
                "this emulator's OWN key id, with no signature over this request",
                Some(own_key),
                false,
                false,
            ),
        ];
        for (case, authorization, nothing, admitted) in rows {
            let answered = presented(
                &request_presenting(authorization.as_deref()),
                "aoss",
                Some(&served),
            );
            assert_eq!(
                answered.admitted(),
                admitted,
                "case {case:?}: expected admitted {admitted}, got {answered:?}"
            );
            // A request that presented nothing is the missing-credential class: not admitted,
            // and carrying no refusal of a credential either.
            assert_eq!(
                !answered.admitted() && answered.refusal().is_none(),
                nothing,
                "case {case:?}: expected presented nothing {nothing}, got {answered:?}"
            );
            assert_eq!(
                answered.refusal().is_some(),
                !nothing && !admitted,
                "case {case:?}: expected a refusal for presented credential material this \
                 emulator does not accept, got {answered:?}"
            );
        }
    }

    /// RULE: with nothing verifying a signature in the emulator serving the request, the
    /// credential a request presents is read by the presentation it carries — the front door's
    /// own reading — and a request presenting none presents none.
    #[test]
    fn a_request_is_read_as_the_front_door_reads_it() {
        let served = served_through(false);
        // (case, what the request presents, whether it is admitted)
        let rows: [(&str, Option<&str>, bool); 3] = [
            ("no Authorization header at all", None, false),
            ("a Basic credential", Some("Basic dXNlcjpwYXNz"), false),
            (
                "a SigV4 credential",
                Some(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/aoss/aws4_request, \
                     SignedHeaders=host, Signature=0",
                ),
                true,
            ),
        ];
        for (case, authorization, admitted) in rows {
            let answered = presented(&request_presenting(authorization), "aoss", Some(&served));
            assert_eq!(
                answered.admitted(),
                admitted,
                "case {case:?}: expected admitted {admitted}, got {answered:?}"
            );
            assert!(
                answered.refusal().is_none(),
                "case {case:?}: expected no refusal where nothing checks a signature, got \
                 {answered:?}"
            );
        }
    }
}
