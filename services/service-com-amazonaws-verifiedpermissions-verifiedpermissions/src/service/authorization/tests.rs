// SPDX-License-Identifier: CC0-1.0

//! What the gate in front of every operation decides, asked of the decision itself rather
//! than over the wire: the suite
//! `core/router/tests/all/verifiedpermissions_alias_identity_authorization.rs` drives the
//! same rule end to end, through really created roles, really assumed sessions and really
//! created aliases.

use super::*;

/// The Region the rows are signed for; an alias name is scoped to the account and Region,
/// so the alias ARN carries it.
const REGION: &str = "us-west-2";

/// A well-formed policy store id of `PolicyStoreId`'s own alphabet
/// (`^[a-zA-Z0-9-/_]*$`), and an alias of it carrying the documented prefix.
const STORE_ID: &str = "PSEXAMPLEabcdefg111111";
const ALIAS_NAME: &str = "policy-store-alias/example-policy-store";

/// Another store, and another alias, which no row addresses: the decoys a statement names
/// INSTEAD.
const OTHER_STORE_ID: &str = "PSEXAMPLEabcdefg222222";
const OTHER_ALIAS_NAME: &str = "policy-store-alias/another-policy-store";

/// This service's IAM action namespace, which every action a row asks about is published
/// under.
const NAMESPACE: &str = crate::state::ARN_SERVICE;

/// The operation most rows ask about: an authorization decision over a store, which is
/// performed on the STORE whichever way the request addressed it.
const OVER_THE_STORE: &str = "IsAuthorized";

/// The principal every row signs as — an assumed-role session, as a refusal names it.
fn principal() -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/alias-probe/session",
        ::engine::emulator_account_id()
    )
}

/// The IAM action `operation` is performed under.
fn action(operation: &str) -> String {
    iam::iam_action(NAMESPACE, operation)
}

/// A caller carrying `statements` as its one identity-based document, and nothing else: no
/// boundary, no scope, no unreadable attachment, and not the account's own credential — so
/// the decision rests on that document alone.
fn caller_carrying(statements: Value) -> Caller {
    Caller {
        arn: principal(),
        documents: vec![document(statements)],
        ..Caller::default()
    }
}

/// One policy document holding `statements`.
fn document(statements: Value) -> String {
    ::serde_json::json!({ "Version": "2012-10-17", "Statement": statements }).to_string()
}

/// One statement.
fn statement(effect: &str, action: &str, resource: &str) -> Value {
    ::serde_json::json!({ "Effect": effect, "Action": action, "Resource": resource })
}

/// The ARNs a request addressed to the store BY ID carries.
fn by_id() -> Addressed {
    Addressed {
        store: Some(crate::state::policy_store_arn(STORE_ID)),
        ..Addressed::default()
    }
}

/// The ARNs a request addressed to the same store THROUGH its alias carries.
fn through_alias() -> Addressed {
    Addressed {
        store: Some(crate::state::policy_store_arn(STORE_ID)),
        alias: Some(crate::state::alias_arn(REGION, ALIAS_NAME)),
        alias_is_the_resource: false,
    }
}

/// The ARNs a request whose SUBJECT is the alias itself carries.
fn of_the_alias() -> Addressed {
    Addressed {
        alias_is_the_resource: true,
        ..through_alias()
    }
}

