// SPDX-License-Identifier: CC0-1.0

//! Which EXCEPTION a request is refused with before any handler runs, and in which ORDER
//! the two pre-handler judgments are made.
//!
//! Two rules, both about the class a client catches rather than about the status:
//!
//! 1. A value whose JSON class the modelled type of its member cannot be read from never
//!    becomes a value at all, so nothing of the operation is reached and the refusal is the
//!    awsJson wire protocol's own: HTTP 400 `SerializationException`, stating under the
//!    capitalized `Message` member the CLASS of value sent and the modelled type it could
//!    not become. A value that WAS read and then broke a rule the model declares keeps this
//!    service's constraint class, `ValidationException`.
//! 2. A listing that takes both a parent resource id and a pagination token judges the
//!    TOKEN first: a token this service never issued is refused for the token whatever else
//!    the request names, so a paginator restarts the listing instead of concluding the
//!    parent is gone. A well-formed token leaves the parent lookup, and every gate behind
//!    it, exactly as it was.
//!
//! Every request goes over the real wire path (`POST /` with
//! `X-Amz-Target: TransferService.<Op>`) through the shared [`crate::harness`], so what is
//! asserted is what an SDK sees.

use serde_json::{json, Value};

use crate::harness::{member_of, Answer, Emulator, UNMINTED_SERVER_ID};

/// The error code the request-deserialization layer refuses with. It names the LAYER, not a
/// shape of this model: the request never became this operation's input.
const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// The error code a value that was READ and then broke a declared rule is refused with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The code a listing refuses a token it did not issue with, for the listings whose model
/// declares it.
const INVALID_NEXT_TOKEN_EXCEPTION: &str = "InvalidNextTokenException";

/// The code `ListFileTransferResults` refuses such a token with: its modelled error list
/// declares no `InvalidNextTokenException`, so the condition travels as this service's
/// general client error (`smithy_query(query="operation",operation="ListFileTransferResults")`).
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";

/// The code a listing answers for a parent resource the store does not hold.
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";

/// The status this service answers that code at — its own, read from the crate under test
/// rather than copied, so a suite cannot pin a status the service no longer answers.
const RESOURCE_NOT_FOUND_STATUS: u16 =
    service_com_amazonaws_transfer_transferservice::state::RESOURCE_NOT_FOUND_HTTP_STATUS;

/// The one fixed text every listing of this service refuses an unissued token with.
const INVALID_NEXT_TOKEN: &str = "Invalid nextToken";

/// A `WorkflowId` satisfying the modelled `len 19..19`, pattern `^w-([a-z0-9]{17})$` that no
/// `CreateWorkflow` ever minted.
const UNMINTED_WORKFLOW_ID: &str = "w-0000000000000dead";

/// A `ConnectorId` satisfying the modelled `len 19..19`, pattern `^c-([0-9a-f]{17})$` that no
/// `CreateConnector` ever minted.
const UNMINTED_CONNECTOR_ID: &str = "c-0000000000000dead";

/// A `TransferId` satisfying the modelled `len 1..512`, pattern `^[0-9a-zA-Z./-]+$` that no
/// transfer ever carried.
const UNSTARTED_TRANSFER_ID: &str = "transfer-0";

/// An `Arn` satisfying the modelled `len 20..1600`, pattern `^arn:\S+$` that names nothing
/// this store holds.
const UNHELD_ARN: &str = "arn:aws:transfer:us-east-1:000000000000:server/s-0000000000000dead";

/// A token this service's paging codec cannot have issued: it emits the hex of a stored key,
/// which is even-length hex decoding to text.
const FORGED_TOKEN: &str = "not-a-token";

/// A token of exactly the form the codec issues — even-length hex that decodes to text — and
/// therefore one the token check accepts, leaving the parent lookup to answer.
const WELL_FORMED_TOKEN: &str = "6162";

/// One request whose body carries a value a member cannot hold: the case, the operation, the
/// body, the code it is refused with, and the sentence the deserialization layer states —
/// `None` where it states none because the constraint layer answered instead.
struct UnreadableCase {
    case: &'static str,
    operation: &'static str,
    body: Value,
    code: &'static str,
    reason: Option<&'static str>,
}

