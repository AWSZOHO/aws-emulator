// SPDX-License-Identifier: CC0-1.0

//! The api a method's `authorizerId` is resolved against, and the ONE sentence a reference
//! that resolves to no authorizer of it is refused with.
//!
//! `Method$authorizerId` is "the identifier of an Authorizer to use on this method", and the
//! authorizers of a REST API are held INSIDE that api (`GetAuthorizer` is addressed by the api
//! and the id together), so a method can only ever be decided by an authorizer of its own api.
//! A value that names none of them — one no authorizer was ever minted under, one whose
//! authorizer this api no longer holds, one that belongs to ANOTHER api, or no value at all
//! where the method's authorization type asks for an authorizer — is therefore the same
//! finding about the record, and API Gateway answers each of them as the invalid authorizer ID
//! the request stated, with the `BadRequestException` sentence that also states the rule.
//!
//! The rows span what the rule generalises over: HOW the reference fails to resolve (never
//! minted, deleted, held by another api, an identifier of a different kind, absent, empty),
//! the authorization type the method states, the TYPE of the authorizer that exists elsewhere
//! (so the refusal is about the api that holds it, not about what kind it is), and the two
//! operations that can state the binding (`PutMethod` and `UpdateMethod`). The control rows —
//! this api's own authorizer, under each authorization type that uses one — are what those
//! refusals are read against.
//!
//! `control_plane_input_rules` holds the same rule as ONE row set of its whole-service input
//! table, over an id nothing minted and another api's authorizer; this suite is the sweep of
//! the rule itself — every way the reference fails to resolve, against both operations that
//! state it, with the record each leaves behind — and shares that suite's path-part helper
//! rather than keeping a second copy of it.

use serde_json::{json, Value};
use service_com_amazonaws_apigateway_backplanecontrolservice::ops::put_method::INVALID_METHOD_AUTHORIZER;

use crate::authorizer_in_use::delete_authorizer;
use crate::authorizer_lifecycle::{created_authorizer, token_request, user_pool_arn};
use crate::control_plane_input_rules::sanitized;
use crate::patch_updates::{patch, replace};
use crate::rest_api_lifecycle::{create_api, resource_under, string_member, Gateway};

/// The verb each row's method answers; one verb is enough because every row stands its method
/// up on a resource of its own.
const VERB: &str = "GET";

/// The modelled code a handler refuses a well-formed but unusable input with.
const BAD_REQUEST: &str = "BadRequestException";

/// Which authorizer id a row names.
#[derive(Clone, Copy, Debug)]
enum Names {
    /// No `authorizerId` member at all.
    Nothing,
    /// The member, carrying no characters.
    Empty,
    /// An identifier no authorizer was ever minted under.
    Unminted,
    /// The id of an authorizer this api held and has since deleted.
    Deleted,
    /// The id of a `TOKEN` authorizer of ANOTHER api.
    AnotherApisToken,
    /// The id of a `COGNITO_USER_POOLS` authorizer of ANOTHER api.
    AnotherApisCognito,
    /// The api's OWN id — a real identifier of this service, of the wrong kind.
    TheApiItself,
    /// The id of this api's own authorizer.
    ThisApi,
}

/// One row: a method's authorization type and the authorizer it names, with the sentence the
/// binding is refused with (`None` for a binding the service stores).
struct Row {
    case: &'static str,
    authorization_type: &'static str,
    names: Names,
    refused_with: Option<&'static str>,
}

