// SPDX-License-Identifier: CC0-1.0

//! WHICH resource a refusal names when the request addresses one the service does not hold.
//!
//! RULE under test: an operation addressed at a resource of this service resolves THAT
//! resource against this service's own state — the outermost one first, where the request
//! addresses one inside another — before it resolves any OTHER resource the request
//! references (the log group a structured logging destination names, the API an
//! `API_GATEWAY` identity provider's invocation role has to be able to invoke, the profiles
//! an agreement combines) and before it inspects the MATERIAL the request supplies for it
//! (the private host key, the SSH public key) — so an identifier the store does not hold is
//! refused as the resource that is MISSING (`ResourceNotFoundException`, carrying the
//! `Message` fixed for that kind of resource, the identifier the request sent in `Resource`
//! and the kind in `ResourceType`, all three of which the model requires) rather than for a
//! reference the service would never have needed to look up, or for a value it would never
//! have needed to read. A reference the request makes, and material it carries, are still
//! resolved and still refused once the addressed resource is there.
//!
//! A CREATE addresses nothing of this state — the identifier is the service's to mint — so
//! the same precedence puts the material it was handed first there too: `CreateServer` reads
//! the host key it was given before it judges the configuration that server would have, the
//! order `UpdateServer` already reads the same material in.
//!
//! The rows differ along what the rule generalises over: which other resource the request
//! references (a log group, an API-invoking role, a profile), which material it supplies and
//! how that material is wrong, how many references it makes at once, the member that carries
//! the reference, the identifier the request addresses (two values no create minted), the
//! operation (`UpdateServer`, `UpdateAgreement`, `ImportHostKey`, `ImportSshPublicKey`,
//! `DescribeExecution`, `CreateServer`), and the kind of resource addressed (a server, a user,
//! an agreement, a workflow, one run of a workflow).
//!
//! CloudWatch Logs is mounted beside this service, because a destination is resolved by
//! ASKING that service: an emulator assembled without it establishes nothing about a log
//! group and so refuses nothing. Every call goes over the real wire path through the shared
//! [`crate::harness`].
//!
//! No emulated data plane uploads a file, so nothing but a seed starts a workflow run: the
//! one execution record a row reads against is SEEDED into the store the handlers read
//! ([`crate::harness::Emulator::store`]), exactly as [`crate::workflow_execution_listing`]
//! seeds the records its listing projects, while the workflow itself goes over the wire.

use serde_json::{json, Value};
use service_com_amazonaws_transfer_transferservice::state as st;

use crate::harness::{
    generated_host_key, member_of, Answer, Emulator, ACCOUNT, REGION, ROLE, UNMINTED_SERVER_ID,
};

/// A second `ServerId` satisfying the modelled `len 19..19`, pattern `^s-([0-9a-f]{17})$`
/// that no `CreateServer` minted either, so a row can show `Resource` carrying the
/// identifier THIS request sent.
const OTHER_UNMINTED_SERVER_ID: &str = "s-5f3a9c2e0d1b7a6c4";

/// An `AgreementId` satisfying the modelled `len 19..19`, pattern `^a-([0-9a-f]{17})$` that
/// no `CreateAgreement` minted.
const UNMINTED_AGREEMENT_ID: &str = "a-0000000000000beef";

/// A `ProfileId` satisfying the modelled `len 19..19`, pattern `^p-([0-9a-f]{17})$` that no
/// `CreateProfile` minted.
const UNMINTED_PROFILE_ID: &str = "p-0000000000000f00d";

/// Two `WorkflowId`s satisfying the modelled `len 19..19`, pattern `^w-([a-z0-9]{17})$` that
/// no `CreateWorkflow` minted.
const UNMINTED_WORKFLOW_ID: &str = "w-0000000000000dead";
const OTHER_UNMINTED_WORKFLOW_ID: &str = "w-1a2b3c4d5e6f70809";

