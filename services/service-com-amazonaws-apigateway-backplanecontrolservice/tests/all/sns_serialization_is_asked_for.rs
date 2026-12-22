// SPDX-License-Identifier: CC0-1.0

//! WHICH SERIALIZATION a deployed method whose integration is of type `AWS` forwards from an
//! AMAZON SNS topic action: the one the call was placed asking that api for.
//!
//! RULE: an `AWS` integration request asks the api for the serialization the CALL ITSELF states
//! — whatever the configuration MAPS onto `integration.request.header.Accept` where it maps one,
//! else the method request's own `Accept` where that names a media type in particular, else the
//! media type the method request's own payload is declared under (`application/json` for a call
//! that declares none) — and an AWS Query api answers the serialization that ask names: this
//! protocol's own XML (`<{Action}Response><{Action}Result>…` and
//! `<ErrorResponse><Error><Type/><Code/><Message/></Error><RequestId/></ErrorResponse>`) for a
//! call that asks for nothing in particular, and the same envelope as a JSON document
//! (`{"{Action}Response":{"{Action}Result":{…},"ResponseMetadata":{"RequestId":…}}}` and
//! `{"Error":{"Type":…,"Code":…,"Message":…},"RequestId":…}`) for one that asks for
//! `application/json`. Whichever it is, a stage with no response template forwards the
//! backend's own bytes and media type, so what a client reads is the topic api's own answer —
//! and a service-proxy api fronting a topic, which is what such a stage is built to be, hands a
//! client a document a JSON parser reads.
//!
//! The JSON document carries the result's MEMBERS and not this protocol's collection framing,
//! so a listing's `<Topics><member>…</member></Topics>` is the array a client indexes — and it
//! names every member the result DECLARES, the `NextToken` a listing minted none of included,
//! which is what makes paging possible for a client with no XML parser.
//!
//! Only a suite mounting both services can pin this: the topics, the classes of refusal and
//! their sentences are Amazon SNS's, and the api, the stage and the integration are API
//! Gateway's.
//!
//! The rows vary what the rule generalises over: WHETHER the configuration asks for a
//! serialization of its own and WHERE that ask comes from (nothing at all, a static value of
//! either serialization, a method request header the call carries, and the same header when it
//! does not), what the CLIENT of the method states (no `Accept` at all, either serialization,
//! and a wildcard range, which accepts anything and so asks for nothing in particular), crossed
//! with the OUTCOME the api answers — a served listing, a refusal a handler raised (a pagination
//! token the listing never minted) and a refusal its ROUTING raised (an action this api does not
//! publish) — whose documents are the two forms of that envelope.

use serde_json::{json, Value};

use service_com_amazonaws_sns_amazonsimplenotificationservice::state::INVALID_NEXT_TOKEN_REFUSAL;

use crate::execute_api_data_plane::{
    deploy, integration_response, invoke, method_response, put_integration, put_method,
};
use crate::rest_api_lifecycle::{
    create_api, create_resource, gateway_with_sns_sqs_and_iam, string_member, Gateway,
};
use crate::sns_service_integration::{sns_ok, xml_element};

/// The region every request of this suite is addressed in.
const REGION: &str = "us-east-1";

/// The stage the api is deployed to.
const STAGE: &str = "live";

/// The API version every `awsQuery` request to Amazon SNS states: that service's model version
/// (`smithy_query(query="service_info")` of that service's model).
const SNS_VERSION: &str = "2010-03-31";

/// The topic the listing below answers.
const TOPIC: &str = "asked-serialization-topic";

/// The media type the query form's own documents are carried under.
const XML_CONTENT_TYPE: &str = "text/xml";

/// The media type the same envelope is carried under for a call placed asking for it.
const JSON_CONTENT_TYPE: &str = "application/json";

/// The header one configuration reads its ask off, declared on the method as an optional
/// request parameter so the mapping has a source to resolve.
const ASK_HEADER: &str = "x-accept";

/// An action Amazon SNS does not publish, which its ROUTING refuses rather than any handler.
const UNPUBLISHED_ACTION: &str = "NotAnAction";

/// The integration responses every method here declares: the default (no pattern) for a
/// success and one selecting the refusals' own statuses, so what a client sees is the status
/// the service answered. Neither declares a response template, so the body is the backend's own.
const MAPPED_STATUSES: &[(&str, Option<&str>)] = &[("200", None), ("400", Some(r"4\d{2}"))];

/// What one method's own configuration states: the resource path it is reached at, the `uri`
/// its `AWS` integration names, and the serialization it asks the api for, if any.
struct Configured {
    part: &'static str,
    uri: String,
    asks_for: Option<String>,
}

