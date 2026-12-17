// SPDX-License-Identifier: CC0-1.0

//! The `Version` of a traffic policy is a LOOKUP KEY, not a field the request shape
//! bounds.
//!
//! A traffic policy version is addressed by `(Id, Version)` on the three operations
//! whose modelled `@http` URI carries both labels — the read, the comment update and
//! the delete (`smithy_query(query="operation",operation="GetTrafficPolicy,\
//! UpdateTrafficPolicyComment,DeleteTrafficPolicy")`) — and Route 53 RESOLVES that
//! address: it looks the policy up, then the version of that policy, and reports what
//! it could not find (`NoSuchTrafficPolicy`, HTTP 404). The version is the half of
//! the address it matches versions against, so a number no version could carry is
//! answered by that lookup rather than refused as a fault of the request's shape,
//! even though `TrafficPolicyVersion` is `@range 1..1000`
//! (`smithy_query(query="shape",shape="TrafficPolicyVersion")`).
//!
//! This is the rule [`super::resource_address`] states, applied to the other
//! composite address of this API; the key-signing key's is its sibling
//! ([`super::key_signing_key_address`]). This seam answers exactly those requests,
//! and only them:
//!
//! * every violation the request earns from the operation's own rules is about the
//!   `Version` label ([`super::resource_address::only_these_paths_are_refused`]) — a
//!   request that ALSO breaks a rule about its policy `Id`, or about anything else,
//!   is a request fault and keeps the refusal the walk states, because the `Id` is
//!   the half of the address resolved FIRST;
//! * and the lookup answers what is missing, read from this service's own store: the
//!   POLICY when the account holds none under that id, otherwise the VERSION. Both
//!   are the sentences the handlers themselves answer with
//!   ([`crate::state::no_such_traffic_policy`] and
//!   [`crate::state::no_such_traffic_policy_version`]), called rather than restated,
//!   so a request answered here and one answered by the handler cannot word the same
//!   missing resource differently.
//!
//! A version outside the modelled range can never match a stored version — a
//! version's number is minted by the create, inside that same range — so the lookup
//! always has something missing to report; if it ever did not, the request is handed
//! on untouched.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use smithy_server_runtime::{ServerHttpProtocol, Service};

use super::resource_address::{label_value, only_these_paths_are_refused, rendered};
use crate::ops::types::shared_types::NoSuchTrafficPolicy;
use crate::state::{no_such_traffic_policy, no_such_traffic_policy_version};

/// The member path the framework states a clause about the `Version` label at: the
/// member name in lowerCamel (`aws_smithy_schema_server::constraints::path::member`).
const VERSION_MEMBER: &str = "version";

/// The labels the modelled `@http` URI of each version-addressed operation spells the
/// two halves of a version's address with.
const ID_LABEL: &str = "{Id}";
const VERSION_LABEL: &str = "{Version}";

/// The refusal the address earns from this store, or `None` when both halves of it
/// resolve — which leaves the request to the walk, and with it the `Version`'s own
/// modelled range.
fn unresolved_address<Eng: Send + Sync + 'static>(
    engine: &Eng,
    id: &str,
    version: &str,
) -> Option<NoSuchTrafficPolicy> {
    // A pure read: nothing here writes to the store.
    let state = crate::state::service_state(engine)?;
    let store = state.lock();
    let Some(policy) = store.traffic_policies.get(id) else {
        return Some(no_such_traffic_policy());
    };
    let held = version
        .parse::<i32>()
        .ok()
        .is_some_and(|number| policy.versions.contains_key(&number));
    (!held).then(no_such_traffic_policy_version)
}

/// Which of the three version-addressed operations a request names. It decides only
/// which input shape the request is walked against and which error channel the answer
/// travels in; the lookup and the sentences are the same for all three.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Addressed {
    Read,
    Update,
    Delete,
}

