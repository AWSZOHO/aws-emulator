// SPDX-License-Identifier: CC0-1.0

//! Where IAM states a constraint one of a LIST input's ELEMENTS broke, end to end over the
//! awsQuery wire.
//!
//! RULE under test: a constraint broken by a SCALAR ELEMENT of a list input member is stated
//! ONCE at the LIST member — `Value at '<the list member>' failed to satisfy constraint:
//! Member must satisfy constraint: [ … ]`, with no position, no `member` step and no value —
//! and what is nested there is the element shape's WHOLE declared constraint set, every
//! requirement an element has to satisfy rather than the one this element missed. Four
//! consequences the rows below read back:
//!
//! 1. which constraint the element broke does not change the clause: a value past the
//!    element's `@length` maximum, one under its minimum and one outside its `@pattern` or
//!    its enumerated set are all stated with the same set;
//! 2. neither does WHICH element broke it: the position is not in the clause, and two
//!    offending elements of one list are ONE validation error;
//! 3. the set carries the constraints the value SATISFIED as well, so it cannot be read off
//!    the failure — it is read off the model;
//! 4. a `@pattern` inside the set is quoted as AWS publishes one for a member, without the
//!    pair of anchors the model writes around a whole-value expression, and an enumerated set
//!    is stated in the order IAM publishes for that enum.
//!
//! What this rule does NOT cover, and the suites that own those: a constraint on the LIST
//! ITSELF (its own `@length`) keeps its own clause at that member, which the last suite here
//! reads back beside the grouped one; a value reached inside a STRUCTURE element keeps a
//! clause about itself at its own member path
//! (`tests/all/nested_member_clause_wording.rs`, `tests/all/nested_pattern_clause_wording.rs`);
//! and the members of an input ITSELF are `tests/all/validation_error_clauses.rs`'s.
//!
//! The rows differ along what the rule generalises over: which list member carries the
//! elements and which operation takes it (a tag-key list on three untagging writes, a
//! namespace list on a read, a thumbprint list on an update, an action-name list on a
//! simulation, a client-id list on a create, an entity filter on an authorization-details
//! read), which constraint class the element broke, how many elements broke one, and which
//! position they arrived at. Every set a row states comes from the model
//! (`smithy_query(query="shape",
//! shape="tagKeyListType,serviceNamespaceListType,thumbprintListType,ActionNameListType,clientIDListType,entityListType")`,
//! each of which reports its member's target and that member's constraints).
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does, so what is under test is the HTTP
//! behaviour (status, awsQuery error code, `Message`) rather than a handler called directly.
//! The awsQuery harness is the one `tests/all/user_lifecycle.rs` owns and every suite in this
//! crate shares.

use crate::role_lifecycle::{borrowed, param};
use crate::user_lifecycle::{account_id, call, element, error_code, router};

/// The ONE code this service answers every refusal of a request's input under, written out
/// rather than read from the implementation: what this suite pins is the code a client
/// branches on.
const VALUE_REFUSAL_CODE: &str = "ValidationError";

/// An identity policy with a single statement, for the rows that have to carry one.
const POLICY_DOCUMENT: &str =
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#;

/// The requirement an element of a list that is not `@sparse` carries: it has to be there.
/// None of this model's lists is declared `@sparse`, so every set below ends with it.
pub(crate) const PRESENT_ELEMENT: &str = "Member must not be null";

/// `tagKeyType`'s whole declared set, as a clause stated at a tag-key list nests it: length
/// 1..128 and the published character class, with the anchors the model writes around that
/// expression dropped.
pub(crate) const TAG_KEY_ELEMENT_SET: [&str; 4] = [
    "Member must have length less than or equal to 128",
    "Member must have length greater than or equal to 1",
    r"Member must satisfy regular expression pattern: [\p{L}\p{Z}\p{N}_.:/=+\-@]+",
    PRESENT_ELEMENT,
];

/// `serviceNamespaceType`'s whole declared set: length 1..64 and its own character class.
pub(crate) const SERVICE_NAMESPACE_ELEMENT_SET: [&str; 4] = [
    "Member must have length less than or equal to 64",
    "Member must have length greater than or equal to 1",
    r"Member must satisfy regular expression pattern: [\w-]*",
    PRESENT_ELEMENT,
];