/// The table: every documented `Method$authorizationType`
/// (`smithy_query(query="doc",shape="Method",member="authorizationType")`: `NONE`, `AWS_IAM`,
/// `CUSTOM`, `COGNITO_USER_POOLS`) against each way a request can name an authorizer.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a custom-authorized method naming another api's TOKEN authorizer",
            authorization_type: "CUSTOM",
            names: Names::AnotherApisToken,
            refused_with: Some(INVALID_METHOD_AUTHORIZER),
        },
        Row {
            case: "a Cognito-authorized method naming another api's Cognito authorizer",
            authorization_type: "COGNITO_USER_POOLS",
            names: Names::AnotherApisCognito,
            refused_with: Some(INVALID_METHOD_AUTHORIZER),
        },
        Row {
            case: "an open method naming another api's TOKEN authorizer",
            authorization_type: "NONE",
            names: Names::AnotherApisToken,
            refused_with: Some(INVALID_METHOD_AUTHORIZER),
        },
        Row {
            case: "an IAM-authorized method naming another api's Cognito authorizer",
            authorization_type: "AWS_IAM",
            names: Names::AnotherApisCognito,
            refused_with: Some(INVALID_METHOD_AUTHORIZER),
        },
        Row {
            case: "a custom-authorized method naming an id nothing was minted under",
            authorization_type: "CUSTOM",
            names: Names::Unminted,
            refused_with: Some(INVALID_METHOD_AUTHORIZER),
        },
        Row {
            case: "a custom-authorized method naming an authorizer this api deleted",
            authorization_type: "CUSTOM",
            names: Names::Deleted,
            refused_with: Some(INVALID_METHOD_AUTHORIZER),
        },
        Row {
            case: "a custom-authorized method naming the api's own id",
            authorization_type: "CUSTOM",
            names: Names::TheApiItself,
            refused_with: Some(INVALID_METHOD_AUTHORIZER),
        },
        Row {
            case: "a custom-authorized method naming no authorizer at all",
            authorization_type: "CUSTOM",
            names: Names::Nothing,
            refused_with: Some(INVALID_METHOD_AUTHORIZER),
        },
        Row {
            case: "a Cognito-authorized method whose authorizer id has no characters",
            authorization_type: "COGNITO_USER_POOLS",
            names: Names::Empty,
            refused_with: Some(INVALID_METHOD_AUTHORIZER),
        },
        Row {
            case: "a custom-authorized method naming this api's own authorizer",
            authorization_type: "CUSTOM",
            names: Names::ThisApi,
            refused_with: None,
        },
        Row {
            case: "a Cognito-authorized method naming this api's own authorizer",
            authorization_type: "COGNITO_USER_POOLS",
            names: Names::ThisApi,
            refused_with: None,
        },
        Row {
            case: "an open method naming no authorizer",
            authorization_type: "NONE",
            names: Names::Nothing,
            refused_with: None,
        },
    ]
}

/// A `COGNITO_USER_POOLS` authorizer request carrying every member that type requires.
fn cognito_request(name: &str) -> Value {
    json!({
        "name": name,
        "type": "COGNITO_USER_POOLS",
        "identitySource": "method.request.header.Authorization",
        "providerARNs": [user_pool_arn("us-east-1_pool")],
    })
}

/// The identifiers every row is resolved against: two apis, the authorizers each holds and the
/// one this api deleted.
struct Estate {
    gateway: Gateway,
    api: String,
    root: String,
    own: String,
    deleted: String,
    another_token: String,
    another_cognito: String,
}

impl Estate {
    async fn new(name: &str) -> Self {
        let gateway = Gateway::new();
        let (api, root) = create_api(&gateway, name).await;
        let (another, _) = create_api(&gateway, &format!("{name}-other")).await;
        let own = string_member(
            &created_authorizer(&gateway, &api, "this api's authorizer", token_request("own")).await,
            "id",
            "this api's authorizer",
        );
        let deleted = string_member(
            &created_authorizer(
                &gateway,
                &api,
                "the authorizer this api deletes",
                token_request("deleted"),
            )
            .await,
            "id",
            "the authorizer this api deletes",
        );
        let answer = delete_authorizer(&gateway, &api, &deleted).await;
        assert_eq!(
            answer.status, 202,
            "case the authorizer this api deletes: expected 202 from DeleteAuthorizer, got {} \
             with {:?}",
            answer.status, answer.body
        );
        let another_token = string_member(
            &created_authorizer(
                &gateway,
                &another,
                "another api's TOKEN authorizer",
                token_request("elsewhere-token"),
            )
            .await,
            "id",
            "another api's TOKEN authorizer",
        );
        let another_cognito = string_member(
            &created_authorizer(
                &gateway,
                &another,
                "another api's Cognito authorizer",
                cognito_request("elsewhere-cognito"),
            )
            .await,
            "id",
            "another api's Cognito authorizer",
        );
        Self {
            gateway,
            api,
            root,
            own,
            deleted,
            another_token,
            another_cognito,
        }
    }

    /// The `authorizerId` `names` stands for, or `None` where the row states no member.
    fn named(&self, names: Names) -> Option<String> {
        match names {
            Names::Nothing => None,
            Names::Empty => Some(String::new()),
            Names::Unminted => Some("deadbeef00".to_string()),
            Names::Deleted => Some(self.deleted.clone()),
            Names::AnotherApisToken => Some(self.another_token.clone()),
            Names::AnotherApisCognito => Some(self.another_cognito.clone()),
            Names::TheApiItself => Some(self.api.clone()),
            Names::ThisApi => Some(self.own.clone()),
        }
    }

    /// The URI of the method of a resource created for `case` alone, so a refused binding and
    /// an accepted one never share one record.
    async fn method_uri(&self, case: &str) -> String {
        let resource = resource_under(&self.gateway, &self.api, &self.root, &sanitized(case)).await;
        format!(
            "/restapis/{}/resources/{resource}/methods/{VERB}",
            self.api
        )
    }
}