/// RULE: an `Allow` has to be about a resource the action is performed ON — the policy
/// store, for every action over a store and its contents — so a document naming only an
/// alias ARN grants nothing on the store that alias points at, whichever way the request
/// addressed it.
#[test]
fn a_grant_over_a_store_has_to_name_that_store() {
    let store_arn = crate::state::policy_store_arn(STORE_ID);
    let alias_arn = crate::state::alias_arn(REGION, ALIAS_NAME);
    let action = action(OVER_THE_STORE);
    let default_deny = Some(not_authorized(
        &principal(),
        &action,
        &store_arn,
        &iam::no_identity_policy_allows(&action),
    ));

    // (case, the document in force, what the request addressed, the refusal it earns)
    let rows: Vec<(&str, Value, Addressed, Option<String>)> = vec![
        (
            "nothing granted at all, addressed by id",
            ::serde_json::json!([]),
            by_id(),
            default_deny.clone(),
        ),
        (
            "granted on the alias ARN only, addressed through that alias",
            ::serde_json::json!([statement("Allow", "verifiedpermissions:*", &alias_arn)]),
            through_alias(),
            default_deny.clone(),
        ),
        (
            "granted on the alias ARN only, addressed to the store by id",
            ::serde_json::json!([statement("Allow", "verifiedpermissions:*", &alias_arn)]),
            by_id(),
            default_deny.clone(),
        ),
        (
            "granted on another store only, addressed by id",
            ::serde_json::json!([statement(
                "Allow",
                "verifiedpermissions:*",
                &crate::state::policy_store_arn(OTHER_STORE_ID),
            )]),
            by_id(),
            default_deny,
        ),
        (
            "granted on the store, addressed through its alias",
            ::serde_json::json!([statement("Allow", "verifiedpermissions:*", &store_arn)]),
            through_alias(),
            None,
        ),
        (
            "granted on the store, addressed by id",
            ::serde_json::json!([statement("Allow", "verifiedpermissions:*", &store_arn)]),
            by_id(),
            None,
        ),
        (
            "granted on every resource, addressed through the alias",
            ::serde_json::json!([statement("Allow", "verifiedpermissions:*", "*")]),
            through_alias(),
            None,
        ),
        (
            "granted on every resource, addressed by id",
            ::serde_json::json!([statement("Allow", "verifiedpermissions:*", "*")]),
            by_id(),
            None,
        ),
        (
            "denied on the store ARN beneath a wildcard allow, addressed through the alias",
            ::serde_json::json!([
                statement("Allow", "verifiedpermissions:*", "*"),
                statement("Deny", "verifiedpermissions:*", &store_arn),
            ]),
            through_alias(),
            Some(not_authorized(
                &principal(),
                &action,
                &store_arn,
                iam::IDENTITY_POLICY_EXPLICIT_DENY,
            )),
        ),
    ];

    for (case, statements, addressed, expected) in rows {
        let reached = decided(
            &caller_carrying(statements),
            NAMESPACE,
            OVER_THE_STORE,
            &addressed,
        );
        assert_eq!(
            reached, expected,
            "case {case:?}: expected {expected:?}, got {reached:?}"
        );
    }
}

/// RULE: addressing a request THROUGH an alias performs the READ of that alias the service
/// resolves it with, so a document explicitly denying that read on the alias ARN blocks
/// every request addressed through it — and nothing addressed to the policy store directly,
/// which resolves no alias. The refusal names that read and the alias.
#[test]
fn a_deny_of_the_alias_read_blocks_the_requests_addressed_through_it() {
    let alias_arn = crate::state::alias_arn(REGION, ALIAS_NAME);
    let store_arn = crate::state::policy_store_arn(STORE_ID);
    let read = action(ALIAS_RESOLUTION_OPERATION);
    let blocked = Some(not_authorized(
        &principal(),
        &read,
        &alias_arn,
        iam::IDENTITY_POLICY_EXPLICIT_DENY,
    ));

    // Every row grants the whole service on every resource, so what it is left deciding is
    // the deny beneath that grant. (case, the deny's action, the deny's resource, what the
    // request addressed, the refusal it earns)
    let rows: Vec<(&str, &str, String, Addressed, Option<String>)> = vec![
        (
            "the alias read denied on that alias, addressed through it",
            "verifiedpermissions:GetPolicyStoreAlias",
            alias_arn.clone(),
            through_alias(),
            blocked.clone(),
        ),
        (
            "every action denied on that alias, addressed through it",
            "verifiedpermissions:*",
            alias_arn.clone(),
            through_alias(),
            blocked.clone(),
        ),
        (
            "the alias read denied on that alias, addressed to the store by id",
            "verifiedpermissions:GetPolicyStoreAlias",
            alias_arn.clone(),
            by_id(),
            None,
        ),
        (
            "the alias read denied on ANOTHER alias, addressed through this one",
            "verifiedpermissions:GetPolicyStoreAlias",
            crate::state::alias_arn(REGION, OTHER_ALIAS_NAME),
            through_alias(),
            None,
        ),
        (
            // The operation itself is performed on the STORE, so a deny of it scoped to the
            // alias ARN is about no resource this request acts on.
            "the operation denied on that alias, addressed through it",
            "verifiedpermissions:IsAuthorized",
            alias_arn.clone(),
            through_alias(),
            None,
        ),
        (
            "the alias read denied on the STORE, addressed through the alias",
            "verifiedpermissions:GetPolicyStoreAlias",
            store_arn,
            through_alias(),
            None,
        ),
    ];

    for (case, denied_action, denied_resource, addressed, expected) in rows {
        let caller = caller_carrying(::serde_json::json!([
            statement("Allow", "verifiedpermissions:*", "*"),
            statement("Deny", denied_action, &denied_resource),
        ]));
        let reached = decided(&caller, NAMESPACE, OVER_THE_STORE, &addressed);
        assert_eq!(
            reached, expected,
            "case {case:?}: expected {expected:?}, got {reached:?}"
        );
    }
}