/// RULE 1: a value whose JSON class the modelled type of its member cannot be read from is
/// refused at the DESERIALIZATION layer — HTTP 400 `SerializationException`, with the reason
/// under the capitalized `Message` member naming the class of value sent and the modelled
/// type it could not become — and never as the constraint refusal a value that WAS read and
/// then broke a rule takes.
///
/// The table spans the modelled kinds a top-level member of this service's inputs can be —
/// a string, an enumerated string, an integer, a list and a structure — each sent classes it
/// cannot hold, across three operations; plus the contrasts that pin WHICH layer answered: a
/// value of the right class that breaks a declared rule keeps the constraint class, an
/// absent required member does too, and a body carrying both an unreadable value and a
/// rule-breaking one is this layer's because nothing of it was read.
#[tokio::test]
async fn a_value_its_member_cannot_hold_is_refused_as_a_serialization_failure() {
    let emulator = Emulator::new();

    let cases = vec![
        UnreadableCase {
            case: "a number where the web app reference is a string",
            operation: "DeleteWebAppCustomization",
            body: json!({"WebAppId": 1}),
            code: SERIALIZATION_EXCEPTION,
            reason: Some("NUMBER_VALUE can not be converted to a String"),
        },
        UnreadableCase {
            case: "a flag where the web app reference is a string",
            operation: "DeleteWebAppCustomization",
            body: json!({"WebAppId": true}),
            code: SERIALIZATION_EXCEPTION,
            reason: Some("BOOLEAN_VALUE can not be converted to a String"),
        },
        UnreadableCase {
            case: "a list where the web app reference is a string",
            operation: "DeleteWebAppCustomization",
            body: json!({"WebAppId": ["webapp-0123456789abcdef0"]}),
            code: SERIALIZATION_EXCEPTION,
            reason: Some("ARRAY_VALUE can not be converted to a String"),
        },
        UnreadableCase {
            case: "an object where the web app reference is a string",
            operation: "DeleteWebAppCustomization",
            body: json!({"WebAppId": {"Id": "webapp-0123456789abcdef0"}}),
            code: SERIALIZATION_EXCEPTION,
            reason: Some("OBJECT_VALUE can not be converted to a String"),
        },
        UnreadableCase {
            case: "a string where the page size is an integer",
            operation: "ListSecurityPolicies",
            body: json!({"MaxResults": "10"}),
            code: SERIALIZATION_EXCEPTION,
            reason: Some("STRING_VALUE can not be converted to an Integer"),
        },
        UnreadableCase {
            case: "a fraction where the page size is an integer",
            operation: "ListSecurityPolicies",
            body: json!({"MaxResults": 1.5}),
            code: SERIALIZATION_EXCEPTION,
            reason: Some("NUMBER_VALUE can not be converted to an Integer"),
        },
        UnreadableCase {
            case: "a number where the paging token is a string",
            operation: "ListSecurityPolicies",
            body: json!({"NextToken": 6162}),
            code: SERIALIZATION_EXCEPTION,
            reason: Some("NUMBER_VALUE can not be converted to a String"),
        },
        UnreadableCase {
            // `Domain` is an enumerated type, which IS a string shape on the wire.
            case: "a number where the domain is an enumerated string",
            operation: "CreateServer",
            body: json!({"Domain": 1}),
            code: SERIALIZATION_EXCEPTION,
            reason: Some("NUMBER_VALUE can not be converted to a String"),
        },
        UnreadableCase {
            case: "an object where the tag set is a list",
            operation: "CreateServer",
            body: json!({"Tags": {"Key": "env", "Value": "test"}}),
            code: SERIALIZATION_EXCEPTION,
            reason: Some("OBJECT_VALUE can not be converted to a List"),
        },
        UnreadableCase {
            case: "a scalar where the identity provider details are a structure",
            operation: "CreateServer",
            body: json!({"IdentityProviderDetails": "a directory"}),
            code: SERIALIZATION_EXCEPTION,
            reason: Some("STRING_VALUE can not be converted to a Structure"),
        },
        UnreadableCase {
            case: "an unreadable value beside one that breaks a rule",
            operation: "ListSecurityPolicies",
            body: json!({"MaxResults": "10", "NextToken": FORGED_TOKEN}),
            code: SERIALIZATION_EXCEPTION,
            reason: Some("STRING_VALUE can not be converted to an Integer"),
        },
        UnreadableCase {
            case: "a page size of the right class that breaks its own range",
            operation: "ListSecurityPolicies",
            body: json!({"MaxResults": 0}),
            code: VALIDATION_EXCEPTION,
            reason: None,
        },
        UnreadableCase {
            case: "a web app reference of the right class that breaks its own pattern",
            operation: "DeleteWebAppCustomization",
            body: json!({"WebAppId": "webapp-not-a-web-app-id!"}),
            code: VALIDATION_EXCEPTION,
            reason: None,
        },
        UnreadableCase {
            case: "a required member the request does not carry at all",
            operation: "DeleteWebAppCustomization",
            body: json!({}),
            code: VALIDATION_EXCEPTION,
            reason: None,
        },
    ];

    for row in &cases {
        let UnreadableCase {
            case,
            operation,
            body,
            code,
            reason,
        } = row;
        let answer = emulator.call(operation, body.clone()).await;
        assert_eq!(
            (answer.status, answer.error_code().as_str()),
            (400, *code),
            "case {case:?}: expected a 400 {code}, got {} with body {}",
            answer.status,
            answer.body
        );
        match reason {
            Some(reason) => {
                assert_eq!(
                    member_of(&answer.body, "Message").as_str(),
                    Some(*reason),
                    "case {case:?}: the deserialization layer states its reason under the \
                     capitalized Message member, got {}",
                    answer.body
                );
                assert!(
                    answer.body.get("message").is_none(),
                    "case {case:?}: this class carries no lowercase message member, got {}",
                    answer.body
                );
            }
            None => {
                let message = member_of(&answer.body, "message")
                    .as_str()
                    .unwrap_or_default();
                assert!(
                    message.contains("validation error"),
                    "case {case:?}: a value that was read and then broke a rule keeps the \
                     constraint refusal's envelope, got {}",
                    answer.body
                );
            }
        }
    }

    // Nothing above reached a handler: the refused `CreateServer` bodies persisted no
    // server.
    let listed = emulator.call("ListServers", json!({})).await;
    assert_eq!(
        listed.get("Servers").as_array().map(Vec::len),
        Some(0),
        "a refused create persists nothing, got {}",
        listed.body
    );

    // The same bodies with every value of the class its member holds are served, so the rows
    // above are refused for the CLASS they sent and nothing else.
    let served = emulator
        .call("ListSecurityPolicies", json!({"MaxResults": 1}))
        .await;
    assert_eq!(
        served.status, 200,
        "a request whose values are of the classes their members hold is served, got {} with \
         body {}",
        served.status, served.body
    );
    let server_id = emulator
        .create_server(json!({"Domain": "S3", "Tags": [{"Key": "env", "Value": "test"}]}))
        .await;
    assert!(
        !server_id.is_empty(),
        "a create whose list and enum members carry the classes they hold is served"
    );
}