/// One `GET /{part}` method whose `AWS` integration names `configured.uri`, mapping
/// `configured.asks_for` onto the integration request's `Accept` where the configuration states
/// one — answering the resource path it is reached at.
async fn topic_method(gateway: &Gateway, api: &str, root: &str, configured: &Configured) -> String {
    let part = configured.part;
    let resource = string_member(
        &create_resource(gateway, api, root, part).await,
        "id",
        part,
    );
    put_method(
        gateway,
        api,
        &resource,
        "GET",
        json!({
            "authorizationType": "NONE",
            // The header one configuration reads its ask off, declared OPTIONAL: a call that
            // carries it maps a value and a call that does not maps nothing.
            "requestParameters": { format!("method.request.header.{ASK_HEADER}"): false },
        }),
    )
    .await;
    let mut request_parameters = json!({
        "integration.request.header.Content-Type": "'application/x-www-form-urlencoded'",
    });
    if let Some(asks_for) = &configured.asks_for {
        request_parameters["integration.request.header.Accept"] = json!(asks_for);
    }
    put_integration(
        gateway,
        api,
        &resource,
        "GET",
        json!({
            "type": "AWS",
            // `integrationHttpMethod` travels under its `jsonName`, which is what
            // `smithy_query(query="operation",operation="PutIntegration")` reports for it.
            // Every call of a query api is a POST, whatever verb the METHOD carries.
            "httpMethod": "POST",
            "uri": configured.uri,
            // An AWS-service integration names the identity its call is made as, which is what
            // the service stores one at all: the CALLER's own identity passed through
            // ("arn:aws:iam::*:user/*", `Integration$credentials`), which this backend is one
            // of the services API Gateway supports that passthrough for, so no role is
            // assumed and the answer below is the api's own.
            "credentials": "arn:aws:iam::*:user/*",
            "requestParameters": request_parameters,
            "passthroughBehavior": "NEVER",
            "requestTemplates": {
                // The action and its parameters are the `uri`'s own, so the template renders
                // only the api version every such request states.
                JSON_CONTENT_TYPE: format!("Version={SNS_VERSION}"),
            },
        }),
    )
    .await;
    for (status, pattern) in MAPPED_STATUSES {
        method_response(gateway, api, &resource, "GET", status, json!({})).await;
        let mut response = json!({ "statusCode": status });
        if let Some(pattern) = pattern {
            response["selectionPattern"] = json!(pattern);
        }
        integration_response(gateway, api, &resource, "GET", status, response).await;
    }
    // The configuration is read back through the control plane, so a row that is answered the
    // wrong serialization cannot be a mapping this setup never stored.
    let stored = gateway
        .call(
            "GET",
            &format!("/restapis/{api}/resources/{resource}/methods/GET/integration"),
            None,
        )
        .await;
    assert_eq!(
        stored.body["requestParameters"]["integration.request.header.Accept"]
            .as_str()
            .map(ToString::to_string),
        configured.asks_for.clone(),
        "case {part:?}: expected the ask this configuration states to be stored, got {}",
        stored.body
    );
    format!("/{part}")
}

/// What the api owes one row: the listing it served, or the refusal it answered.
enum Owed {
    /// The listing, whose result carries the one topic this suite created.
    Listing,
    /// A refusal, by the class and the sentence that api words it with.
    Refused {
        code: &'static str,
        message: String,
    },
}

/// One row: the route it is sent through, what the client carries and accepts, and what the
/// api owes it.
struct Row {
    case: &'static str,
    route: String,
    /// The value the call carries as [`ASK_HEADER`], which one configuration reads its ask off.
    asked: Option<&'static str>,
    /// The `Accept` the CLIENT of the method sends — and `*/*`, which accepts anything and so
    /// asks for nothing in particular.
    client_accept: Option<&'static str>,
    status: u16,
    /// Whether the answer is the JSON serialization of that envelope.
    as_json: bool,
    owed: Owed,
}

