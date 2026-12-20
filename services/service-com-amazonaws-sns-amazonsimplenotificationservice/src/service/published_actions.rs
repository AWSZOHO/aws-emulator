// SPDX-License-Identifier: CC0-1.0

//! Which ACTIONS this api publishes, for a caller that has to know before it places a call.
//!
//! An AWS Query api names the operation a request is for in its `Action` field, and the api
//! RESOLVES that name: an `Action` it publishes no operation for names no call at all, which
//! is why such a request is refused `400` `InvalidAction` before anything of it is served
//! ([`super::unresolved_action`]).
//!
//! A caller inside this emulator sometimes has to ask that question WITHOUT placing the call.
//! The API Gateway data plane is one: an `AWS` service integration naming a topic action is
//! performed by this emulator rather than by a signed request from API Gateway, so that plane
//! decides for itself whether the integration's execution role may make the call — and an
//! action this api publishes no operation for is authorized by nothing, because there is no
//! operation for a policy to be about. The plane asks here so the call travels on and is
//! refused BY THIS API in its own words, exactly as AWS resolves the action before it
//! authorizes anything.
//!
//! The answer is this service's own model, read off the one table of its modelled operations
//! ([`super::constraint_refusals`]), so nothing restates the surface.

/// Whether this api publishes an operation named `action`, by the name an AWS Query request
/// states in its `Action` field — the model-derived routing key, compared exactly as the
/// protocol resolves one.
#[must_use]
pub fn publishes_action(action: &str) -> bool {
    super::constraint_refusals::publishes(action)
}

#[cfg(test)]
mod tests {
    use super::publishes_action;

    /// RULE: an action is published exactly when this service's model binds an operation of
    /// that name.
    ///
    /// The rows differ along what the name can be: an operation of this api, another of it
    /// spelled with the model's own capitalisation, an operation of ANOTHER api, a name that
    /// extends a published one, a respelling in another case — the protocol resolves a routing
    /// key exactly — and the empty name.
    #[test]
    fn an_action_is_published_exactly_when_the_model_binds_it() {
        for (case, action, published) in [
            ("an operation of this api", "ListTopics", true),
            ("one whose name the model capitalises", "CreateSMSSandboxPhoneNumber", true),
            ("one of another api", "SendMessage", false),
            ("a name extending a published one", "ListTopicsEverywhere", false),
            ("a published name in another case", "listtopics", false),
            ("the empty name", "", false),
        ] {
            let actual = publishes_action(action);
            assert_eq!(
                actual, published,
                "case {case:?}: expected publishes_action({action:?}) to be {published}, got \
                 {actual}"
            );
        }
    }
}
