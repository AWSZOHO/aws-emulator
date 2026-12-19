// SPDX-License-Identifier: CC0-1.0

//! What AWS Context says when its boundary refuses a request, over every constraint class
//! the model declares.
//!
//! One rule, stated once and asserted over a table rather than per operation: a clause of
//! the `N validation error(s) detected: ` envelope names the offending MEMBER PATH and the
//! REQUIREMENT that member broke — `Value at '<path>' failed to satisfy constraint: Member
//! must <requirement>` — and NOTHING of the value the request carried. The requirement is
//! what every value of the member has to satisfy, not a report on the one value that did
//! not, so the sentence reads the same whatever a caller submitted: neither the bytes a
//! present member sent nor the `null` an absent member would otherwise be stated with. A
//! `@pattern` requirement is quoted as the expression the member's values must match, with
//! no `^`/`$` wrapping pair.
//!
//! The rows below differ along what that rule generalises over: the constraint CLASS
//! (`@length` either way, `@range` either way, `@required`, `@pattern`, `@uniqueItems`), the
//! member TYPE (string, integer, list), the OPERATION (seven of them, three of which carry
//! the same `maxResults` class at two different bounds) and the member's DEPTH. Every bound
//! a row names is read off the model (`smithy_query(query="operation", …)`), and each is
//! also asserted ON the published bound, where the request is not refused at all.

use bytes::Bytes;

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    CreateConnectionInput, GetCurationProposalInput, ListChangeSetsInput, ListConnectionsInput,
    SearchAgentContextInput, UpdateAgentContextInput, UpdateChangeSetInput,
    CREATE_CONNECTION_INPUT_SCHEMA, GET_CURATION_PROPOSAL_INPUT_SCHEMA,
    LIST_CHANGE_SETS_INPUT_SCHEMA, LIST_CONNECTIONS_INPUT_SCHEMA,
    SEARCH_AGENT_CONTEXT_INPUT_SCHEMA, UPDATE_AGENT_CONTEXT_INPUT_SCHEMA,
    UPDATE_CHANGE_SET_INPUT_SCHEMA,
};

use crate::context_wire::{error_envelope, glue_connection_input, request_body, Wire};

/// An agent context identifier this account could hold: `AgentContextIdentifier` admits
/// `[a-z0-9]+(-[a-z0-9]+)*` with or without the ARN prefix, 1..180 characters.
const AGENT_CONTEXT: &str = "ctx-1";

/// A change set identifier: `ChangeSetId`, `[a-z0-9]+(-[a-z0-9]+)*`, 1..64 characters.
const CHANGE_SET: &str = "cs-1";

/// The error this model declares for an input-constraint refusal
/// (`ValidationException`, `httpError` 400).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// One request, and the one clause this service states for it.
struct Case {
    /// What makes this row its own case, named in every assertion it fails.
    label: &'static str,
    operation: &'static str,
    request: Bytes,
    /// The member path the clause names.
    member: &'static str,
    /// The requirement half of the clause, after `Member must `.
    requirement: &'static str,
    /// Text of the submitted value that must NOT appear anywhere in the message.
    withheld: &'static str,
}

/// A `UpdateAgentContext` request over a valid identifier, with `name` and `description`
/// chosen by the caller.
fn update_agent_context(name: Option<&str>, description: Option<&str>) -> Bytes {
    request_body(
        UPDATE_AGENT_CONTEXT_INPUT_SCHEMA,
        &UpdateAgentContextInput {
            agent_context_id: AGENT_CONTEXT.to_string(),
            name: name.map(str::to_string),
            description: description.map(str::to_string),
            ..Default::default()
        },
    )
}

/// A `SearchAgentContext` request whose every other member is well-formed, asking for
/// `max_results` results.
fn search_agent_context(max_results: i32) -> Bytes {
    request_body(
        SEARCH_AGENT_CONTEXT_INPUT_SCHEMA,
        &SearchAgentContextInput {
            max_results: Some(max_results),
            agent_context_id: AGENT_CONTEXT.to_string(),
            query: "quarterly revenue".to_string(),
            // `SearchAgentContextType` admits [KEYWORD, SEMANTIC, AUTO].
            search_type: "SEMANTIC".to_string(),
            ..Default::default()
        },
    )
}

