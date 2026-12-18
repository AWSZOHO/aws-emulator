// SPDX-License-Identifier: CC0-1.0

//! What this gate asks the shared evaluator, and the sentence it words a refusal with.
//!
//! The whole decision end to end — over the wire, with real sessions, real policies and real
//! streams — is pinned by `tests/all/caller_identity_authorization.rs`; what is pinned here is
//! the part that is a pure function of the documents, the resource and the context, so each
//! row can state one policy shape rather than a session.

use super::*;

/// A document allowing `action` on `resource`, optionally under `condition`.
fn allow(action: &str, resource: &str, condition: Option<&str>) -> String {
    let clause = condition.map_or(String::new(), |condition| format!(r#","Condition":{condition}"#));
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"{action}",
         "Resource":"{resource}"{clause}}}]}}"#
    )
}

/// The ARN of one stream of this account in one Region, as this gate builds it.
fn arn_of(region: &str, name: &str) -> String {
    stream_arn(region, name)
}

/// RULE: the action this gate asks about carries this service's OWN namespace, so a document
/// scoped to another service's actions states nothing about it.
#[test]
fn the_action_asked_about_carries_this_services_namespace() {
    for operation in [
        "CreateDeliveryStream",
        "DeleteDeliveryStream",
        "DescribeDeliveryStream",
        "ListDeliveryStreams",
        "ListTagsForDeliveryStream",
        "PutRecord",
        "PutRecordBatch",
        "StartDeliveryStreamEncryption",
        "StopDeliveryStreamEncryption",
        "TagDeliveryStream",
        "UntagDeliveryStream",
        "UpdateDestination",
    ] {
        let action = action_for(operation);
        assert_eq!(
            action,
            format!("firehose:{operation}"),
            "case {operation:?}: expected this service's namespace, got {action:?}"
        );
    }
    // Another namespace grants nothing here, however close its name: a caller holding only
    // `kinesis:*` is refused every action of this service.
    let caller = Caller {
        arn: "arn:aws:iam::000000000000:user/reader".to_string(),
        documents: vec![allow("kinesis:*", EVERY_RESOURCE, None)],
        ..Caller::default()
    };
    assert_eq!(
        iam::identity_decision(
            &caller.documents,
            &iam::Request::new("kinesis:ListStreams", EVERY_RESOURCE, &[])
        ),
        Decision::Allowed,
        "case \"the namespace the document names\": the document under test must allow it"
    );
    assert!(
        caller
            .refusal(&action_for("ListDeliveryStreams"), EVERY_RESOURCE, &[])
            .is_some(),
        "case \"another service's namespace\": expected no grant for this service's action"
    );
}