/// RULE: where the ALIAS itself is the resource the operation acts on — its own read or
/// deletion — a grant naming the alias ARN grants it, and so does one naming the store the
/// alias belongs to; an explicit deny on the alias still refuses.
#[test]
fn an_operation_whose_subject_is_the_alias_may_be_granted_on_the_alias() {
    let store_arn = crate::state::policy_store_arn(STORE_ID);
    let alias_arn = crate::state::alias_arn(REGION, ALIAS_NAME);
    let action = action(ALIAS_RESOLUTION_OPERATION);
    let rows: Vec<(&str, Value, Option<String>)> = vec![
        (
            "granted on the alias ARN",
            ::serde_json::json!([statement("Allow", "verifiedpermissions:*", &alias_arn)]),
            None,
        ),
        (
            "granted on the store the alias belongs to",
            ::serde_json::json!([statement("Allow", "verifiedpermissions:*", &store_arn)]),
            None,
        ),
        (
            "granted on another store only",
            ::serde_json::json!([statement(
                "Allow",
                "verifiedpermissions:*",
                &crate::state::policy_store_arn(OTHER_STORE_ID),
            )]),
            Some(not_authorized(
                &principal(),
                &action,
                &alias_arn,
                &iam::no_identity_policy_allows(&action),
            )),
        ),
        (
            "denied on the alias ARN beneath a wildcard allow",
            ::serde_json::json!([
                statement("Allow", "verifiedpermissions:*", "*"),
                statement("Deny", "verifiedpermissions:*", &alias_arn),
            ]),
            Some(not_authorized(
                &principal(),
                &action,
                &alias_arn,
                iam::IDENTITY_POLICY_EXPLICIT_DENY,
            )),
        ),
    ];
    for (case, statements, expected) in rows {
        let reached = decided(
            &caller_carrying(statements),
            NAMESPACE,
            ALIAS_RESOLUTION_OPERATION,
            &of_the_alias(),
        );
        assert_eq!(
            reached, expected,
            "case {case:?}: expected {expected:?}, got {reached:?}"
        );
    }
}