/// A `ListChangeSets` request whose every other member is well-formed, asking for a page of
/// `max_results`.
fn list_change_sets(max_results: i32) -> Bytes {
    request_body(
        LIST_CHANGE_SETS_INPUT_SCHEMA,
        &ListChangeSetsInput {
            agent_context_id: AGENT_CONTEXT.to_string(),
            // `ChangeSetStatus` admits [DRAFT, PENDING, AUTHORIZED, SUPPRESSED, PUBLISHED,
            // FAILED].
            status: "DRAFT".to_string(),
            max_results: Some(max_results),
            ..Default::default()
        },
    )
}

/// A `ListChangeSets` request that names the agent context and NO `status`: the one request
/// shape the generated input struct cannot express, since it holds that `@required` member
/// as a plain field and therefore always writes it.
fn list_change_sets_without_status() -> Bytes {
    let mut encoder = aws_smithy_cbor::Encoder::new(Vec::new());
    encoder.map(1).str("agentContextId").str(AGENT_CONTEXT);
    Bytes::from(encoder.into_writer())
}

/// An `UpdateChangeSet` request whose every other member is well-formed, naming
/// `change_set_version` as the version it edits.
fn update_change_set(change_set_version: i32) -> Bytes {
    request_body(
        UPDATE_CHANGE_SET_INPUT_SCHEMA,
        &UpdateChangeSetInput {
            change_set_id: CHANGE_SET.to_string(),
            agent_context_id: AGENT_CONTEXT.to_string(),
            change_set_version,
            ..Default::default()
        },
    )
}

/// A `CreateConnection` request for a well-formed Glue source under `name`.
fn create_connection(name: &str) -> Bytes {
    request_body(
        CREATE_CONNECTION_INPUT_SCHEMA,
        &glue_connection_input(name),
    )
}

/// A `CreateConnection` request accepting `acknowledgements`, whose list is
/// `@uniqueItems`.
fn create_connection_acknowledging(acknowledgements: &[&str]) -> Bytes {
    let accepted: Vec<String> = acknowledgements
        .iter()
        .map(|one| (*one).to_string())
        .collect();
    request_body(
        CREATE_CONNECTION_INPUT_SCHEMA,
        &CreateConnectionInput {
            acknowledgements: Some(accepted),
            ..glue_connection_input("context-connection")
        },
    )
}

/// A `ListConnections` request asking for a page of `max_results`.
fn list_connections(max_results: i32) -> Bytes {
    request_body(
        LIST_CONNECTIONS_INPUT_SCHEMA,
        &ListConnectionsInput {
            max_results: Some(max_results),
            ..Default::default()
        },
    )
}

/// A `GetCurationProposal` request for `curation_proposal_id` under a valid agent context.
fn get_curation_proposal(curation_proposal_id: &str) -> Bytes {
    request_body(
        GET_CURATION_PROPOSAL_INPUT_SCHEMA,
        &GetCurationProposalInput {
            agent_context_id: AGENT_CONTEXT.to_string(),
            curation_proposal_id: curation_proposal_id.to_string(),
        },
    )
}

/// A string of `length` copies of `filler`.
fn run_of(filler: char, length: usize) -> String {
    filler.to_string().repeat(length)
}

/// The message of the `ValidationException` `operation` answers `request` with, or `None`
/// when the boundary did not refuse the request as invalid at all.
async fn validation_message(
    wire: &Wire,
    case: &str,
    operation: &str,
    request: Bytes,
) -> Option<String> {
    let (status, body) = wire.call_body(operation, request).await;
    if status != 400 {
        return None;
    }
    let (code, message) = error_envelope(case, &body);
    (code == VALIDATION_EXCEPTION).then_some(message)
}