/// Two `ExecutionId`s satisfying the modelled `len 36..36` UUID pattern
/// `^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$`: the run
/// a row seeds, and one nothing started.
const HELD_EXECUTION_ID: &str = "00000001-1111-4222-8333-000000000001";
const UNSTARTED_EXECUTION_ID: &str = "0000beef-1111-4222-8333-00000000beef";

/// An `SshPublicKeyBody` INSIDE the member's modelled `@pattern`
/// (`^\s*(ssh|ecdsa)-[a-z0-9-]+[ \t]+(([A-Za-z0-9+/]{4})*([A-Za-z0-9+/]{1,3})?(={0,3})?)(\s*|[ \t]+[\S \t]*\s*)$`,
/// so the boundary validator admits it) naming an algorithm this service does not accept —
/// which is the handler's own refusal, the one a row shows the addressed resource reported
/// ahead of.
const UNSUPPORTED_SSH_KEY: &str = "ssh-dss AAAAB3NzaC1kc3MAAACBAJ==";

/// A structured logging destination naming a log group CloudWatch Logs holds none of, in the
/// form `StructuredLogDestinations`' model doc states:
/// `arn:partition:logs:region-name:amazon-account-id:log-group:log-group-name:*`.
fn absent_destination(group: &str) -> String {
    format!("arn:aws:logs:{REGION}:{ACCOUNT}:log-group:{group}:*")
}

/// Assert `answer` is the not-found refusal for the `kind` of resource `resource` names: the
/// fixed `Message` for that kind, the identifier the request sent in `Resource`, and the kind
/// in `ResourceType`.
fn assert_not_found(case: &str, answer: &Answer, message: &str, resource: &str, kind: &str) {
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (400, "ResourceNotFoundException"),
        "case {case:?}: expected 400 ResourceNotFoundException, got {} with body {}",
        answer.status,
        answer.body
    );
    for (member, expected) in [
        ("Message", message),
        ("Resource", resource),
        ("ResourceType", kind),
    ] {
        let actual = member_of(&answer.body, member)
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {member} {expected:?}, got {actual:?} in body {}",
            answer.body
        );
    }
}

/// The text a refused structured logging destination is reported with: the service's fixed
/// sentence for the condition, with the destination the request carried as its one variable
/// part.
fn destination_not_found_message(destination: &str) -> String {
    format!("Unable to create logging. Log destination resource {destination} was not found")
}

/// RULE: `UpdateServer` resolves the server it addresses before any reference the request
/// makes, so a `ServerId` the store does not hold is reported as the missing SERVER whatever
/// else the request carries.
#[tokio::test]
async fn an_update_of_an_unheld_server_reports_the_server_whatever_else_it_carries() {
    // (case, the request, the server id it addresses)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a logging destination naming a log group nothing holds",
            json!({
                "ServerId": UNMINTED_SERVER_ID,
                "LoggingRole": ROLE,
                "StructuredLogDestinations": [absent_destination("/aws/transfer/absent")],
            }),
            UNMINTED_SERVER_ID,
        ),
        (
            "another server identifier nothing minted, and another absent group",
            json!({
                "ServerId": OTHER_UNMINTED_SERVER_ID,
                "StructuredLogDestinations": [absent_destination("sftp/transfer")],
            }),
            OTHER_UNMINTED_SERVER_ID,
        ),
        (
            "host key material the service cannot read",
            json!({"ServerId": UNMINTED_SERVER_ID, "HostKey": "not a private key at all"}),
            UNMINTED_SERVER_ID,
        ),
        (
            "an API_GATEWAY provider whose invocation role the account does not hold",
            json!({
                "ServerId": UNMINTED_SERVER_ID,
                "IdentityProviderType": "API_GATEWAY",
                "IdentityProviderDetails": {
                    "Url": "https://api.example.com/prod",
                    "InvocationRole": ROLE,
                },
            }),
            UNMINTED_SERVER_ID,
        ),
        (
            "every one of those references at once",
            json!({
                "ServerId": UNMINTED_SERVER_ID,
                "LoggingRole": ROLE,
                "StructuredLogDestinations": [absent_destination("/aws/transfer/absent")],
                "HostKey": "not a private key at all",
                "IdentityProviderType": "API_GATEWAY",
                "IdentityProviderDetails": {
                    "Url": "https://api.example.com/prod",
                    "InvocationRole": ROLE,
                },
            }),
            UNMINTED_SERVER_ID,
        ),
        (
            "no reference at all: the same refusal",
            json!({"ServerId": UNMINTED_SERVER_ID}),
            UNMINTED_SERVER_ID,
        ),
    ];

    for (case, request, addressed) in rows {
        let emulator = Emulator::with_logs();
        let answer = emulator.call("UpdateServer", request).await;
        assert_not_found(case, &answer, "Unknown server", addressed, "Server");
    }
}