/// `thumbprintType`'s whole declared set: one fixed width, stated as both bounds, and no
/// `@pattern` at all — so the set is what that shape declares and nothing invented beside it.
pub(crate) const THUMBPRINT_ELEMENT_SET: [&str; 3] = [
    "Member must have length less than or equal to 40",
    "Member must have length greater than or equal to 40",
    PRESENT_ELEMENT,
];

/// `ActionNameType`'s whole declared set: length 3..128, and no `@pattern`.
pub(crate) const ACTION_NAME_ELEMENT_SET: [&str; 3] = [
    "Member must have length less than or equal to 128",
    "Member must have length greater than or equal to 3",
    PRESENT_ELEMENT,
];

/// `clientIDType`'s whole declared set: length 1..255, and no `@pattern`.
const CLIENT_ID_ELEMENT_SET: [&str; 3] = [
    "Member must have length less than or equal to 255",
    "Member must have length greater than or equal to 1",
    PRESENT_ELEMENT,
];

/// The `EntityType` enum's whole declared set, as a clause stated at an entity filter nests
/// it: the admissible values, and nothing else — that shape declares no length and no
/// pattern. The order is the one the model declares, which is the order IAM states this set
/// in (`src/service/refusal_clauses.rs` carries the enums IAM states in an order of its own,
/// and this is not one of them).
const ENTITY_FILTER_ELEMENT_SET: [&str; 2] = [
    "Member must satisfy enum value set: [User, Role, Group, LocalManagedPolicy, \
     AWSManagedPolicy]",
    PRESENT_ELEMENT,
];

/// The whole message a refusal of one of a collection's elements carries: AWS's envelope over
/// the one clause, stated at `member`, nesting `requirements`.
///
/// Written out here rather than read from the implementation — what this suite pins is the
/// message AWS answers, so a reworded implementation has to fail here rather than agree with
/// itself. Shared with the two nested-clause suites, so the set of one member is spelled once
/// across this crate.
pub(crate) fn element_set_message(member: &str, requirements: &[&str]) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         Member must satisfy constraint: [{}]",
        requirements.join(", ")
    )
}

/// One row: the call to make, the whole message its refusal must carry, and the values the
/// request carried that the refusal must not echo.
struct ElementCase {
    case: &'static str,
    action: &'static str,
    params: Vec<(String, String)>,
    expected: String,
    unechoed: Vec<String>,
}

/// The `TagKeys.member.N` parameters for a key list given as literals, after `leading`.
fn key_params(leading: Vec<(String, String)>, keys: &[&str]) -> Vec<(String, String)> {
    let mut params = leading;
    for (index, key) in keys.iter().enumerate() {
        params.push(param(&format!("TagKeys.member.{}", index + 1), key));
    }
    params
}

