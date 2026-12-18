// SPDX-License-Identifier: CC0-1.0

//! The access policy of an Amazon SQS queue, as the resource types that carry one.
//!
//! The rule every case here holds the service to: **a resource type that IS the access policy
//! of an Amazon SQS queue (`AWS::SQS::QueuePolicy`, `AWS::SQS::QueueInlinePolicy`) has no
//! identity of its own, so every identifier Cloud Control API reports for one of its resources
//! is the url of the queue whose `Policy` the document is — the handle Amazon SQS assigned that
//! queue, and the value `GetResource`, `UpdateResource` and `DeleteResource` take back — never
//! a value this service minted; and the resource IS that document on that queue, so a create
//! writes it where the owning service's own reads report it and its own gates decide against
//! it, and a delete takes it away.**
//!
//! Why both halves are one rule: the identifier is the only handle a Cloud Control client is
//! handed back, and a policy identified by anything else is one no later call can address —
//! while an identifier that addresses a queue carrying no document would name a resource
//! nothing applied.
//!
//! The rows differ along what the rule generalises over: which of the two types carries the
//! policy, how many queues one declaration names, whether the document is declared as an object
//! or as the JSON text of one, and which effect it states.
//!
//! Nothing here spells a queue url: every expected identifier is built from the url the OWNING
//! service answered `sqs:CreateQueue` with, so a case cannot agree with a url this suite
//! composed while disagreeing with the one a client really holds.

use serde_json::{json, Value};

use super::emulator::{code, descriptions, properties_of, text, Emulator};
// The queue these policies are on is created through the OWNING service's own API, and what
// that service holds for it is read back through its own reader — the spellings
// `sqs_queue_read_through` already states.
use super::sqs_queue_read_through::{create_native, native_attribute};

/// The policy over a LIST of queues, whose schema points `primaryIdentifier` at a read-only
/// `/properties/Id` and names the queues in `Queues`.
const QUEUE_POLICY: &str = "AWS::SQS::QueuePolicy";

/// The policy of ONE queue, whose schema points `primaryIdentifier` at `/properties/Queue`.
const QUEUE_INLINE_POLICY: &str = "AWS::SQS::QueueInlinePolicy";

/// The delimiter the parts of an identifier made of several values are joined by, which is the
/// form Cloud Control API carries such an identifier in.
const PARTS: char = '|';

/// One case: a policy declaration of one of the two types.
#[derive(Clone, Copy)]
struct Case {
    /// What the case is called in an assertion.
    case: &'static str,
    /// The type the declaration is of.
    type_name: &'static str,
    /// How many queues the declaration names.
    queues: usize,
    /// Whether `PolicyDocument` is declared as the JSON TEXT of the document rather than as the
    /// object itself — both of which the schema declares the property as.
    as_text: bool,
    /// The effect the document's one statement states.
    effect: &'static str,
}

/// The cases, spanning the class the rule is about.
const CASES: &[Case] = &[
    Case {
        case: "one queue, document as an object, denying",
        type_name: QUEUE_POLICY,
        queues: 1,
        as_text: false,
        effect: "Deny",
    },
    Case {
        case: "one queue, document as its JSON text, allowing",
        type_name: QUEUE_POLICY,
        queues: 1,
        as_text: true,
        effect: "Allow",
    },
    Case {
        case: "two queues, document as an object, allowing",
        type_name: QUEUE_POLICY,
        queues: 2,
        as_text: false,
        effect: "Allow",
    },
    Case {
        case: "the inline policy, document as an object, denying",
        type_name: QUEUE_INLINE_POLICY,
        queues: 1,
        as_text: false,
        effect: "Deny",
    },
    Case {
        case: "the inline policy, document as its JSON text, allowing",
        type_name: QUEUE_INLINE_POLICY,
        queues: 1,
        as_text: true,
        effect: "Allow",
    },
];

/// The policy document a declaration carries: one statement over the send action, stating
/// `effect` for every principal.
fn document(effect: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "ThePolicyUnderTest",
            "Effect": effect,
            "Principal": "*",
            "Action": "sqs:SendMessage",
            "Resource": "*",
        }],
    })
}