/// RULE, the other half: a reference the request makes is still resolved once the addressed
/// server IS there, so nothing about the precedence drops the reference's own refusal.
#[tokio::test]
async fn an_update_of_a_held_server_still_resolves_the_references_it_carries() {
    let emulator = Emulator::with_logs();
    let server_id = emulator.create_server(json!({})).await;

    let destination = absent_destination("/aws/transfer/absent");
    let case = "a held server pointed at a log group nothing holds";
    let answer = emulator
        .call(
            "UpdateServer",
            json!({
                "ServerId": &server_id,
                "LoggingRole": ROLE,
                "StructuredLogDestinations": [&destination],
            }),
        )
        .await;
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (400, "InvalidRequestException"),
        "case {case:?}: expected 400 InvalidRequestException, got {} with body {}",
        answer.status,
        answer.body
    );
    let expected = destination_not_found_message(&destination);
    let actual = member_of(&answer.body, "Message")
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        actual, expected,
        "case {case:?}: expected the Message {expected:?}, got {actual:?}"
    );

    let case = "a held server given host key material the service cannot read";
    let answer = emulator
        .call(
            "UpdateServer",
            json!({"ServerId": &server_id, "HostKey": "not a private key at all"}),
        )
        .await;
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (400, "InvalidRequestException"),
        "case {case:?}: expected 400 InvalidRequestException, got {} with body {}",
        answer.status,
        answer.body
    );

    // The refused updates wrote nothing: the server still carries no logging configuration.
    let described = emulator
        .call("DescribeServer", json!({"ServerId": &server_id}))
        .await;
    assert_eq!(
        described.status, 200,
        "expected DescribeServer 200, got {} with body {}",
        described.status, described.body
    );
    let server = described.get("Server");
    for member in ["LoggingRole", "StructuredLogDestinations"] {
        assert_eq!(
            member_of(server, member),
            &Value::Null,
            "expected the refused updates to leave {member} unconfigured, got {server}"
        );
    }
}

/// RULE, on another resource kind and another operation: `UpdateAgreement` resolves the
/// agreement it addresses before the profiles the request references, so a
/// `(ServerId, AgreementId)` the store does not hold is reported as the missing AGREEMENT
/// even when the request also names a profile nothing holds.
#[tokio::test]
async fn an_update_of_an_unheld_agreement_reports_the_agreement_not_its_profiles() {
    let emulator = Emulator::new();

    // (case, the request)
    let rows: Vec<(&str, Value)> = vec![
        (
            "an unresolvable local profile beside an agreement nothing created",
            json!({
                "ServerId": UNMINTED_SERVER_ID,
                "AgreementId": UNMINTED_AGREEMENT_ID,
                "LocalProfileId": UNMINTED_PROFILE_ID,
            }),
        ),
        (
            "an unresolvable partner profile, on another server nothing minted",
            json!({
                "ServerId": OTHER_UNMINTED_SERVER_ID,
                "AgreementId": UNMINTED_AGREEMENT_ID,
                "PartnerProfileId": UNMINTED_PROFILE_ID,
            }),
        ),
        (
            "no profile at all: the same refusal",
            json!({
                "ServerId": UNMINTED_SERVER_ID,
                "AgreementId": UNMINTED_AGREEMENT_ID,
            }),
        ),
    ];

    for (case, request) in rows {
        let answer = emulator.call("UpdateAgreement", request).await;
        assert_not_found(
            case,
            &answer,
            "Unknown agreement",
            UNMINTED_AGREEMENT_ID,
            "Agreement",
        );
    }
}