/// RULE: a request that addresses NO resource of its own is granted only by a statement whose
/// own resource element covers every resource and whose condition the request satisfies — so a
/// grant written about particular streams, and one conditioned on what a stream carries,
/// authorizes none of it, while the same policy still authorizes a stream-addressed action.
///
/// The rows differ along what the rule generalises over: which resource a grant names, whether
/// it carries a condition, and whether the REQUEST addresses a resource at all.
#[test]
fn a_resourceless_action_is_granted_only_over_every_resource() {
    const REGION: &str = "us-west-2";
    const TAG_KEY: &str = "owner";
    const TAG_VALUE: &str = "search";
    let stream = arn_of(REGION, "orders");
    let list = action_for("ListDeliveryStreams");
    let describe = action_for("DescribeDeliveryStream");
    let tagged: Vec<(String, String)> = vec![(
        format!("aws:ResourceTag/{TAG_KEY}"),
        TAG_VALUE.to_string(),
    )];
    let tag_condition = format!(r#"{{"StringEquals":{{"aws:ResourceTag/{TAG_KEY}":"{TAG_VALUE}"}}}}"#);
    // (case, the document in force, whether the resource-less call is granted, whether the
    // stream-addressed call on the tagged stream is granted)
    let rows: &[(&str, String, bool, bool)] = &[
        (
            "an unconditional allow over every resource",
            allow("firehose:*", EVERY_RESOURCE, None),
            true,
            true,
        ),
        (
            "an allow over every resource conditioned on a resource tag",
            allow("firehose:*", EVERY_RESOURCE, Some(&tag_condition)),
            false,
            true,
        ),
        (
            "an allow scoped to the one stream",
            allow("firehose:*", &stream, None),
            false,
            true,
        ),
        (
            "an allow scoped to every stream of the account",
            allow("firehose:*", &arn_of(REGION, "*"), None),
            false,
            true,
        ),
        (
            "an allow of another action over every resource",
            allow(&describe, EVERY_RESOURCE, None),
            false,
            true,
        ),
        ("no document at all", String::new(), false, false),
    ];
    for (case, document, lists, describes) in rows {
        let caller = Caller {
            arn: "arn:aws:sts::000000000000:assumed-role/reader/session".to_string(),
            documents: if document.is_empty() {
                Vec::new()
            } else {
                vec![document.clone()]
            },
            ..Caller::default()
        };
        let listed = caller.refusal(&list, EVERY_RESOURCE, &[]);
        assert_eq!(
            listed.is_none(),
            *lists,
            "case {case:?}: expected the resource-less call to be {}, got {listed:?}",
            if *lists { "served" } else { "refused" }
        );
        let described = caller.refusal(&describe, &stream, &tagged);
        assert_eq!(
            described.is_none(),
            *describes,
            "case {case:?}: expected the stream-addressed call to be {}, got {described:?}",
            if *describes { "served" } else { "refused" }
        );
    }
}

/// RULE: a grant conditioned on a resource tag holds for exactly the tag the addressed
/// resource carries, so the same document decides differently for two streams.
#[test]
fn a_resource_tag_clause_is_decided_from_the_addressed_streams_tags() {
    const REGION: &str = "eu-west-3";
    let condition = r#"{"StringEquals":{"aws:ResourceTag/stage":"prod"}}"#;
    let caller = Caller {
        arn: "arn:aws:iam::000000000000:user/operator".to_string(),
        documents: vec![allow("firehose:PutRecord", EVERY_RESOURCE, Some(condition))],
        ..Caller::default()
    };
    let action = action_for("PutRecord");
    /// One row: the case, the tags the addressed stream holds, and whether the call is
    /// granted.
    type Row = (&'static str, Vec<(String, String)>, bool);
    let rows: &[Row] = &[
        (
            "the tag the clause names",
            vec![("stage".to_string(), "prod".to_string())],
            true,
        ),
        (
            "the same key with another value",
            vec![("stage".to_string(), "staging".to_string())],
            false,
        ),
        (
            "another key with the value the clause names",
            vec![("tier".to_string(), "prod".to_string())],
            false,
        ),
        ("a stream carrying no tag at all", Vec::new(), false),
    ];
    for (case, tags, granted) in rows {
        let addressed = Addressed {
            resource: arn_of(REGION, "events"),
            resource_tags: tags.clone(),
        };
        let context = condition_context(&Value::Null, &addressed);
        let answer = caller.refusal(&action, &addressed.resource, &context);
        assert_eq!(
            answer.is_none(),
            *granted,
            "case {case:?}: expected the call to be {}, got {answer:?}",
            if *granted { "served" } else { "refused" }
        );
    }
}

/// RULE: the refusal states IAM's own sentence — the principal, the action, the resource the
/// request addressed where it addressed one, and which of IAM's rules withheld the grant.
#[test]
fn the_refusal_states_iams_own_sentence() {
    let principal = "arn:aws:sts::000000000000:assumed-role/reader/session";
    let stream = arn_of("us-east-1", "orders");
    let list = action_for("ListDeliveryStreams");
    let put = action_for("PutRecord");
    let caller = Caller {
        arn: principal.to_string(),
        ..Caller::default()
    };
    let stated = caller
        .refusal(&list, EVERY_RESOURCE, &[])
        .expect("a caller with no document at all is refused");
    assert_eq!(
        stated,
        format!(
            "User: {principal} is not authorized to perform: {list} because no identity-based \
             policy allows the {list} action"
        ),
        "case \"a call addressing no resource\": expected IAM's wording, got {stated:?}"
    );
    let stated = caller
        .refusal(&put, &stream, &[])
        .expect("a caller with no document at all is refused");
    assert_eq!(
        stated,
        format!(
            "User: {principal} is not authorized to perform: {put} on resource: {stream} because \
             no identity-based policy allows the {put} action"
        ),
        "case \"a call addressing a stream\": expected IAM's wording, got {stated:?}"
    );
    // An explicit deny beside a grant is a fact about the document, so the clause names it
    // rather than the action.
    let denied = Caller {
        documents: vec![format!(
            r#"{{"Statement":[
             {{"Effect":"Allow","Action":"firehose:*","Resource":"*"}},
             {{"Effect":"Deny","Action":"{put}","Resource":"{stream}"}}]}}"#
        )],
        ..caller.clone()
    };
    let stated = denied
        .refusal(&put, &stream, &[])
        .expect("an explicit deny refuses");
    assert!(
        stated.ends_with(iam::IDENTITY_POLICY_EXPLICIT_DENY),
        "case \"an explicit deny\": expected the deny clause, got {stated:?}"
    );
    // A permissions boundary takes permissions away and grants none of its own, so a grant it
    // does not also allow is withheld — and the clause names the boundary.
    let capped = Caller {
        documents: vec![allow("firehose:*", EVERY_RESOURCE, None)],
        boundary: Some(allow("firehose:DescribeDeliveryStream", EVERY_RESOURCE, None)),
        ..caller.clone()
    };
    let stated = capped
        .refusal(&put, &stream, &[])
        .expect("a boundary that does not allow the action withholds the grant");
    assert!(
        stated.ends_with(&iam::no_permissions_boundary_allows(&put)),
        "case \"a boundary silent about the action\": expected the boundary clause, got \
         {stated:?}"
    );
    assert_eq!(
        capped.refusal(&action_for("DescribeDeliveryStream"), &stream, &[]),
        None,
        "case \"a boundary that allows the action\": expected the call to be served"
    );
}

/// RULE: the condition context carries the tags the REQUEST names as well as the ones the
/// addressed stream holds, so a grant scoped to the tags a caller submits is decided here.
#[test]
fn the_request_tags_reach_the_condition_context() {
    let request = ::serde_json::json!({
        "deliveryStreamName": "orders",
        "tags": [{"key": "owner", "value": "search"}],
        "tagKeys": ["retired"],
    });
    let context = condition_context(&request, &Addressed::default());
    for expected in [
        ("aws:RequestTag/owner".to_string(), "search".to_string()),
        ("aws:TagKeys".to_string(), "owner".to_string()),
        ("aws:TagKeys".to_string(), "retired".to_string()),
    ] {
        assert!(
            context.contains(&expected),
            "case {expected:?}: expected the key in the request's context, got {context:?}"
        );
    }
}