#[tokio::test]
async fn a_stage_forwards_the_serialization_its_integration_asked_for() {
    let gateway = gateway_with_sns_sqs_and_iam();
    let created = sns_ok(&gateway, "CreateTopic", "CreateTopic", &format!("Name={TOPIC}")).await;
    let topic = xml_element(&created, "TopicArn")
        .unwrap_or_else(|| panic!("setup CreateTopic: no <TopicArn> in {created}"));

    let (api, root) = create_api(&gateway, "sns-asked-serialization").await;
    let listing = format!("arn:aws:apigateway:{REGION}:sns:action/ListTopics");

    // The configurations the rows are sent through: the listing with no ask of its own, with
    // one fixed to either serialization, and with one read off a header the call may carry;
    // plus the two refusals, placed with no ask of their own.
    let unasked = topic_method(
        &gateway,
        &api,
        &root,
        &Configured {
            part: "topics",
            uri: listing.clone(),
            asks_for: None,
        },
    )
    .await;
    let asked_json = topic_method(
        &gateway,
        &api,
        &root,
        &Configured {
            part: "topics-as-json",
            uri: listing.clone(),
            asks_for: Some(format!("'{JSON_CONTENT_TYPE}'")),
        },
    )
    .await;
    let asked_xml = topic_method(
        &gateway,
        &api,
        &root,
        &Configured {
            part: "topics-as-xml",
            uri: listing.clone(),
            asks_for: Some(format!("'{XML_CONTENT_TYPE}'")),
        },
    )
    .await;
    let asked_by_header = topic_method(
        &gateway,
        &api,
        &root,
        &Configured {
            part: "topics-as-asked",
            uri: listing.clone(),
            asks_for: Some(format!("method.request.header.{ASK_HEADER}")),
        },
    )
    .await;
    let refused = topic_method(
        &gateway,
        &api,
        &root,
        &Configured {
            part: "topics-bad-token",
            uri: format!("{listing}&NextToken=bogus"),
            asks_for: None,
        },
    )
    .await;
    let unpublished = topic_method(
        &gateway,
        &api,
        &root,
        &Configured {
            part: "unpublished",
            uri: format!("arn:aws:apigateway:{REGION}:sns:action/{UNPUBLISHED_ACTION}"),
            asks_for: None,
        },
    )
    .await;

    deploy(&gateway, &api, STAGE).await;

    let bad_token = Owed::Refused {
        code: "InvalidParameter",
        message: INVALID_NEXT_TOKEN_REFUSAL.to_string(),
    };
    let unknown_action = Owed::Refused {
        code: "InvalidAction",
        message: ::service_common::query_unresolved_action::unresolved_pair_message(
            UNPUBLISHED_ACTION,
            SNS_VERSION,
        ),
    };
    let rows: Vec<Row> = vec![
        Row {
            case: "a listing a plain GET places, which asks for no serialization of its own",
            route: unasked.clone(),
            asked: None,
            client_accept: None,
            status: 200,
            as_json: true,
            owed: Owed::Listing,
        },
        Row {
            case: "a listing whose client asks for this protocol's own XML",
            route: unasked.clone(),
            asked: None,
            client_accept: Some(XML_CONTENT_TYPE),
            status: 200,
            as_json: false,
            owed: Owed::Listing,
        },
        Row {
            case: "a listing whose client accepts anything, as a command-line client does",
            route: unasked,
            asked: None,
            client_accept: Some("*/*"),
            status: 200,
            as_json: true,
            owed: Owed::Listing,
        },
        Row {
            case: "a listing asked for as JSON by the configuration",
            route: asked_json,
            asked: None,
            client_accept: Some(XML_CONTENT_TYPE),
            status: 200,
            as_json: true,
            owed: Owed::Listing,
        },
        Row {
            case: "a listing whose configuration asks for this protocol's own XML",
            route: asked_xml,
            asked: None,
            client_accept: Some(JSON_CONTENT_TYPE),
            status: 200,
            as_json: false,
            owed: Owed::Listing,
        },
        Row {
            case: "a listing whose mapped ask the call carries, naming the form's own XML",
            route: asked_by_header.clone(),
            asked: Some(XML_CONTENT_TYPE),
            client_accept: None,
            status: 200,
            as_json: false,
            owed: Owed::Listing,
        },
        Row {
            case: "a listing whose mapped ask the call does not carry",
            route: asked_by_header,
            asked: None,
            client_accept: None,
            status: 200,
            as_json: true,
            owed: Owed::Listing,
        },
        Row {
            case: "a refusal a handler raised, placed with no ask of its own",
            route: refused.clone(),
            asked: None,
            client_accept: None,
            status: 400,
            as_json: true,
            owed: bad_token,
        },
        Row {
            case: "the same refusal, whose client asks for this protocol's own XML",
            route: refused,
            asked: None,
            client_accept: Some(XML_CONTENT_TYPE),
            status: 400,
            as_json: false,
            owed: Owed::Refused {
                code: "InvalidParameter",
                message: INVALID_NEXT_TOKEN_REFUSAL.to_string(),
            },
        },
        Row {
            case: "a refusal the ROUTING raised: an action this api does not publish",
            route: unpublished.clone(),
            asked: None,
            client_accept: None,
            status: 400,
            as_json: true,
            owed: unknown_action,
        },
        Row {
            case: "the same routing refusal, whose client asks for this protocol's own XML",
            route: unpublished,
            asked: None,
            client_accept: Some(XML_CONTENT_TYPE),
            status: 400,
            as_json: false,
            owed: Owed::Refused {
                code: "InvalidAction",
                message: ::service_common::query_unresolved_action::unresolved_pair_message(
                    UNPUBLISHED_ACTION,
                    SNS_VERSION,
                ),
            },
        },
    ];

    for row in &rows {
        let mut headers: Vec<(&str, &str)> = Vec::new();
        if let Some(asked) = row.asked {
            headers.push((ASK_HEADER, asked));
        }
        if let Some(accepted) = row.client_accept {
            headers.push(("accept", accepted));
        }
        let answered = invoke(
            &gateway,
            &api,
            "GET",
            &format!("/{STAGE}{}", row.route),
            &headers,
        )
        .await;
        let case = row.case;
        let body = &answered.body;
        let owed_media_type = match row.as_json {
            true => JSON_CONTENT_TYPE,
            false => XML_CONTENT_TYPE,
        };
        assert_eq!(
            (answered.status, answered.header("content-type")),
            (row.status, Some(owed_media_type)),
            "case {case:?}: expected HTTP {} and the media type the call asked for, got {} \
             with {:?} and {body:?}",
            row.status,
            answered.status,
            answered.header("content-type")
        );
        match (&row.owed, row.as_json) {
            // The listing as a JSON document: the array the result's wrapped list carries,
            // whose one entry is the topic this suite created, under the envelope's own keys.
            (Owed::Listing, true) => {
                let document: Value = serde_json::from_str(body)
                    .unwrap_or_else(|error| panic!("case {case:?}: {error}: {body}"));
                let result = &document["ListTopicsResponse"]["ListTopicsResult"];
                assert_eq!(
                    result["Topics"],
                    json!([{ "TopicArn": topic.clone() }]),
                    "case {case:?}: expected the topics this account holds, got {document}"
                );
                assert!(
                    result["NextToken"].is_null(),
                    "case {case:?}: expected the member the listing minted no token for to be \
                     named with no value, got {document}"
                );
                assert!(
                    document["ListTopicsResponse"]["ResponseMetadata"]["RequestId"]
                        .as_str()
                        .is_some_and(|id| !id.is_empty()),
                    "case {case:?}: expected the document to name the request it answers, got \
                     {document}"
                );
            }
            // The same listing in this protocol's own XML.
            (Owed::Listing, false) => {
                assert!(
                    body.contains("<ListTopicsResponse")
                        && xml_element(body, "TopicArn").as_deref() == Some(topic.as_str()),
                    "case {case:?}: expected this protocol's own listing document, got {body:?}"
                );
            }
            // A refusal as a JSON document: the fault side, the class and the sentence that
            // api words it with, beside the request the document names.
            (Owed::Refused { code, message }, true) => {
                let document: Value = serde_json::from_str(body)
                    .unwrap_or_else(|error| panic!("case {case:?}: {error}: {body}"));
                assert_eq!(
                    (
                        document["Error"]["Type"].as_str(),
                        document["Error"]["Code"].as_str(),
                        document["Error"]["Message"].as_str(),
                        document["RequestId"].as_str().is_some_and(|id| !id.is_empty()),
                    ),
                    (Some("Sender"), Some(*code), Some(message.as_str()), true),
                    "case {case:?}: expected the fault, the class and the sentence that api \
                     words this refusal with, got {document}"
                );
            }
            // The same refusal in this protocol's own XML.
            (Owed::Refused { code, message }, false) => {
                assert_eq!(
                    (
                        body.contains("<ErrorResponse"),
                        xml_element(body, "Type"),
                        xml_element(body, "Code"),
                        xml_element(body, "Message"),
                    ),
                    (
                        true,
                        Some("Sender".to_string()),
                        Some((*code).to_string()),
                        Some(message.clone()),
                    ),
                    "case {case:?}: expected the same refusal in this protocol's own envelope, \
                     got {body:?}"
                );
            }
        }
    }

    // The refused rows left the account's topics alone: a refused listing reports nothing and
    // consumes nothing, so the topic this suite created is still the only one there.
    let listed = sns_ok(&gateway, "ListTopics", "ListTopics", "").await;
    assert_eq!(
        xml_element(&listed, "TopicArn").as_deref(),
        Some(topic.as_str()),
        "expected the account to still hold exactly the topic this suite created, got {listed}"
    );
}