/// Assert `answer` is the handler's own 400 stating exactly `message`.
fn assert_refused(answer: &crate::rest_api_lifecycle::Answer, case: &str, message: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error.as_deref(),
        Some(BAD_REQUEST),
        "case {case:?}: expected {BAD_REQUEST}, got {:?} with {:?}",
        answer.error,
        answer.body
    );
    assert_eq!(
        answer.body["message"].as_str(),
        Some(message),
        "case {case:?}: expected the message {message:?}, got {:?}",
        answer.body["message"]
    );
}

#[tokio::test]
async fn put_method_resolves_the_authorizer_against_the_methods_own_api() {
    let estate = Estate::new("method-authorizer-put").await;
    for row in rows() {
        let uri = estate.method_uri(row.case).await;
        let named = estate.named(row.names);
        let mut request = json!({ "authorizationType": row.authorization_type });
        if let Some(named) = &named {
            request["authorizerId"] = json!(named);
        }
        let answer = estate.gateway.call("PUT", &uri, Some(request)).await;
        match row.refused_with {
            Some(message) => {
                assert_refused(&answer, row.case, message);
                // A refused binding stores nothing: the resource answers that verb with no
                // method at all.
                let read = estate.gateway.call("GET", &uri, None).await;
                assert_eq!(
                    read.status, 404,
                    "case {:?}: a refused PutMethod must store no method, got {} with {:?}",
                    row.case, read.status, read.body
                );
            }
            None => {
                assert_eq!(
                    answer.status, 201,
                    "case {:?}: expected 201 from PutMethod, got {} with {:?}",
                    row.case, answer.status, answer.body
                );
                // The stored method is the binding the request stated, read back through
                // `GetMethod`.
                let read = estate.gateway.call("GET", &uri, None).await;
                assert_eq!(
                    read.status, 200,
                    "case {:?}: expected 200 from GetMethod, got {} with {:?}",
                    row.case, read.status, read.body
                );
                assert_eq!(
                    read.body["authorizationType"].as_str(),
                    Some(row.authorization_type),
                    "case {:?}: expected the stored authorizationType, got {:?}",
                    row.case,
                    read.body["authorizationType"]
                );
                assert_eq!(
                    read.body["authorizerId"].as_str().map(str::to_string),
                    named.filter(|id| !id.is_empty()),
                    "case {:?}: expected the stored authorizerId, got {:?}",
                    row.case,
                    read.body["authorizerId"]
                );
            }
        }
    }
}

#[tokio::test]
async fn update_method_is_held_to_the_same_resolution() {
    // The rule belongs to the RECORD, so the operation that PATCHES a method answers every row
    // exactly as the one that puts it: a patch cannot leave behind a method `PutMethod` would
    // have refused, and a refused patch leaves the method as it stood.
    let estate = Estate::new("method-authorizer-patch").await;
    for row in rows() {
        let uri = estate.method_uri(row.case).await;
        let stood_up = estate
            .gateway
            .call("PUT", &uri, Some(json!({ "authorizationType": "NONE" })))
            .await;
        assert_eq!(
            stood_up.status, 201,
            "case {:?}: expected 201 standing the method up, got {} with {:?}",
            row.case, stood_up.status, stood_up.body
        );

        let named = estate.named(row.names);
        let mut operations = vec![replace("/authorizationType", row.authorization_type)];
        if let Some(named) = &named {
            operations.push(replace("/authorizerId", named));
        }
        let answer = patch(&estate.gateway, &uri, operations).await;
        let read = estate.gateway.call("GET", &uri, None).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected 200 from GetMethod, got {} with {:?}",
            row.case, read.status, read.body
        );
        match row.refused_with {
            Some(message) => {
                assert_refused(&answer, row.case, message);
                // A refused patch changes nothing: the method is the open one it was.
                assert_eq!(
                    read.body["authorizationType"].as_str(),
                    Some("NONE"),
                    "case {:?}: a refused patch must leave the method as it stood, got {:?}",
                    row.case,
                    read.body["authorizationType"]
                );
                assert_eq!(
                    read.body["authorizerId"],
                    Value::Null,
                    "case {:?}: a refused patch must leave no authorizer on the method, got {:?}",
                    row.case,
                    read.body["authorizerId"]
                );
            }
            None => {
                assert_eq!(
                    answer.status, 200,
                    "case {:?}: expected 200 from UpdateMethod, got {} with {:?}",
                    row.case, answer.status, answer.body
                );
                assert_eq!(
                    read.body["authorizationType"].as_str(),
                    Some(row.authorization_type),
                    "case {:?}: expected the patched authorizationType, got {:?}",
                    row.case,
                    read.body["authorizationType"]
                );
                assert_eq!(
                    read.body["authorizerId"].as_str().map(str::to_string),
                    named.filter(|id| !id.is_empty()),
                    "case {:?}: expected the patched authorizerId, got {:?}",
                    row.case,
                    read.body["authorizerId"]
                );
            }
        }
    }
}
