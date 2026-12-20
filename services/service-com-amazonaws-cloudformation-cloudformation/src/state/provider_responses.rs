// SPDX-License-Identifier: CC0-1.0

//! Receiving a custom resource provider's answer: the one write the published `ResponseURL`
//! performs on this store.
//!
//! ## The rule this module implements
//!
//! A custom resource is held at its `*_IN_PROGRESS` status until the provider its
//! `ServiceToken` names answers the request CloudFormation sent it
//! ([`super::provisioning::custom_resource`]). That answer arrives at the request's
//! `ResponseURL`, which this emulator publishes and serves
//! ([`crate::service::custom_resource_plane`]) — so the one thing the plane does to this
//! store is record the answer against the WAIT it answers.
//!
//! The wait is the resource's own stabilisation barrier
//! ([`super::stabilising::StabilisationBarrier`]), which carries the request it was opened
//! for: an answer is RECORDED only against a barrier still waiting for THAT request, so a
//! write naming a request this emulator never sent, one whose answer has already been
//! acted on, or one belonging to an operation that has concluded, changes nothing. The
//! write itself is still accepted — the published URL is the target a pre-signed `PUT`
//! goes to, which is [`crate::service::custom_resource_plane`]'s own rule; what this
//! module decides is whether the answer CONCLUDES anything. What a recorded answer then
//! does to the resource —
//! the `PhysicalResourceId` it is known by, the `Data` `Fn::GetAtt` resolves against, and
//! the `Delete` a replacement owes for the resource it replaced — is
//! [`super::provisioning::advance_stabilisations`]'s, which is the one place that can make
//! the calls a conclusion owes.
//!
//! ## An answer that arrives before the wait is written down
//!
//! The protocol is ASYNCHRONOUS in both directions: the request is handed to the provider
//! while the deployment walk is still going, and the provider may answer the moment it has
//! it — before that walk has reported back what it is waiting for
//! ([`super::stack::StoredStack::record_stabilisations`] is where a walk writes its barriers
//! down, which is after every resource of the operation has been asked for). So an answer can
//! reach this store while no barrier of the stack carries its request yet, and an answer
//! dropped then is an answer the resource never gets: the wait is opened straight afterwards
//! and runs to its deadline with nothing to release it.
//!
//! Such an answer is HELD against the request it names ([`HeldResponse`]) and taken by the
//! barrier for that request as it is written down. The signature travels with it: the
//! published `ResponseURL` is not in this store yet when the write arrives, so the comparison
//! the plane makes for an awaited request is made HERE instead, against the URL the barrier
//! carries — an answer presenting any other signature is no answer to that request and
//! releases nothing. What is held is bounded ([`MAX_HELD_RESPONSES`] per stack), because what
//! arrives at this plane is not this emulator's to size.

use super::provisioning::custom_resource::{
    presented_signature, ProviderRequest, ProviderResponse, ResponseTarget,
};
use super::stack::StoredStack;
use super::ComAmazonawsCloudformationCloudformationState;

/// How a write to a published `ResponseURL` was answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseOutcome {
    /// The answer is recorded against the request it answers, and the resource's wait is
    /// released by the next caller that asks.
    Recorded,
    /// The answer is HELD for a request whose wait this store does not carry YET: the
    /// deployment that sent the request has not written its barriers down. It concludes
    /// nothing now and is taken by that barrier as it is opened.
    Held,
    /// The URL names no request this emulator is waiting for an answer to: it was never
    /// sent, it has already been answered, or the stack operation that sent it has
    /// concluded.
    NoSuchRequest,
}

/// One answer that arrived for a request no barrier of its stack carried yet.
///
/// Identified exactly as the published URL identifies the write: the resource it is about and
/// the request it answers, with the signature it was presented under — which is what the
/// barrier for that request holds it to ([`StoredStack::take_held_provider_response`]).
#[derive(Debug, Clone)]
pub struct HeldResponse {
    /// The `LogicalResourceId` the write named.
    logical_resource_id: String,
    /// The `RequestId` the write answers.
    request_id: String,
    /// The `X-Amz-Signature` the write presented, or `None` for a write presenting none.
    signature: Option<String>,
    /// The answer itself.
    response: ProviderResponse,
}

/// The most answers one stack holds for waits it has not written down yet.
///
/// An EMULATOR-CHOSEN ceiling: every entry comes from a write to this plane, so the size of
/// what is held is decided here and not by whoever writes. One deployment walk opens one wait
/// per custom resource, and a stack past this many answers in flight has had the oldest of
/// them dropped — the same answer a store that held none gave for all of them.
const MAX_HELD_RESPONSES: usize = 32;