/// The `DesiredState` a case declares: the queues it names under the property its type carries
/// them in, and the document in the form the case states it.
fn desired_state(case: &Case, urls: &[String], document: &Value) -> Value {
    let carried = if case.as_text {
        Value::String(document.to_string())
    } else {
        document.clone()
    };
    match case.type_name {
        QUEUE_INLINE_POLICY => json!({ "Queue": urls[0], "PolicyDocument": carried }),
        _ => json!({ "Queues": urls, "PolicyDocument": carried }),
    }
}

/// The identifier a policy on `urls` answers to: the queue's url, and all of them joined by the
/// registry's delimiter where a declaration named several.
fn identifier_of(urls: &[String]) -> String {
    urls.join(&PARTS.to_string())
}

/// The queues one case needs, created through the OWNING service's own API, answering the urls
/// that service reported for them.
async fn queues_for(emulator: &Emulator, case: &Case, label: &str) -> Vec<String> {
    let mut urls = Vec::with_capacity(case.queues);
    for index in 0..case.queues {
        urls.push(create_native(emulator, &format!("{label}-{index}"), &json!({})).await);
    }
    urls
}

/// The document the OWNING service reports the queue at `url` carrying, or `None` where it
/// reports no `Policy` for it at all.
async fn carried_policy(emulator: &Emulator, url: &str) -> Option<Value> {
    let text = native_attribute(emulator, url, "Policy").await?;
    Some(serde_json::from_str(&text).unwrap_or(Value::String(text)))
}

/// A policy resource is identified by the queue it is on, reads back under that identifier, and
/// is the document the owning service really holds — until the resource is deleted.
#[tokio::test]
async fn an_access_policy_is_identified_by_the_queue_whose_policy_it_is() {
    let emulator = Emulator::with_sqs();
    for (index, case) in CASES.iter().enumerate() {
        let label = format!("policy-identity-{index}");
        let urls = queues_for(&emulator, case, &label).await;
        let declared = document(case.effect);
        let expected = identifier_of(&urls);

        let accepted = emulator
            .create_ok(case.type_name, &desired_state(case, &urls, &declared), None)
            .await;
        let settled = emulator.settled(&text(&accepted, "RequestToken")).await;
        for event in [&accepted, &settled] {
            let reported = text(event, "Identifier");
            assert_eq!(
                reported, expected,
                "case {:?}: expected the policy to be identified by its queue ({expected:?}), got \
                 {reported:?}",
                case.case
            );
        }

        // The resource IS the document on those queues: the owning service holds it.
        for url in &urls {
            let carried = carried_policy(&emulator, url).await;
            assert_eq!(
                carried.as_ref(),
                Some(&declared),
                "case {:?}: expected Amazon SQS to hold the declared policy on {url:?}, got \
                 {carried:?}",
                case.case
            );
        }

        // ...and the read answers under the identifier the create reported, carrying the
        // document and the queues it is on.
        let fetched = emulator
            .cc_ok(
                "GetResource",
                json!({ "TypeName": case.type_name, "Identifier": expected }),
            )
            .await;
        let description = &fetched["ResourceDescription"];
        let read_identifier = text(description, "Identifier");
        assert_eq!(
            read_identifier, expected,
            "case {:?}: expected the read to report {expected:?}, got {read_identifier:?}",
            case.case
        );
        let model = properties_of(description);
        let reported_document: Value = serde_json::from_str(
            model["PolicyDocument"].as_str().unwrap_or_default(),
        )
        .unwrap_or(Value::Null);
        assert_eq!(
            reported_document, declared,
            "case {:?}: expected the model to report the declared document, got {model:?}",
            case.case
        );
        match case.type_name {
            QUEUE_INLINE_POLICY => assert_eq!(
                model["Queue"],
                json!(urls[0]),
                "case {:?}: expected the model to name its queue, got {model:?}",
                case.case
            ),
            _ => {
                assert_eq!(
                    model["Queues"],
                    json!(urls),
                    "case {:?}: expected the model to name its queues, got {model:?}",
                    case.case
                );
                assert_eq!(
                    model["Id"],
                    json!(expected),
                    "case {:?}: expected the model to carry its own identifier, got {model:?}",
                    case.case
                );
            }
        }

        // A listing of the type reports the policy of every queue that carries one, under that
        // queue's own url.
        let listed: Vec<String> = descriptions(&emulator.list(case.type_name, None, None).await)
            .iter()
            .map(|description| text(description, "Identifier"))
            .collect();
        for url in &urls {
            assert!(
                listed.contains(url),
                "case {:?}: expected the listing to report {url:?}, got {listed:?}",
                case.case
            );
        }

        // The delete is addressed by the same identifier, and takes the document away.
        emulator.delete_and_settle(case.type_name, &expected).await;
        for url in &urls {
            let carried = carried_policy(&emulator, url).await;
            assert_eq!(
                carried, None,
                "case {:?}: expected {url:?} to carry no policy once the resource is deleted, \
                 got {carried:?}",
                case.case
            );
        }
        let (status, body) = emulator.get(case.type_name, &expected).await;
        assert_eq!(
            (status, code(&body).as_str()),
            (400, "ResourceNotFoundException"),
            "case {:?}: expected the deleted policy to read as not found, got {status} with \
             {body:?}",
            case.case
        );
    }
}