/// Every constraint class, at every member and operation the model declares one on, is
/// refused with the member path and the requirement and with no trace of the value.
#[tokio::test]
async fn a_clause_names_the_member_and_the_requirement_only() {
    let wire = Wire::new();
    let over_long_description = run_of('d', 1025);
    let over_long_name = run_of('n', 64);
    let over_long_proposal_id = run_of('a', 65);
    let cases = [
        Case {
            // `UpdateAgentContext.description` -> `UserDefinedString` @length(0..1024).
            label: "a description over its length maximum",
            operation: "UpdateAgentContext",
            request: update_agent_context(None, Some(&over_long_description)),
            member: "description",
            requirement: "have length less than or equal to 1024",
            withheld: "dddddddddd",
        },
        Case {
            // `UpdateAgentContext.name` -> `ResourceName` @length(3..63).
            label: "a name below its length minimum, on a nullable member",
            operation: "UpdateAgentContext",
            request: update_agent_context(Some("ab"), None),
            member: "name",
            requirement: "have length greater than or equal to 3",
            withheld: "'ab'",
        },
        Case {
            // `ResourceName` @pattern "^[a-zA-Z][a-zA-Z0-9-]*$" — a pattern the issue's
            // recordings do not cite, quoted by the same rule.
            label: "a name outside its pattern",
            operation: "UpdateAgentContext",
            request: update_agent_context(Some("1nvalid"), None),
            member: "name",
            requirement: "satisfy regular expression pattern: [a-zA-Z][a-zA-Z0-9-]*",
            withheld: "1nvalid",
        },
        Case {
            // `SearchAgentContext.maxResults` @range(1..50).
            label: "a search page size above its range maximum",
            operation: "SearchAgentContext",
            request: search_agent_context(51),
            member: "maxResults",
            requirement: "have value less than or equal to 50",
            withheld: "'51'",
        },
        Case {
            label: "a search page size below its range minimum",
            operation: "SearchAgentContext",
            request: search_agent_context(0),
            member: "maxResults",
            requirement: "have value greater than or equal to 1",
            withheld: "'0'",
        },
        Case {
            // `ListChangeSets.status` -> `ChangeSetStatus`, @required.
            label: "a required member absent from the request",
            operation: "ListChangeSets",
            request: list_change_sets_without_status(),
            member: "status",
            requirement: "not be null",
            withheld: "null at",
        },
        Case {
            // `ListChangeSets.maxResults` -> `MaxResults` @range(1..100): the same class at
            // a different bound and a different operation.
            label: "a change-set page size above its range maximum",
            operation: "ListChangeSets",
            request: list_change_sets(101),
            member: "maxResults",
            requirement: "have value less than or equal to 100",
            withheld: "'101'",
        },
        Case {
            // `UpdateChangeSet.changeSetVersion` -> `ChangeSetVersionInteger` @range(min 1).
            label: "a change-set version below its range minimum",
            operation: "UpdateChangeSet",
            request: update_change_set(0),
            member: "changeSetVersion",
            requirement: "have value greater than or equal to 1",
            withheld: "'0'",
        },
        Case {
            // `CreateConnection.name` -> `ResourceName` @length(3..63), @required.
            label: "a connection name below its length minimum",
            operation: "CreateConnection",
            request: create_connection("ab"),
            member: "name",
            requirement: "have length greater than or equal to 3",
            withheld: "'ab'",
        },
        Case {
            label: "a connection name above its length maximum",
            operation: "CreateConnection",
            request: create_connection(&over_long_name),
            member: "name",
            requirement: "have length less than or equal to 63",
            withheld: "nnnnnnnnnn",
        },
        Case {
            // `CreateConnection.acknowledgements` -> `AcknowledgementList` @uniqueItems: a
            // LIST member, whose clause states no value either.
            label: "an acknowledgement accepted twice",
            operation: "CreateConnection",
            request: create_connection_acknowledging(&["DATA_TRANSFER", "DATA_TRANSFER"]),
            member: "acknowledgements",
            requirement: "have unique values",
            withheld: "DATA_TRANSFER",
        },
        Case {
            // `ListConnections.maxResults` -> `MaxResults` @range(1..100).
            label: "a connection page size above its range maximum",
            operation: "ListConnections",
            request: list_connections(101),
            member: "maxResults",
            requirement: "have value less than or equal to 100",
            withheld: "'101'",
        },
        Case {
            label: "a connection page size below its range minimum",
            operation: "ListConnections",
            request: list_connections(0),
            member: "maxResults",
            requirement: "have value greater than or equal to 1",
            withheld: "'0'",
        },
        Case {
            // `GetCurationProposal.curationProposalId` -> `CurationProposalId`
            // @pattern "^[a-z0-9]+(-[a-z0-9]+)*$".
            label: "a curation proposal id outside its pattern",
            operation: "GetCurationProposal",
            request: get_curation_proposal("CP_UPPER"),
            member: "curationProposalId",
            requirement: "satisfy regular expression pattern: [a-z0-9]+(-[a-z0-9]+)*",
            withheld: "CP_UPPER",
        },
        Case {
            // `CurationProposalId` @length(1..64).
            label: "a curation proposal id above its length maximum",
            operation: "GetCurationProposal",
            request: get_curation_proposal(&over_long_proposal_id),
            member: "curationProposalId",
            requirement: "have length less than or equal to 64",
            withheld: "aaaaaaaaaa",
        },
    ];

    for case in cases {
        let expected = format!(
            "1 validation error detected: Value at '{}' failed to satisfy constraint: Member \
             must {}",
            case.member, case.requirement
        );
        let actual = validation_message(&wire, case.label, case.operation, case.request.clone())
            .await
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: expected {} to refuse the request with {VALIDATION_EXCEPTION}",
                    case.label, case.operation
                )
            });
        assert_eq!(
            actual, expected,
            "case {:?}: expected {expected:?}, got {actual:?}",
            case.label
        );
        assert!(
            !actual.contains(case.withheld),
            "case {:?}: expected no trace of {:?} in the clause, got {actual:?}",
            case.label,
            case.withheld
        );
        assert!(
            !actual.contains('^') && !actual.contains('$'),
            "case {:?}: expected no anchor in the clause, got {actual:?}",
            case.label
        );
    }
}