/// RULE, on the imports: an operation addressed at a stored resource resolves that resource
/// before it inspects the MATERIAL the request supplies for it, so a request that is wrong
/// in both ways is reported as the missing resource — the retryable class a client can act
/// on — rather than as malformed material.
///
/// The rows differ along the operation (`ImportHostKey`, `ImportSshPublicKey`), the kind of
/// material supplied (a private host key, an SSH public key), how the material is wrong
/// (prose that is no key at all, an empty body, a key body of an algorithm this service does
/// not accept), and the identifier the request addresses (two values no create minted).
#[tokio::test]
async fn an_import_against_an_unheld_server_reports_the_server_not_the_material() {
    let emulator = Emulator::new();

    // (case, the operation, the request, the server id it addresses)
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "host key material that is no private key at all",
            "ImportHostKey",
            json!({"ServerId": UNMINTED_SERVER_ID, "HostKeyBody": "not a private key at all"}),
            UNMINTED_SERVER_ID,
        ),
        (
            "an empty host key body, on another server nothing minted",
            "ImportHostKey",
            json!({"ServerId": OTHER_UNMINTED_SERVER_ID, "HostKeyBody": ""}),
            OTHER_UNMINTED_SERVER_ID,
        ),
        (
            "host key material beside a description and tags: the same refusal",
            "ImportHostKey",
            json!({
                "ServerId": UNMINTED_SERVER_ID,
                "HostKeyBody": "-----BEGIN PRIVATE KEY-----\nnot base64\n",
                "Description": "rotation candidate",
                "Tags": [{"Key": "owner", "Value": "platform"}],
            }),
            UNMINTED_SERVER_ID,
        ),
        (
            "readable host key material: still the missing server",
            "ImportHostKey",
            json!({"ServerId": UNMINTED_SERVER_ID, "HostKeyBody": generated_host_key().0}),
            UNMINTED_SERVER_ID,
        ),
        (
            "an SSH public key body of an algorithm this service does not accept",
            "ImportSshPublicKey",
            json!({
                "ServerId": UNMINTED_SERVER_ID,
                "UserName": "alice",
                "SshPublicKeyBody": UNSUPPORTED_SSH_KEY,
            }),
            UNMINTED_SERVER_ID,
        ),
        (
            "an SSH public key body carrying no material, on the other unminted server",
            "ImportSshPublicKey",
            json!({
                "ServerId": OTHER_UNMINTED_SERVER_ID,
                "UserName": "alice",
                "SshPublicKeyBody": "ssh-rsa ",
            }),
            OTHER_UNMINTED_SERVER_ID,
        ),
    ];

    for (case, operation, request, addressed) in rows {
        let answer = emulator.call(operation, request).await;
        assert_not_found(case, &answer, "Unknown server", addressed, "Server");
    }
}