/// The rows: one list member per family, broken in each way its element shape can be broken.
fn element_cases() -> Vec<ElementCase> {
    let role_arn = format!("arn:aws:iam::{}:role/a-role-not-held", account_id());
    let provider_arn = format!(
        "arn:aws:iam::{}:oidc-provider/example.com/not-held",
        account_id()
    );
    let over_long_key = "k".repeat(129);
    let over_long_namespace = "n".repeat(65);
    let over_long_client_id = "c".repeat(256);

    vec![
        // A tag-key list, broken each of the three ways `tagKeyType` can be broken, on three
        // operations and at three positions: one clause, the same one, every time.
        ElementCase {
            case: "a key past the published length, alone in the list",
            action: "UntagUser",
            params: key_params(vec![param("UserName", "a-user")], &[&over_long_key]),
            expected: element_set_message("tagKeys", &TAG_KEY_ELEMENT_SET),
            unechoed: vec![over_long_key.clone()],
        },
        ElementCase {
            case: "an empty key, under the published minimum, second in the list",
            action: "UntagRole",
            params: key_params(vec![param("RoleName", "a-role")], &["team", ""]),
            expected: element_set_message("tagKeys", &TAG_KEY_ELEMENT_SET),
            unechoed: Vec::new(),
        },
        ElementCase {
            case: "a key outside the published alphabet, third in the list",
            action: "UntagInstanceProfile",
            params: key_params(
                vec![param("InstanceProfileName", "a-profile")],
                &["team", "env", "no*stars"],
            ),
            expected: element_set_message("tagKeys", &TAG_KEY_ELEMENT_SET),
            unechoed: vec!["no*stars".to_string()],
        },
        // TWO offending keys, each breaking a DIFFERENT requirement of the same element
        // shape: still one validation error about one member.
        ElementCase {
            case: "two keys breaking two requirements of the same element shape",
            action: "UntagPolicy",
            params: key_params(
                vec![param(
                    "PolicyArn",
                    &format!("arn:aws:iam::{}:policy/a-policy-not-held", account_id()),
                )],
                &[&over_long_key, "no%percent"],
            ),
            expected: element_set_message("tagKeys", &TAG_KEY_ELEMENT_SET),
            unechoed: vec![over_long_key, "no%percent".to_string()],
        },
        // A namespace list on a READ, so the rule is not about tagging: both the bound and
        // the alphabet.
        ElementCase {
            case: "a namespace past the published length",
            action: "ListPoliciesGrantingServiceAccess",
            params: vec![
                param("Arn", &role_arn),
                param("ServiceNamespaces.member.1", &over_long_namespace),
            ],
            expected: element_set_message("serviceNamespaces", &SERVICE_NAMESPACE_ELEMENT_SET),
            unechoed: vec![over_long_namespace],
        },
        ElementCase {
            case: "a namespace outside the published alphabet, second in the list",
            action: "ListPoliciesGrantingServiceAccess",
            params: vec![
                param("Arn", &role_arn),
                param("ServiceNamespaces.member.1", "s3"),
                param("ServiceNamespaces.member.2", "not a namespace"),
            ],
            expected: element_set_message("serviceNamespaces", &SERVICE_NAMESPACE_ELEMENT_SET),
            unechoed: vec!["not a namespace".to_string()],
        },
        // A fixed-width element shape, broken at each end of the one bound it declares.
        ElementCase {
            case: "a thumbprint under the published width",
            action: "UpdateOpenIDConnectProviderThumbprint",
            params: vec![
                param("OpenIDConnectProviderArn", &provider_arn),
                param("ThumbprintList.member.1", &"a".repeat(39)),
            ],
            expected: element_set_message("thumbprintList", &THUMBPRINT_ELEMENT_SET),
            unechoed: vec!["a".repeat(39)],
        },
        ElementCase {
            case: "a thumbprint past the published width",
            action: "UpdateOpenIDConnectProviderThumbprint",
            params: vec![
                param("OpenIDConnectProviderArn", &provider_arn),
                param("ThumbprintList.member.1", &"a".repeat(41)),
            ],
            expected: element_set_message("thumbprintList", &THUMBPRINT_ELEMENT_SET),
            unechoed: vec!["a".repeat(41)],
        },
        // A list on a simulation, under its element's published minimum.
        ElementCase {
            case: "a simulated action name under the published length",
            action: "SimulateCustomPolicy",
            params: vec![
                param("PolicyInputList.member.1", POLICY_DOCUMENT),
                param("ActionNames.member.1", "qz"),
            ],
            expected: element_set_message("actionNames", &ACTION_NAME_ELEMENT_SET),
            unechoed: vec!["qz".to_string()],
        },
        // A list on a CREATE, past its element's published length.
        ElementCase {
            case: "a client id past the published length",
            action: "CreateOpenIDConnectProvider",
            params: vec![
                param("Url", "https://example.com"),
                param("ClientIDList.member.1", &over_long_client_id),
                param("ThumbprintList.member.1", &"a".repeat(40)),
            ],
            expected: element_set_message("clientIDList", &CLIENT_ID_ELEMENT_SET),
            unechoed: vec![over_long_client_id],
        },
        // An element shape whose only constraint is an enumerated SET, which the clause
        // nests exactly as it nests a bound or an expression.
        ElementCase {
            case: "an entity filter outside the admissible set",
            action: "GetAccountAuthorizationDetails",
            params: vec![param("Filter.member.1", "NotAnEntityType")],
            expected: element_set_message("filter", &ENTITY_FILTER_ELEMENT_SET),
            unechoed: vec!["NotAnEntityType".to_string()],
        },
    ]
}