impl Addressed {
    /// The operation's input schema, which carries its modelled `@http` route and the
    /// positions of the two labels in it.
    fn input_schema(self) -> &'static Schema {
        match self {
            Self::Read => crate::ops::types::GET_TRAFFIC_POLICY_INPUT_SCHEMA,
            Self::Update => crate::ops::types::UPDATE_TRAFFIC_POLICY_COMMENT_INPUT_SCHEMA,
            Self::Delete => crate::ops::types::DELETE_TRAFFIC_POLICY_INPUT_SCHEMA,
        }
    }

    /// Every operation whose modelled route addresses a policy version by both halves
    /// of its address.
    const ALL: [Self; 3] = [Self::Read, Self::Update, Self::Delete];

    /// The one of them `req` addresses, or `None` when it addresses another route.
    fn of(req: &RtRequest) -> Option<Self> {
        Self::ALL.into_iter().find(|addressed| {
            service_common::addresses_modeled_http_route(req, addressed.input_schema())
        })
    }

    /// Whether every violation `req` earns from THIS operation's own rules is about the
    /// version.
    fn only_the_version_is_refused<Eng: Send + Sync + 'static>(
        self,
        protocol: &dyn ServerHttpProtocol,
        req: &RtRequest,
    ) -> bool {
        let version = &[VERSION_MEMBER];
        match self {
            Self::Read => only_these_paths_are_refused::<
                crate::ops::get_traffic_policy::GetTrafficPolicy<Eng>,
            >(protocol, req, version),
            Self::Update => only_these_paths_are_refused::<
                crate::ops::update_traffic_policy_comment::UpdateTrafficPolicyComment<Eng>,
            >(protocol, req, version),
            Self::Delete => only_these_paths_are_refused::<
                crate::ops::delete_traffic_policy::DeleteTrafficPolicy<Eng>,
            >(protocol, req, version),
        }
    }

    /// `not_found` rendered in THIS operation's own error channel.
    fn answered(
        self,
        protocol: &dyn ServerHttpProtocol,
        not_found: NoSuchTrafficPolicy,
    ) -> Option<RtResponse> {
        match self {
            Self::Read => rendered(
                protocol,
                crate::ops::get_traffic_policy::GetTrafficPolicyError::from(
                    crate::ops::get_traffic_policy::GetTrafficPolicyErrorModeled::NoSuchTrafficPolicy(not_found),
                ),
            ),
            Self::Update => rendered(
                protocol,
                crate::ops::update_traffic_policy_comment::UpdateTrafficPolicyCommentError::from(
                    crate::ops::update_traffic_policy_comment::UpdateTrafficPolicyCommentErrorModeled::NoSuchTrafficPolicy(not_found),
                ),
            ),
            Self::Delete => rendered(
                protocol,
                crate::ops::delete_traffic_policy::DeleteTrafficPolicyError::from(
                    crate::ops::delete_traffic_policy::DeleteTrafficPolicyErrorModeled::NoSuchTrafficPolicy(not_found),
                ),
            ),
        }
    }
}

/// The answer `req` gets from the policy-version LOOKUP instead of from the constraint
/// walk, or `None` when `req` is not one of those requests — which is every request of
/// every other operation, every version-addressed request whose own shape the walk has
/// something to say about beyond the version, and every one whose address resolves.
pub fn refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    svc: &dyn Service,
    req: &RtRequest,
) -> Option<RtResponse> {
    let addressed = Addressed::of(req)?;
    let id = label_value(req, addressed.input_schema(), ID_LABEL)?;
    let version = label_value(req, addressed.input_schema(), VERSION_LABEL)?;

    let wire = svc.definition().wire_protocol(req);
    let protocol = wire.protocol();
    if !addressed.only_the_version_is_refused::<Eng>(protocol, req) {
        return None;
    }
    addressed.answered(protocol, unresolved_address(engine, &id, &version)?)
}

#[cfg(test)]
mod tests {
    //! The route match and the two labels, with the whole answer covered end to end by
    //! the crate's integration suite.

    use super::*;
    use aws_smithy_types::body::SdkBody;

    /// A request to `method` `uri` with no body.
    fn request(method: &str, uri: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::empty());
        req.set_method(method).expect("the method must be valid");
        req.set_uri(uri).expect("the uri must be valid");
        req
    }

    /// Each version-addressed route's two labels are read off its own modelled URI; a
    /// request to another route matches none of them.
    #[test]
    fn both_halves_of_a_versions_address_are_read_off_the_route() {
        /// One request: what it is, how it arrives, and the address it names.
        struct Row {
            case: &'static str,
            method: &'static str,
            uri: &'static str,
            address: Option<(&'static str, &'static str)>,
        }

        let rows = [
            Row {
                case: "the read",
                method: "GET",
                uri: "/2013-04-01/trafficpolicy/1a2b3c/3",
                address: Some(("1a2b3c", "3")),
            },
            Row {
                case: "the comment update",
                method: "POST",
                uri: "/2013-04-01/trafficpolicy/1a2b3c/1001",
                address: Some(("1a2b3c", "1001")),
            },
            Row {
                case: "the delete",
                method: "DELETE",
                uri: "/2013-04-01/trafficpolicy/1a2b3c/0",
                address: Some(("1a2b3c", "0")),
            },
            Row {
                case: "the listing of a policy's versions, which addresses no version",
                method: "GET",
                uri: "/2013-04-01/trafficpolicies/1a2b3c/versions",
                address: None,
            },
            Row {
                case: "another operation",
                method: "GET",
                uri: "/2013-04-01/hostedzone/Z1D633PJN98FT9/dnssec",
                address: None,
            },
        ];

        for row in &rows {
            let case = row.case;
            let req = request(row.method, row.uri);
            let read = Addressed::of(&req).and_then(|addressed| {
                let id = label_value(&req, addressed.input_schema(), ID_LABEL)?;
                let version = label_value(&req, addressed.input_schema(), VERSION_LABEL)?;
                Some((id, version))
            });
            let read = read
                .as_ref()
                .map(|(id, version)| (id.as_str(), version.as_str()));
            assert_eq!(
                read, row.address,
                "case {case:?}: expected the address {:?}, got {read:?}",
                row.address
            );
        }
    }
}