/// RULE, the other half for the imports: the material is still inspected, and still refused,
/// once the server the request addresses IS there — and for `ImportSshPublicKey` the USER the
/// key is for is resolved before the material too, because the request addresses that user
/// inside the server.
#[tokio::test]
async fn an_import_against_a_held_server_still_refuses_the_material_it_carries() {
    let emulator = Emulator::new();
    let server_id = emulator.create_server(json!({})).await;

    let case = "a held server given host key material the service cannot read";
    let answer = emulator
        .call(
            "ImportHostKey",
            json!({"ServerId": &server_id, "HostKeyBody": "not a private key at all"}),
        )
        .await;
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (400, "InvalidRequestException"),
        "case {case:?}: expected 400 InvalidRequestException, got {} with body {}",
        answer.status,
        answer.body
    );
    let actual = member_of(&answer.body, "Message")
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        actual, "Invalid host key format",
        "case {case:?}: expected the malformed-material Message, got {actual:?}"
    );

    // The refused import stored nothing: the server holds only the key its create minted.
    let listed = emulator
        .call("ListHostKeys", json!({"ServerId": &server_id}))
        .await;
    assert_eq!(
        listed.status, 200,
        "expected ListHostKeys 200, got {} with body {}",
        listed.status, listed.body
    );
    let held = listed
        .get("HostKeys")
        .as_array()
        .map(Vec::len)
        .unwrap_or_default();
    assert_eq!(
        held, 1,
        "case {case:?}: expected the refused import to add no host key, got {}",
        listed.body
    );

    // A user the server does not hold is reported before the key body it carries, on the
    // same rule: the import addresses that user.
    let case = "a held server, a user it does not hold, and an unacceptable key body";
    let answer = emulator
        .call(
            "ImportSshPublicKey",
            json!({
                "ServerId": &server_id,
                "UserName": "absent-user",
                "SshPublicKeyBody": UNSUPPORTED_SSH_KEY,
            }),
        )
        .await;
    assert_not_found(case, &answer, "Unknown user", "absent-user", "User");

    // And once the user is there, the material is refused.
    emulator.create_user(&server_id, "alice").await;
    let case = "a held user given a key body this service does not accept";
    let answer = emulator
        .call(
            "ImportSshPublicKey",
            json!({
                "ServerId": &server_id,
                "UserName": "alice",
                "SshPublicKeyBody": UNSUPPORTED_SSH_KEY,
            }),
        )
        .await;
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (400, "InvalidRequestException"),
        "case {case:?}: expected 400 InvalidRequestException, got {} with body {}",
        answer.status,
        answer.body
    );
}

/// RULE, where the request addresses a resource INSIDE another: the outermost resource is
/// resolved first, so `DescribeExecution` reports an unknown WORKFLOW rather than an unknown
/// run of a workflow that does not exist — the `Resource`/`ResourceType` pair a client reads
/// to decide what to re-create and what to keep polling.
///
/// The rows differ along the pair sent: a workflow nothing minted with a run id nothing
/// started, with the id of a run another workflow IS holding, and with another unminted
/// workflow id.
#[tokio::test]
async fn a_run_of_an_unheld_workflow_reports_the_workflow_not_the_run() {
    let emulator = Emulator::new();

    // A workflow that IS held, holding one run, so a row can send a real execution id
    // against a workflow nothing minted.
    let created = emulator
        .call(
            "CreateWorkflow",
            json!({
                "Steps": [{
                    "Type": "CUSTOM",
                    "CustomStepDetails": {
                        "Name": "callback-step",
                        "Target": format!(
                            "arn:aws:lambda:{REGION}:{ACCOUNT}:function:workflow-callback"
                        ),
                        "TimeoutSeconds": 120,
                    },
                }],
            }),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "expected CreateWorkflow 200, got {} with body {}",
        created.status, created.body
    );
    let workflow_id = created
        .get("WorkflowId")
        .as_str()
        .expect("CreateWorkflow returns a WorkflowId")
        .to_string();
    {
        let state = emulator.store();
        let mut guard = state.lock();
        guard.workflow_executions.insert(
            (workflow_id.clone(), HELD_EXECUTION_ID.to_string()),
            st::WorkflowExecution {
                workflow_id: workflow_id.clone(),
                execution_id: HELD_EXECUTION_ID.to_string(),
                initial_file_location: None,
                service_metadata: None,
                step_states: [("step_one".to_string(), None)].into_iter().collect(),
            },
        );
    }

    // (case, the workflow id addressed, the execution id addressed)
    let rows: Vec<(&str, &str, &str)> = vec![
        (
            "a workflow nothing minted and a run nothing started",
            UNMINTED_WORKFLOW_ID,
            UNSTARTED_EXECUTION_ID,
        ),
        (
            "a workflow nothing minted and the id of a run another workflow holds",
            UNMINTED_WORKFLOW_ID,
            HELD_EXECUTION_ID,
        ),
        (
            "another workflow id nothing minted",
            OTHER_UNMINTED_WORKFLOW_ID,
            UNSTARTED_EXECUTION_ID,
        ),
    ];

    for (case, workflow, execution) in rows {
        let answer = emulator
            .call(
                "DescribeExecution",
                json!({"WorkflowId": workflow, "ExecutionId": execution}),
            )
            .await;
        assert_not_found(case, &answer, "Unknown workflow", workflow, "Workflow");
    }

    // RULE, the other half: once the workflow IS there, a run it is not holding is reported
    // as the missing EXECUTION, carrying the id the request sent.
    let answer = emulator
        .call(
            "DescribeExecution",
            json!({"WorkflowId": &workflow_id, "ExecutionId": UNSTARTED_EXECUTION_ID}),
        )
        .await;
    assert_not_found(
        "a held workflow and a run it is not holding",
        &answer,
        "Unknown execution",
        UNSTARTED_EXECUTION_ID,
        "Execution",
    );

    // And the run the workflow IS holding is described.
    let answer = emulator
        .call(
            "DescribeExecution",
            json!({"WorkflowId": &workflow_id, "ExecutionId": HELD_EXECUTION_ID}),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "expected the held run to be described, got {} with body {}",
        answer.status, answer.body
    );
}