/// The PUBLISHED bound of each constraint the table above steps past is accepted: the rows
/// above refuse one past the bound, and these are the bound itself, so neither bound is off
/// by one.
#[tokio::test]
async fn a_value_on_the_published_bound_is_not_refused() {
    let wire = Wire::new();
    let longest_description = run_of('d', 1024);
    let longest_name = run_of('n', 63);
    let longest_proposal_id = run_of('a', 64);
    let cases: [(&str, &str, Bytes); 10] = [
        (
            "a description of exactly 1024 characters",
            "UpdateAgentContext",
            update_agent_context(None, Some(&longest_description)),
        ),
        (
            "a name of exactly 3 characters",
            "UpdateAgentContext",
            update_agent_context(Some("abc"), None),
        ),
        (
            "a search page size of exactly 50",
            "SearchAgentContext",
            search_agent_context(50),
        ),
        (
            "a search page size of exactly 1",
            "SearchAgentContext",
            search_agent_context(1),
        ),
        (
            "a change-set page size of exactly 100",
            "ListChangeSets",
            list_change_sets(100),
        ),
        (
            "a change-set version of exactly 1",
            "UpdateChangeSet",
            update_change_set(1),
        ),
        (
            "a connection name of exactly 63 characters",
            "CreateConnection",
            create_connection(&longest_name),
        ),
        (
            "a connection page size of exactly 100",
            "ListConnections",
            list_connections(100),
        ),
        (
            "a curation proposal id of exactly 64 characters",
            "GetCurationProposal",
            get_curation_proposal(&longest_proposal_id),
        ),
        (
            "a curation proposal id of exactly 1 character",
            "GetCurationProposal",
            get_curation_proposal("a"),
        ),
    ];

    for (label, operation, request) in cases {
        let refused = validation_message(&wire, label, operation, request).await;
        assert_eq!(
            refused, None,
            "case {label:?}: expected {operation} not to refuse the value as invalid, got {refused:?}"
        );
    }
}

/// A request breaking two constraints is one envelope over two clauses, each withholding its
/// own value: the rule holds per CLAUSE and not per message.
#[tokio::test]
async fn every_clause_of_a_multi_violation_refusal_withholds_its_value() {
    let wire = Wire::new();
    let label = "a short name beside a repeated acknowledgement";
    let request = request_body(
        CREATE_CONNECTION_INPUT_SCHEMA,
        &CreateConnectionInput {
            acknowledgements: Some(vec![
                "DATA_TRANSFER".to_string(),
                "DATA_TRANSFER".to_string(),
            ]),
            ..glue_connection_input("ab")
        },
    );
    let actual = validation_message(&wire, label, "CreateConnection", request)
        .await
        .expect("two broken constraints are one validation refusal");

    assert!(
        actual.starts_with("2 validation errors detected: "),
        "case {label:?}: expected the two-error envelope, got {actual:?}"
    );
    for clause in [
        "Value at 'name' failed to satisfy constraint: Member must have length greater than or \
         equal to 3",
        "Value at 'acknowledgements' failed to satisfy constraint: Member must have unique values",
    ] {
        assert!(
            actual.contains(clause),
            "case {label:?}: expected the clause {clause:?}, got {actual:?}"
        );
    }
    for withheld in ["'ab'", "DATA_TRANSFER"] {
        assert!(
            !actual.contains(withheld),
            "case {label:?}: expected no trace of {withheld:?}, got {actual:?}"
        );
    }
}