/// RULE: a request whose input binds no resource of this service is judged against the
/// any-resource wildcard, where the grant question is whether any readable `Allow` covers
/// the action at all — and its refusal names no resource.
#[test]
fn a_request_addressing_no_resource_is_judged_against_every_resource() {
    let listing = "ListPolicyStores";
    let action = action(listing);
    let rows: Vec<(&str, Value, Option<String>)> = vec![
        (
            "nothing granted at all",
            ::serde_json::json!([]),
            Some(not_authorized(
                &principal(),
                &action,
                ANY_RESOURCE,
                &iam::no_identity_policy_allows(&action),
            )),
        ),
        (
            "an allow scoped to one store, which this request does not name",
            ::serde_json::json!([statement(
                "Allow",
                "verifiedpermissions:*",
                &crate::state::policy_store_arn(STORE_ID),
            )]),
            None,
        ),
        (
            "an explicit deny of the action",
            ::serde_json::json!([
                statement("Allow", "verifiedpermissions:*", "*"),
                statement("Deny", "verifiedpermissions:ListPolicyStores", "*"),
            ]),
            Some(not_authorized(
                &principal(),
                &action,
                ANY_RESOURCE,
                iam::IDENTITY_POLICY_EXPLICIT_DENY,
            )),
        ),
    ];
    for (case, statements, expected) in rows {
        let reached = decided(
            &caller_carrying(statements),
            NAMESPACE,
            listing,
            &Addressed::default(),
        );
        assert_eq!(
            reached, expected,
            "case {case:?}: expected {expected:?}, got {reached:?}"
        );
    }
    let stated = not_authorized(
        &principal(),
        &action,
        ANY_RESOURCE,
        &iam::no_identity_policy_allows(&action),
    );
    assert!(
        !stated.contains("on resource:"),
        "case \"the sentence\": a request addressing no resource names none, got {stated:?}"
    );
}

/// RULE: the session policies the caller's credential was MINTED with cap what its
/// identity-based documents grant: a call they do not allow on a resource the action is
/// performed on is refused even where those documents allow it, and an explicit deny in
/// them refuses it outright — including the read of the alias a request came through.
#[test]
fn the_scope_the_credential_was_minted_with_caps_the_grant() {
    let alias_arn = crate::state::alias_arn(REGION, ALIAS_NAME);
    let store_arn = crate::state::policy_store_arn(STORE_ID);
    let action = action(OVER_THE_STORE);
    let read = action_of_the_alias_read();
    // (case, the session policy the mint passed, the refusal it earns)
    let rows: Vec<(&str, Option<Value>, Option<String>)> = vec![
        ("no session policy at all", None, None),
        (
            "a session policy allowing every resource",
            Some(::serde_json::json!([statement(
                "Allow",
                "verifiedpermissions:*",
                "*"
            )])),
            None,
        ),
        (
            "a session policy denying the read of the alias the request came through",
            Some(::serde_json::json!([
                statement("Allow", "verifiedpermissions:*", "*"),
                statement(
                    "Deny",
                    "verifiedpermissions:GetPolicyStoreAlias",
                    &alias_arn
                ),
            ])),
            Some(not_authorized(
                &principal(),
                &read,
                &alias_arn,
                iam::SESSION_POLICY_EXPLICIT_DENY,
            )),
        ),
        (
            "a session policy naming another store only",
            Some(::serde_json::json!([statement(
                "Allow",
                "verifiedpermissions:*",
                &crate::state::policy_store_arn(OTHER_STORE_ID),
            )])),
            Some(not_authorized(
                &principal(),
                &action,
                &store_arn,
                &iam::no_session_policy_allows(&action),
            )),
        ),
    ];
    for (case, session_policy, expected) in rows {
        let mut caller =
            caller_carrying(::serde_json::json!([statement("Allow", "verifiedpermissions:*", "*")]));
        caller.scope = iam_store::session_scoping_documents(
            None,
            &iam_store::SessionPolicies {
                inline: session_policy.map(document),
                ..iam_store::SessionPolicies::default()
            },
        );
        let reached = decided(&caller, NAMESPACE, OVER_THE_STORE, &through_alias());
        assert_eq!(
            reached, expected,
            "case {case:?}: expected {expected:?}, got {reached:?}"
        );
    }
}

/// The IAM action of the alias read, spelled through the same namespace the gate uses.
fn action_of_the_alias_read() -> String {
    action(ALIAS_RESOLUTION_OPERATION)
}