/// RULE, for a create, which addresses nothing of this service's state: the MATERIAL the
/// request supplied is read before the cross-member consistency of the configuration the
/// server would have — the order `UpdateServer` reads the same material in — so a request
/// that is wrong in both ways is reported against the value it sent rather than against a
/// member it would then be told about on the next round trip.
///
/// The rows differ along how the material is wrong and which cross-member requirement the
/// configuration also breaks (a VPC endpoint type with no endpoint settings, an FTPS server
/// with no certificate, an external identity provider with no details).
#[tokio::test]
async fn a_create_reports_unreadable_material_before_the_configuration_it_would_leave() {
    let emulator = Emulator::new();

    // (case, the request)
    let rows: Vec<(&str, Value)> = vec![
        (
            "a VPC endpoint type with no EndpointDetails beside unreadable material",
            json!({
                "EndpointType": "VPC",
                "HostKey": "not a private key at all",
            }),
        ),
        (
            "FTPS with no certificate beside an empty host key body",
            json!({
                "Protocols": ["FTPS"],
                "EndpointType": "VPC",
                "EndpointDetails": {"VpcId": "vpc-0123456789abcdef0"},
                "HostKey": "",
            }),
        ),
        (
            "an external identity provider with no details beside a truncated PEM",
            json!({
                "IdentityProviderType": "AWS_LAMBDA",
                "HostKey": "-----BEGIN PRIVATE KEY-----\nnot base64\n",
            }),
        ),
    ];

    for (case, request) in rows {
        let answer = emulator.call("CreateServer", request).await;
        assert_eq!(
            (answer.status, answer.error_code().as_str()),
            (400, "InvalidRequestException"),
            "case {case:?}: expected 400 InvalidRequestException, got {} with body {}",
            answer.status,
            answer.body
        );
        let actual = member_of(&answer.body, "Message")
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            actual, "Invalid host key format",
            "case {case:?}: expected the malformed-material Message, got {actual:?}"
        );
    }

    // RULE, the other half: with material the service CAN read, the cross-member requirement
    // is still stated — nothing about the precedence drops it.
    let (material, _) = generated_host_key();
    let case = "readable material beside a VPC endpoint type with no EndpointDetails";
    let answer = emulator
        .call(
            "CreateServer",
            json!({"EndpointType": "VPC", "HostKey": material}),
        )
        .await;
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (400, "InvalidRequestException"),
        "case {case:?}: expected 400 InvalidRequestException, got {} with body {}",
        answer.status,
        answer.body
    );
    let actual = member_of(&answer.body, "Message")
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        actual, "EndpointDetails required for VPC",
        "case {case:?}: expected the cross-member Message, got {actual:?}"
    );
}