/// One listing addressed at a parent the store does not hold: the case, the operation, the
/// request members other than `NextToken`, and the code a token the service never issued is
/// refused with.
struct TokenPrecedenceCase {
    case: &'static str,
    operation: &'static str,
    base: Value,
    token_code: &'static str,
}

/// Assert `answer` is the 400 refusal `code` carrying the one fixed token text, with no value
/// of the request echoed back into it.
fn assert_token_refusal(case: &str, answer: &Answer, code: &str) {
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (400, code),
        "case {case:?}: expected a 400 {code}, got {} with body {}",
        answer.status,
        answer.body
    );
    assert_eq!(
        member_of(&answer.body, "Message").as_str(),
        Some(INVALID_NEXT_TOKEN),
        "case {case:?}: expected the one token diagnostic, got {}",
        answer.body
    );
}

/// RULE 2: a listing that takes both a parent resource id and a pagination token judges the
/// TOKEN before it resolves the parent — and before any gate that parent's own configuration
/// opens — so a token this service never issued is refused for the token whatever else the
/// request names; a well-formed token leaves the parent lookup and those gates exactly as
/// they were.
///
/// The rows differ along the operation (the listings of this service that take a parent id,
/// scoped to a server, a workflow, a connector's transfer and a resource ARN) and, for the
/// listing whose parent carries a further gate, along the parent's own configuration — a
/// parent the store does not hold and one it holds but whose identity provider the listing
/// is not served for.
#[tokio::test]
async fn an_unissued_token_is_refused_before_the_parent_is_resolved() {
    let emulator = Emulator::new();

    // A server the store DOES hold, whose identity provider is not the directory-backed one
    // an access grant lives in: the gate behind the `ListAccesses` parent lookup.
    let service_managed_server = emulator.create_server(json!({})).await;

    let cases = vec![
        TokenPrecedenceCase {
            case: "accesses of a server the store does not hold",
            operation: "ListAccesses",
            base: json!({"ServerId": UNMINTED_SERVER_ID}),
            token_code: INVALID_NEXT_TOKEN_EXCEPTION,
        },
        TokenPrecedenceCase {
            case: "accesses of a server whose identity provider holds no groups",
            operation: "ListAccesses",
            base: json!({"ServerId": &service_managed_server}),
            token_code: INVALID_NEXT_TOKEN_EXCEPTION,
        },
        TokenPrecedenceCase {
            case: "users of a server the store does not hold",
            operation: "ListUsers",
            base: json!({"ServerId": UNMINTED_SERVER_ID}),
            token_code: INVALID_NEXT_TOKEN_EXCEPTION,
        },
        TokenPrecedenceCase {
            case: "host keys of a server the store does not hold",
            operation: "ListHostKeys",
            base: json!({"ServerId": UNMINTED_SERVER_ID}),
            token_code: INVALID_NEXT_TOKEN_EXCEPTION,
        },
        TokenPrecedenceCase {
            case: "executions of a workflow the store does not hold",
            operation: "ListExecutions",
            base: json!({"WorkflowId": UNMINTED_WORKFLOW_ID}),
            token_code: INVALID_NEXT_TOKEN_EXCEPTION,
        },
        TokenPrecedenceCase {
            case: "results of a transfer on a connector the store does not hold",
            operation: "ListFileTransferResults",
            base: json!({
                "ConnectorId": UNMINTED_CONNECTOR_ID,
                "TransferId": UNSTARTED_TRANSFER_ID,
            }),
            token_code: INVALID_REQUEST_EXCEPTION,
        },
        TokenPrecedenceCase {
            case: "tags of a resource the store does not hold",
            operation: "ListTagsForResource",
            base: json!({"Arn": UNHELD_ARN}),
            token_code: INVALID_NEXT_TOKEN_EXCEPTION,
        },
    ];

    for row in &cases {
        let TokenPrecedenceCase {
            case,
            operation,
            base,
            token_code,
        } = row;

        let mut forged = base.clone();
        forged["NextToken"] = json!(FORGED_TOKEN);
        let answer = emulator.call(operation, forged).await;
        assert_token_refusal(case, &answer, token_code);
        let stated = member_of(&answer.body, "Message")
            .as_str()
            .unwrap_or_default();
        assert!(
            !stated.contains(FORGED_TOKEN) && !stated.contains(UNMINTED_SERVER_ID),
            "case {case:?}: the token refusal echoes no value of the request, got {stated:?}"
        );

        // The SAME request with a token of the form the codec issues reaches the parent
        // lookup and the gates behind it, so the request is no longer refused for its
        // token.
        let mut well_formed = base.clone();
        well_formed["NextToken"] = json!(WELL_FORMED_TOKEN);
        let answer = emulator.call(operation, well_formed).await;
        assert_ne!(
            answer.error_code(),
            *token_code,
            "case {case:?}: a well-formed token is no longer the refusal, got {}",
            answer.body
        );
    }

    // The two conditions the ordering sits between, each reached with a well-formed token:
    // the parent the store does not hold is a not-found, and the parent it holds but whose
    // identity provider holds no groups is the gate's own refusal.
    let answer = emulator
        .call(
            "ListAccesses",
            json!({"ServerId": UNMINTED_SERVER_ID, "NextToken": WELL_FORMED_TOKEN}),
        )
        .await;
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (RESOURCE_NOT_FOUND_STATUS, RESOURCE_NOT_FOUND_EXCEPTION),
        "a well-formed token leaves the parent lookup as it was, got {} with body {}",
        answer.status,
        answer.body
    );
    let answer = emulator
        .call(
            "ListAccesses",
            json!({"ServerId": &service_managed_server, "NextToken": WELL_FORMED_TOKEN}),
        )
        .await;
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (400, INVALID_REQUEST_EXCEPTION),
        "a well-formed token leaves the provider gate as it was, got {} with body {}",
        answer.status,
        answer.body
    );

    // And a token the service DID hand out still resumes the listing it was issued for.
    let directory_server = emulator.directory_server().await;
    for external_id in ["S-1-0", "S-1-1"] {
        let created = emulator
            .call(
                "CreateAccess",
                json!({
                    "ServerId": &directory_server,
                    "ExternalId": external_id,
                    "Role": crate::harness::ROLE,
                }),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "CreateAccess {external_id}: expected 200, got {} with body {}",
            created.status, created.body
        );
    }
    let first = emulator
        .call(
            "ListAccesses",
            json!({"ServerId": &directory_server, "MaxResults": 1}),
        )
        .await;
    let issued = member_of(&first.body, "NextToken")
        .as_str()
        .unwrap_or_else(|| panic!("the first page issued no NextToken: {}", first.body))
        .to_string();
    let second = emulator
        .call(
            "ListAccesses",
            json!({"ServerId": &directory_server, "NextToken": issued}),
        )
        .await;
    assert_eq!(
        second.status, 200,
        "the token this service issued resumes its listing, got {} with body {}",
        second.status, second.body
    );
}