/// RULE: a constraint broken by a scalar element of a list input is refused 400 under the one
/// input code, with ONE clause stated at the list member over the element shape's whole
/// declared set and nothing of the value.
#[tokio::test]
async fn a_broken_element_constraint_is_stated_at_the_list_member_over_the_whole_set() {
    let router = router();
    for ElementCase {
        case,
        action,
        params,
        expected,
        unechoed,
    } in element_cases()
    {
        let (status, body) = call(&router, action, &borrowed(&params)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, VALUE_REFUSAL_CODE,
            "case {case:?}: expected the code {VALUE_REFUSAL_CODE:?}, got {code:?}: {body}"
        );
        let message = element(&body, "Message");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        for value in unechoed {
            assert!(
                !body.contains(&value),
                "case {case:?}: the clause states no value, so the refusal must not echo \
                 {value:?}, got {body}"
            );
        }
        assert!(
            !message.contains(".member"),
            "case {case:?}: the clause names the list member and no element position, got \
             {message:?}"
        );
    }
}

/// RULE: the grouping is about a constraint the ELEMENTS break, so a constraint the LIST
/// ITSELF breaks keeps its own clause at that same member — the requirement the list declares,
/// not the set its elements have to satisfy.
#[tokio::test]
async fn a_constraint_the_list_itself_breaks_keeps_its_own_clause() {
    let router = router();
    // `tagKeyListType` is length 0..50 (`smithy_query(query="shape",
    // shape="tagKeyListType")`), so 51 well-formed keys break the list's own bound and no
    // element's.
    let keys: Vec<String> = (0..51).map(|index| format!("key-{index:02}")).collect();
    let named: Vec<&str> = keys.iter().map(String::as_str).collect();
    let params = key_params(vec![param("UserName", "a-user")], &named);
    let (status, body) = call(&router, "UntagUser", &borrowed(&params)).await;
    assert_eq!(status, 400, "expected HTTP 400, got {status}: {body}");
    let message = element(&body, "Message");
    assert_eq!(
        message,
        "1 validation error detected: Value at 'tagKeys' failed to satisfy constraint: Member \
         must have length less than or equal to 50",
        "expected the list's own bound to be stated, got {message:?}"
    );
}

/// RULE (control): the clause is about the FORM of an element, so a list whose elements are
/// all inside their published form reaches the handler — the refusal is not a blanket refusal
/// of the member.
#[tokio::test]
async fn a_list_whose_elements_are_inside_their_published_form_reaches_the_handler() {
    let router = router();

    // Keys spanning the published class, at both published length bounds, on a user the
    // account does not hold: the request passed the input walk, so what answers is the
    // modelled absence.
    let params = key_params(
        vec![param("UserName", "a-user-not-held")],
        &["k", &"k".repeat(128), "Cost Center_1.2:3/4=5+6-7@8"],
    );
    let (status, body) = call(&router, "UntagUser", &borrowed(&params)).await;
    assert_eq!(
        status, 404,
        "expected the absent user to be reported, got {status}: {body}"
    );
    let code = error_code(&body);
    assert_eq!(
        code, "NoSuchEntity",
        "expected the modelled absence code, got {code:?}: {body}"
    );

    // ...and the same for a namespace list whose elements are inside their own published
    // form, including one AT the published maximum length: what answers such a request is
    // the handler's own reading of the namespaces rather than a clause about the input.
    let role_arn = format!("arn:aws:iam::{}:role/a-role-not-held", account_id());
    let (status, body) = call(
        &router,
        "ListPoliciesGrantingServiceAccess",
        &[
            ("Arn", role_arn.as_str()),
            ("ServiceNamespaces.member.1", "s3"),
            ("ServiceNamespaces.member.2", &"s".repeat(64)),
        ],
    )
    .await;
    let code = error_code(&body);
    assert_ne!(
        code, VALUE_REFUSAL_CODE,
        "a namespace list inside its published form must reach the handler, got {status}: \
         {body}"
    );
    assert!(
        !element(&body, "Message").contains("failed to satisfy constraint"),
        "a namespace list inside its published form must carry no constraint clause, got \
         {status}: {body}"
    );
}