/// RULE: which ARNs a request addresses is decided by the member the MODEL binds the
/// reference to, and an alias reference addresses the alias AND the store it points at.
#[test]
fn the_addressed_arns_are_the_ones_the_bound_member_names() {
    let store_arn = crate::state::policy_store_arn(STORE_ID);
    let alias_arn = crate::state::alias_arn(REGION, ALIAS_NAME);
    // The alias -> store mapping this service's own store answers, for a row that resolves.
    let resolves = |reference: &str| (reference == ALIAS_NAME).then(|| STORE_ID.to_string());
    let resolves_nothing = |_: &str| None;

    // (case, how the operation binds its reference, the request body, what it addresses)
    let rows: Vec<(&str, Addressing, Value, Addressed)> = vec![
        (
            "a store reference naming an id",
            Addressing::StoreReference,
            ::serde_json::json!({ POLICY_STORE_MEMBER: STORE_ID }),
            by_id(),
        ),
        (
            "a store reference naming an alias",
            Addressing::StoreReference,
            ::serde_json::json!({ POLICY_STORE_MEMBER: ALIAS_NAME }),
            through_alias(),
        ),
        (
            "an alias call naming its alias",
            Addressing::AliasName,
            ::serde_json::json!({ ALIAS_MEMBER: ALIAS_NAME }),
            of_the_alias(),
        ),
        (
            "an alias creation naming the store and the alias",
            Addressing::StoreIdAndAlias,
            ::serde_json::json!({ POLICY_STORE_MEMBER: STORE_ID, ALIAS_MEMBER: ALIAS_NAME }),
            through_alias(),
        ),
        (
            "an alias name without the documented prefix",
            Addressing::AliasName,
            ::serde_json::json!({ ALIAS_MEMBER: "example-policy-store" }),
            Addressed::default(),
        ),
        (
            "a tag call naming a policy store by ARN",
            Addressing::ResourceArn,
            ::serde_json::json!({ RESOURCE_ARN_MEMBER: &store_arn }),
            by_id(),
        ),
        (
            "a tag call naming an alias by ARN",
            Addressing::ResourceArn,
            ::serde_json::json!({ RESOURCE_ARN_MEMBER: &alias_arn }),
            of_the_alias(),
        ),
        (
            "a tag call naming another service's ARN",
            Addressing::ResourceArn,
            ::serde_json::json!({ RESOURCE_ARN_MEMBER: "arn:aws:kms:us-west-2:000000000000:key/abc" }),
            Addressed::default(),
        ),
        (
            "an operation binding no reference, whatever the body carries",
            Addressing::NoResource,
            ::serde_json::json!({ POLICY_STORE_MEMBER: STORE_ID, ALIAS_MEMBER: ALIAS_NAME }),
            Addressed::default(),
        ),
        (
            "a body carrying no member at all",
            Addressing::StoreReference,
            ::serde_json::json!({}),
            Addressed::default(),
        ),
        (
            "a body that is not a JSON object",
            Addressing::StoreReference,
            ::serde_json::json!([]),
            Addressed::default(),
        ),
    ];
    for (case, addressing, body, expected) in rows {
        let reached = addressed(addressing, &body, REGION, &resolves);
        assert_eq!(
            reached, expected,
            "case {case:?}: expected {expected:?}, got {reached:?}"
        );
    }

    // An alias nothing resolves addresses the alias alone: there is no store to grant on,
    // so the grant question falls back to the any-resource reading.
    let unresolved = addressed(
        Addressing::AliasName,
        &::serde_json::json!({ ALIAS_MEMBER: ALIAS_NAME }),
        REGION,
        &resolves_nothing,
    );
    assert_eq!(
        unresolved,
        Addressed {
            store: None,
            alias: Some(alias_arn.clone()),
            alias_is_the_resource: true,
        },
        "case \"an alias that resolves to no store\": expected the alias alone, got {unresolved:?}"
    );
    assert_eq!(
        through_alias().granting(),
        vec![store_arn.as_str()],
        "case \"a request through an alias\": only the store can carry the grant"
    );
    assert_eq!(
        of_the_alias().granting(),
        vec![alias_arn.as_str(), store_arn.as_str()],
        "case \"a request about the alias itself\": either ARN can carry the grant"
    );
    assert_eq!(
        through_alias().resolved_through(),
        Some(alias_arn.as_str()),
        "case \"a request through an alias\": the alias it resolved is read"
    );
    assert_eq!(
        of_the_alias().resolved_through(),
        None,
        "case \"a request about the alias itself\": its own action IS that read"
    );
}
