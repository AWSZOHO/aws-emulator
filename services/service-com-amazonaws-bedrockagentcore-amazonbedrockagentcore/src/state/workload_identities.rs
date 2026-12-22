// SPDX-License-Identifier: CC0-1.0

//! Whether the WORKLOAD IDENTITY a token request names is one the CALLER may obtain a token
//! under.
//!
//! A workload identity is created through the AgentCore CONTROL plane
//! (`CreateWorkloadIdentity`) and is "unique within your account", so this plane creates
//! none and resolves what a request names against the component that OWNS it — exactly as a
//! runtime call resolves its agent ([`super::agent_runtimes`]) and a browser call its
//! browser ([`super::browser`]).
//!
//! Two conditions stand between a name and a mint, and they are different answers:
//!
//! * the account holds NO identity under that name. The name is the whole of what a request
//!   carries, and a name no identity of this account is held under is a name that is somebody
//!   else's or nobody's: AWS tells the caller neither which, so one sentence answers both
//!   ([`WORKLOAD_IDENTITY_NOT_THE_CALLERS`]) and it names nothing of the request at all.
//! * the account holds one, but the SERVICE minted it for a resource of its own (an agent
//!   runtime's, a gateway's or a payment manager's create mints the identity that resource
//!   runs under). Such an identity is linked to the service, and only the service obtains its
//!   access token: a caller naming it is refused
//!   ([`WORKLOAD_IDENTITY_LINKED_TO_SERVICE`]) however wide its own grants are.

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control_plane;

/// How AWS refuses a call made for a workload identity the caller's account does not hold.
///
/// A FIXED sentence with no variable part: it neither echoes the name the request carried nor
/// says whether such an identity exists elsewhere, because either would tell the caller
/// something about an account that is not its own.
pub const WORKLOAD_IDENTITY_NOT_THE_CALLERS: &str =
    "Workload Identity does not belong to caller account";

/// How AWS refuses a call made for an identity that is LINKED TO A SERVICE: the identity
/// belongs to the resource the service minted it for, which is what obtains its access token,
/// so no caller does.
///
/// FIXED text as well — the identity is one the caller's own account holds, so there is
/// nothing to withhold, and the sentence still names no part of the request.
pub const WORKLOAD_IDENTITY_LINKED_TO_SERVICE: &str =
    "WorkloadIdentity is linked to a service and cannot retrieve an access token by the caller.";

/// The sentence a call is refused with when the component that owns workload identities
/// cannot be reached, which is this emulator's fault and not the request's.
pub const WORKLOAD_IDENTITY_STORE_UNAVAILABLE: &str =
    "the shared engine does not carry the AgentCore control plane's state";

/// What the workload identity a `workloadName` names is to the CALLER that named it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkloadIdentityStanding {
    /// An identity this account holds and this caller may obtain a token under: one a
    /// caller's own `CreateWorkloadIdentity` created.
    TheCallers,
    /// No identity of this account is held under that name.
    NotTheCallers,
    /// An identity this account holds that the service minted for a resource of its own, so
    /// only the service obtains its access token.
    LinkedToService,
}

/// What the identity `workload_name` is to the caller, read off the component that owns
/// workload identities.
///
/// `None` when that component's store could not be reached at all, which a handler answers
/// with a modelled server error rather than by treating the identity as the caller's: an
/// identity nothing holds is not one a token may be minted for.
#[must_use]
pub fn workload_identity_standing<Eng: Send + Sync + 'static>(
    engine: &Eng,
    workload_name: &str,
) -> Option<WorkloadIdentityStanding> {
    let control = control_plane::state::service_state(engine)?;
    let store = control.lock();
    Some(match store.workload_identities.get(workload_name) {
        None => WorkloadIdentityStanding::NotTheCallers,
        Some(held) if held.service_linked => WorkloadIdentityStanding::LinkedToService,
        Some(_) => WorkloadIdentityStanding::TheCallers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::SystemTime;

    /// An engine whose control plane holds a workload identity under each name in `names`,
    /// linked to the service where the row says so — the second member is what tells a
    /// caller's own `CreateWorkloadIdentity` from the identity a resource's create mints.
    fn engine_holding(names: &[(&str, bool)]) -> Arc<::engine::InMemoryEngine> {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let control = control_plane::state::service_state(&*engine).expect("the control state");
        let mut store = control.lock();
        for (name, service_linked) in names {
            let now = SystemTime::now();
            store.workload_identities.insert(
                (*name).to_string(),
                control_plane::state::WorkloadIdentityRecord {
                    name: (*name).to_string(),
                    workload_identity_arn: super::super::workload_identity_arn("us-east-1", name),
                    allowed_resource_oauth2_return_urls: Vec::new(),
                    service_linked: *service_linked,
                    tags: std::collections::BTreeMap::new(),
                    created_at: now,
                    updated_at: now,
                },
            );
        }
        drop(store);
        engine
    }

    /// RULE: an identity the account holds and nothing linked to a service is the caller's;
    /// one the service minted for a resource of its own is linked to the service; and every
    /// other name — one no create ever used, one differing only in case, one that is a prefix
    /// of a held name — is nobody's as far as this caller is told.
    #[test]
    fn standing_follows_what_the_account_holds_and_who_minted_it() {
        let engine = engine_holding(&[
            ("demo.agent", false),
            ("Agent_0.workload-9", false),
            ("demo.agent-manager-4a7", true),
        ]);

        // (case, the name a request carried, what that name is to the caller)
        let rows: [(&str, &str, WorkloadIdentityStanding); 6] = [
            (
                "a name the account holds, created by the caller",
                "demo.agent",
                WorkloadIdentityStanding::TheCallers,
            ),
            (
                "another name the account holds, created by the caller",
                "Agent_0.workload-9",
                WorkloadIdentityStanding::TheCallers,
            ),
            (
                "the identity a resource's create minted",
                "demo.agent-manager-4a7",
                WorkloadIdentityStanding::LinkedToService,
            ),
            (
                "a name no create ever used",
                "ghost.agent",
                WorkloadIdentityStanding::NotTheCallers,
            ),
            (
                "a name differing only in case",
                "DEMO.AGENT",
                WorkloadIdentityStanding::NotTheCallers,
            ),
            (
                "a prefix of a held name",
                "demo",
                WorkloadIdentityStanding::NotTheCallers,
            ),
        ];
        for (case, name, expected) in rows {
            let standing = workload_identity_standing(&*engine, name);
            assert_eq!(
                standing,
                Some(expected),
                "case {case:?}: expected Some({expected:?}), got {standing:?}"
            );
        }
    }
}