/// A policy applied through Cloud Control API is the policy in force: a document denying the
/// send action stops a send, and the queue takes sends again once the resource is deleted.
///
/// This is why the identifier has to be the queue's: the only thing that makes the deny stop is
/// deleting the resource, which a client can only address by the handle the create reported.
#[tokio::test]
async fn a_policy_applied_through_cloud_control_decides_the_owning_services_own_calls() {
    let emulator = Emulator::with_sqs();
    let url = create_native(&emulator, "policy-in-force", &json!({})).await;
    let send = json!({ "QueueUrl": url, "MessageBody": "the body under test" });

    let (status, body) = emulator.sqs("SendMessage", send.clone()).await;
    assert_eq!(
        status, 200,
        "before the policy: expected the send to be taken, got {status} with {body:?}"
    );

    let identifier = emulator
        .provision(
            QUEUE_POLICY,
            &json!({ "Queues": [url], "PolicyDocument": document("Deny") }),
        )
        .await;
    assert_eq!(
        identifier, url,
        "expected the policy to be identified by its queue ({url:?}), got {identifier:?}"
    );

    let (status, body) = emulator.sqs("SendMessage", send.clone()).await;
    assert_eq!(
        (status, code(&body).as_str()),
        (403, "com.amazon.coral.service#AccessDeniedException"),
        "under the deny: expected the send to be refused, got {status} with {body:?}"
    );

    emulator.delete_and_settle(QUEUE_POLICY, &identifier).await;
    let (status, body) = emulator.sqs("SendMessage", send).await;
    assert_eq!(
        status, 200,
        "after the policy was deleted: expected the send to be taken again, got {status} with \
         {body:?}"
    );
}

/// An update replaces the document under the SAME identifier: the resource is still the policy
/// of the same queue, and what the owning service holds is the new document.
#[tokio::test]
async fn an_update_rewrites_the_document_under_the_identifier_the_create_reported() {
    let emulator = Emulator::with_sqs();
    for type_name in [QUEUE_POLICY, QUEUE_INLINE_POLICY] {
        let label = format!("policy-update-{}", type_name.to_lowercase().replace("::", "-"));
        let url = create_native(&emulator, &label, &json!({})).await;
        let case = Case {
            case: type_name,
            type_name,
            queues: 1,
            as_text: false,
            effect: "Deny",
        };
        let urls = vec![url.clone()];
        let identifier = emulator
            .provision(type_name, &desired_state(&case, &urls, &document("Deny")))
            .await;
        assert_eq!(
            identifier, url,
            "{type_name}: expected the policy to be identified by its queue, got {identifier:?}"
        );

        let replacement = document("Allow");
        let patched = emulator
            .update_and_settle(
                type_name,
                &identifier,
                &json!([{ "op": "replace", "path": "/PolicyDocument", "value": replacement }]),
            )
            .await;
        let reported = text(&patched, "Identifier");
        assert_eq!(
            reported, identifier,
            "{type_name}: expected the update to keep the identifier {identifier:?}, got \
             {reported:?}"
        );
        let carried = carried_policy(&emulator, &url).await;
        assert_eq!(
            carried.as_ref(),
            Some(&replacement),
            "{type_name}: expected Amazon SQS to hold the replacement document, got {carried:?}"
        );
    }
}