impl StoredStack {
    /// Hold one answer for a request this stack has no barrier for yet.
    ///
    /// The FIRST answer to a request is the one the resource is concluded on, so an answer
    /// already held for the same request is kept and a second write adds nothing.
    pub(super) fn hold_provider_response(
        &mut self,
        target: &ResponseTarget,
        signature: Option<&str>,
        response: ProviderResponse,
    ) {
        if self.held_provider_responses.iter().any(|held| {
            held.logical_resource_id == target.logical_resource_id
                && held.request_id == target.request_id
        }) {
            return;
        }
        if self.held_provider_responses.len() >= MAX_HELD_RESPONSES {
            self.held_provider_responses.remove(0);
        }
        self.held_provider_responses.push(HeldResponse {
            logical_resource_id: target.logical_resource_id.clone(),
            request_id: target.request_id.clone(),
            signature: signature.map(str::to_string),
            response,
        });
    }

    /// The answer held for `request`, for the barrier being opened for it — taken off the
    /// hold, because one answer concludes one wait.
    ///
    /// The answer is given to that barrier only where it was presented under the signature
    /// the request's own `ResponseURL` carries: the published URL authorises ONE write, and
    /// this is where that comparison can be made for an answer that arrived before the URL
    /// reached this store. A write presenting another signature answered no request of this
    /// emulator's, so it is dropped here rather than held for a barrier that will never take
    /// it.
    pub(super) fn take_held_provider_response(
        &mut self,
        logical_id: &str,
        request: &ProviderRequest,
    ) -> Option<ProviderResponse> {
        let at = self.held_provider_responses.iter().position(|held| {
            held.logical_resource_id == logical_id && held.request_id == request.request_id
        })?;
        let held = self.held_provider_responses.remove(at);
        let published = request.response_url.split('?').nth(1).unwrap_or_default();
        (held.signature.as_deref() == presented_signature(published)).then_some(held.response)
    }
}

impl ComAmazonawsCloudformationCloudformationState {
    /// The `ResponseURL` this emulator published for the request `target` names, or `None`
    /// when it is waiting for no such answer.
    ///
    /// What the plane holds an arriving write to: the published URL is the ONE address that
    /// request's answer was asked for at, so a write presenting another signature — or none —
    /// is a write to an address this service did not hand out. A target no barrier awaits has
    /// no published URL, and such a write is accepted and recorded against nothing, exactly
    /// as a pre-signed `PUT` to a concluded operation's URL is.
    pub fn awaited_response_url(&self, region: &str, target: &ResponseTarget) -> Option<String> {
        let stack = self.resolve(region, &target.stack_id)?;
        stack.stabilisations.iter().find_map(|barrier| {
            let request = barrier.provider_request.as_ref()?;
            (!barrier.released()
                && barrier.logical_id == target.logical_resource_id
                && request.request_id == target.request_id)
                .then(|| request.response_url.clone())
        })
    }

    /// Record one custom resource provider's answer against the request it answers.
    ///
    /// Addressed exactly as the published URL addresses it: the stack, the logical resource
    /// and the request id must all name one barrier of that stack that is still waiting —
    /// a wait already released has had its answer acted on, and recording a second one
    /// would change a resource the operation has finished with.
    ///
    /// An answer for a request whose wait this store does not carry YET is HELD instead of
    /// dropped: the deployment that sent the request writes its barriers down when its walk
    /// ends, which can be after the provider has answered, and the barrier takes the held
    /// answer as it is opened. `signature` is the `X-Amz-Signature` the write presented, which
    /// is what such an answer is held to then.
    pub fn record_provider_response(
        &mut self,
        region: &str,
        target: &ResponseTarget,
        response: ProviderResponse,
        signature: Option<&str>,
    ) -> ResponseOutcome {
        let Some(stack) = self.resolve_mut(region, &target.stack_id) else {
            return ResponseOutcome::NoSuchRequest;
        };
        let Some(barrier) = stack.stabilisations.iter_mut().find(|barrier| {
            !barrier.released()
                // A request that already has an answer is not awaiting one: the FIRST answer
                // is the one the resource is concluded on, so a second write to the same URL
                // cannot change a resource the operation has already been told about.
                && barrier.provider_response.is_none()
                && barrier.logical_id == target.logical_resource_id
                && barrier
                    .provider_request
                    .as_ref()
                    .is_some_and(|request| request.request_id == target.request_id)
        }) else {
            // No wait of this stack carries the request — which is either an answer that has
            // come BEFORE the wait was written down, or a write about a request this
            // emulator is not waiting for an answer to at all. The two cannot be told apart
            // here, so the answer is held: one is taken by the barrier for its request as
            // that barrier is opened, and the other is taken by nothing and falls off the
            // bounded hold.
            stack.hold_provider_response(target, signature, response);
            return ResponseOutcome::Held;
        };
        barrier.provider_response = Some(response);
        ResponseOutcome::Recorded
    }
}

#[cfg(test)]
#[path = "provider_responses/tests.rs"]
mod tests;
