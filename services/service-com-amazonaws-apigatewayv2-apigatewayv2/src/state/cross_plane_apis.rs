// SPDX-License-Identifier: CC0-1.0

//! WHICH api an `ApiId` names — this service's own apis, or the REST APIs of the older API
//! Gateway control plane.
//!
//! An `ApiId` is addressed within an ACCOUNT, and an account's apis are held by two control
//! planes: the REST APIs the older one owns (`apigateway:CreateRestApi`, `POST /restapis`) and
//! the HTTP and WebSocket apis this one owns (`CreateApi`, `POST /v2/apis`). A member that
//! REFERENCES an api — the api a custom domain name's mapping routes to, the api a routing
//! rule's `invokeApi` action serves a matched request by — therefore names a resource either
//! plane may hold, and what the reference needs of it is the same either way: whether the
//! account holds it at all, what PROTOCOL TYPE it speaks, and whether it holds the stage the
//! reference names.
//!
//! The other plane's store is reached through its own `state` accessor on the SHARED engine,
//! the way [`super::rest_endpoint`] reads the store that owns REST APIs, and under the same
//! lock order: this service's own store is released before the other plane's is taken, so
//! nothing holds one store while taking another.

use super::*;

use ::service_com_amazonaws_apigateway_backplanecontrolservice::state as rest;

/// The `ProtocolType` of an api of API Gateway's older control plane.
///
/// `ProtocolType` is modelled on this service as `HTTP | WEBSOCKET`, the two protocols an api
/// created HERE speaks; the protocol of an api of that plane is the REST one those values stand
/// beside, which is the word API Gateway names it by in the refusals that distinguish them.
pub const REST_PROTOCOL_TYPE: &str = "REST";

/// What a reference to an api needs to know about it: the protocol it speaks and the stages it
/// holds, read off whichever plane's record the account holds under that identifier.
#[derive(Debug, Clone)]
pub struct ResolvedApi {
    /// `HTTP`, `WEBSOCKET` or [`REST_PROTOCOL_TYPE`].
    pub protocol_type: String,
    /// The `StageName` of every stage of that api.
    pub stages: BTreeSet<String>,
}

impl ResolvedApi {
    /// Whether this api holds the stage `stage` — the stage a mapping or a rule routes to.
    #[must_use]
    pub fn holds_stage(&self, stage: &str) -> bool {
        self.stages.contains(stage)
    }
}

/// The api the account holds under `api_id`, in EITHER control plane, or `None` when neither
/// holds one.
///
/// This service's own apis are resolved first — an id both planes somehow held is this
/// service's own, the store the caller's operation is modelled in — and the other plane's REST
/// APIs after, with this service's store lock released before that one is taken.
///
/// An api of the other plane whose accepted removal is still in flight is NOT resolved here:
/// what that window admits is a reference written by a call racing the delete, which is that
/// plane's own reading of its own members (`rest::rest_api_referenceable`), while a reference
/// this service stores reports the api back to its caller.
pub fn resolved_api<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    api_id: &str,
) -> Option<ResolvedApi> {
    if let Some(own) = super::service_state(engine) {
        let store = own.lock();
        if let Some(api) = store.apis.get(api_id) {
            return Some(ResolvedApi {
                protocol_type: api.protocol_type.clone(),
                stages: api.stages.keys().cloned().collect(),
            });
        }
    }
    let owner = rest::service_state(engine)?;
    let store = owner.lock();
    let rest_api = store.rest_apis.get(api_id)?;
    Some(ResolvedApi {
        protocol_type: REST_PROTOCOL_TYPE.to_string(),
        stages: rest_api.stages.keys().cloned().collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an `ApiId` resolves to the api the ACCOUNT holds under it, whichever control
    /// plane holds that api, carrying the protocol it speaks and the stages it holds; an id
    /// neither plane holds resolves to nothing.
    ///
    /// The rows here span the OTHER plane's records — the apis this service's own store holds
    /// are driven over the wire, where a create mints them
    /// (`tests/all/api_mapping_cross_control_plane.rs`).
    #[test]
    fn an_api_id_resolves_against_the_other_control_plane() {
        let engine = ::engine::InMemoryEngine::new();
        {
            let owner = rest::service_state(&engine).expect("the REST control plane's store");
            let mut store = owner.lock();
            for (api_id, stages) in [
                ("restapi0001", ["live"].as_slice()),
                ("restapi0002", ["live", "beta"].as_slice()),
                ("restapi0003", [].as_slice()),
            ] {
                store.rest_apis.insert(
                    api_id.to_string(),
                    rest::RestApiEntry {
                        id: api_id.to_string(),
                        stages: stages
                            .iter()
                            .map(|stage| ((*stage).to_string(), rest::StageEntry::default()))
                            .collect(),
                        ..rest::RestApiEntry::default()
                    },
                );
            }
        }

        // (case, the id the reference names, the protocol expected, the stage it names, is
        // that stage held?)
        let cases: &[(&str, &str, Option<&str>, &str, bool)] = &[
            (
                "a REST api of the other plane",
                "restapi0001",
                Some(REST_PROTOCOL_TYPE),
                "live",
                true,
            ),
            (
                "a REST api on its second stage",
                "restapi0002",
                Some(REST_PROTOCOL_TYPE),
                "beta",
                true,
            ),
            (
                "a REST api on a stage it does not hold",
                "restapi0001",
                Some(REST_PROTOCOL_TYPE),
                "prod",
                false,
            ),
            (
                "a REST api holding no stage at all",
                "restapi0003",
                Some(REST_PROTOCOL_TYPE),
                "live",
                false,
            ),
            (
                "an id neither plane holds",
                "nosuchapi01",
                None,
                "live",
                false,
            ),
        ];
        for (case, api_id, protocol, stage, holds_stage) in cases {
            let resolved = resolved_api(&engine, api_id);
            assert_eq!(
                resolved
                    .as_ref()
                    .map(|api| api.protocol_type.clone())
                    .as_deref(),
                *protocol,
                "case {case:?}: expected the protocol type {protocol:?}, got {resolved:?}"
            );
            assert_eq!(
                resolved
                    .as_ref()
                    .is_some_and(|api| api.holds_stage(stage)),
                *holds_stage,
                "case {case:?}: expected holding the stage {stage:?} to be {holds_stage}, got \
                 {resolved:?}"
            );
        }
    }
}
