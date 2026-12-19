// SPDX-License-Identifier: CC0-1.0

//! What AWS Context says when a request addresses a resource this account does not hold.
//!
//! One rule, over every resource KIND the service refuses that way: the modelled 404 names
//! the resource kind it addressed and then the identifier the request carried, after a
//! colon — `<Resource kind> not found: <identifier>` — with the identifier reproduced
//! exactly as sent, whether the member carried a bare id or the ARN form its pattern also
//! accepts. The kind leads and the caller's own value closes the sentence, so one kind is
//! worded no differently from another.
//!
//! The rows below differ along the resource KIND (connection, curation policy), the
//! identifier FORM (bare id, full ARN) and the OPERATION that resolves it. The sibling
//! suites `agent_context_lifecycle.rs`, `agent_context_mapping_resolution.rs` and
//! `connection_publication.rs` assert the same sentence for the agent-context and
//! connection kinds they already drive.

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    CreateAgentContextInput, GetConnectionInput, CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
    GET_CONNECTION_INPUT_SCHEMA,
};

use crate::context_wire::{expected_connection_arn, mapping, Wire};

/// A `CurationPolicyId` satisfying the member's pattern that names nothing.
const ABSENT_CURATION_POLICY: &str = "pol-00000000000000000000000000000000";

/// A `ConnectionIdentifier` satisfying the member's pattern that names nothing.
const ABSENT_CONNECTION: &str = "conn-ffffffffffffffffffffffffffffffff";

/// A curation policy a create names but this account does not hold is the modelled 404 for
/// the CURATION POLICY kind — the third noun the sentence takes, and the one no other suite
/// drives.
#[tokio::test]
async fn a_curation_policy_this_account_does_not_hold_is_not_found() {
    let wire = Wire::new();
    let held = wire.create_connection("a held connection", "my-source").await;

    // The rows differ along the id the caller sent — the sentence closes with that value,
    // whichever of the request's policies the store misses first.
    let rows: &[(&str, Vec<String>, &str)] = &[
        (
            "one unknown policy",
            vec![ABSENT_CURATION_POLICY.to_string()],
            ABSENT_CURATION_POLICY,
        ),
        (
            "an unknown policy ahead of a second",
            vec!["pol-first".to_string(), ABSENT_CURATION_POLICY.to_string()],
            "pol-first",
        ),
    ];

    for (case, policy_ids, offending) in rows {
        let (status, code, message) = wire
            .refused(
                case,
                "CreateAgentContext",
                CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
                &CreateAgentContextInput {
                    connection_mappings: vec![mapping(&held.id)],
                    curation_policy_ids: Some(policy_ids.clone()),
                    ..Default::default()
                },
            )
            .await;
        let expected = format!("Curation policy not found: {offending}");
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (404, "ResourceNotFoundException", expected.as_str()),
            "case {case:?}: expected the modelled 404 stating {expected:?}, got \
             ({status}, {code:?}, {message:?})"
        );
    }
}

/// A read of a connection this account does not hold states the same sentence for the
/// CONNECTION kind, over both identifier forms `ConnectionIdentifier` accepts.
#[tokio::test]
async fn a_read_of_a_connection_this_account_does_not_hold_is_not_found() {
    let wire = Wire::new();
    let rows: &[(&str, String)] = &[
        ("bare id", ABSENT_CONNECTION.to_string()),
        ("full ARN", expected_connection_arn(ABSENT_CONNECTION)),
    ];

    for (case, identifier) in rows {
        let (status, code, message) = wire
            .refused(
                case,
                "GetConnection",
                GET_CONNECTION_INPUT_SCHEMA,
                &GetConnectionInput {
                    connection_id: identifier.clone(),
                },
            )
            .await;
        let expected = format!("Connection not found: {identifier}");
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (404, "ResourceNotFoundException", expected.as_str()),
            "case {case:?}: expected the identifier reproduced as sent in {expected:?}, got \
             ({status}, {code:?}, {message:?})"
        );
    }
}
