// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH IDENTITY a REST API's resource policy grants to once the
//! account's IAM entities change under it.
//!
//! THE RULE UNDER TEST: a resource-based policy does not hold an identity principal as the
//! text the caller submitted — the save resolves the ARN to the identity's own unique id (a
//! role's `RoleId`, a user's `UserId`) and the grant is held against THAT entity. So the
//! member a read reports follows the entity: it is the ARN while the account still holds the
//! entity the grant was saved for, and that entity's unique id once it does not — after the
//! entity is deleted, and after an entity created again under the same name, which carries a
//! new unique id and is therefore a different identity. A value naming no identity of this
//! account (the wildcard, an account id, an account root, a service principal, an identity of
//! another account) binds nothing and is reported exactly as it was stored.
//!
//! The tables span what the rule generalises over: the ENTITY KIND the principal names (a
//! role and a user), the STATE of the account under the stored grant (the entity still held,
//! deleted, created again under the same name), the FORM of the principal (each of the values
//! that bind no identity), and the OPERATION the member is read through (`GetRestApi`, the
//! `GetRestApis` collection, and the `UpdateRestApi` patch that saves the document again,
//! which binds the identity the account holds at that moment).
//!
//! Every role and user lives in the IAM store of the SAME shared engine and is created and
//! deleted through AWS IAM's OWN API — so the unique ids under test are the ones
//! `iam:CreateRole`/`iam:CreateUser` minted, never values written here — and every api and
//! policy is written through this service's own control plane, so what is asserted is what a
//! client reading the member sees.

use serde_json::{json, Value};
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;

use crate::account_logging_role::{form_encoded, iam_query};
use crate::execute_api_data_plane::policy_document_of;
use crate::rest_api_lifecycle::{gateway_with_iam, page_items, string_member, Gateway};

/// The account every ARN below names, which is the account this emulator serves.
fn account() -> String {
    ::engine::emulator_account_id().to_string()
}

/// A REST API resource policy granting the invoke to `principal`, as a caller writes one.
fn granting(principal: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": principal },
            "Action": "execute-api:Invoke",
            "Resource": "*",
        }]
    })
}

/// `CreateRestApi` carrying `policy` as the api's resource policy; answers the api id.
async fn api_with_policy(gateway: &Gateway, name: &str, policy: &Value) -> String {
    let created = gateway
        .call(
            "POST",
            "/restapis",
            Some(json!({ "name": name, "policy": policy.to_string() })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "setup CreateRestApi({name:?}): expected 201, got {} with {:?}",
        created.status, created.body
    );
    string_member(&created.body, "id", name)
}

/// The ONE account principal the policy `api` reports names, read through `GetRestApi`: the
/// member is decoded as the stringified document it is and the value taken out of the
/// statement's own `Principal`, so the assertion is about the identity the grant names rather
/// than about the document's text.
async fn reported_principal(gateway: &Gateway, api: &str, case: &str) -> String {
    let read = gateway.call("GET", &format!("/restapis/{api}"), None).await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: expected GetRestApi to answer 200, got {} with {:?}",
        read.status, read.body
    );
    principal_of(&string_member(&read.body, "policy", case), case)
}

/// The same value as the `GetRestApis` collection reports it, so one stored document cannot be
/// reported two ways.
async fn listed_principal(gateway: &Gateway, api: &str, case: &str) -> String {
    let listed = gateway.call("GET", "/restapis", None).await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: expected GetRestApis to answer 200, got {} with {:?}",
        listed.status, listed.body
    );
    let item = page_items(&listed.body, case)
        .into_iter()
        .find(|item| item["id"].as_str() == Some(api))
        .unwrap_or_else(|| panic!("case {case:?}: expected the collection to carry api {api}"));
    principal_of(&string_member(&item, "policy", case), case)
}

/// The account principal a REPORTED `policy` member names.
fn principal_of(reported: &str, case: &str) -> String {
    let document = policy_document_of(reported, case);
    let parsed: Value = serde_json::from_str(&document)
        .unwrap_or_else(|error| panic!("case {case:?}: the document parses: {error}"));
    parsed["Statement"][0]["Principal"]["AWS"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the statement names an account principal"))
        .to_string()
}

/// `iam:CreateRole` for `name` under the default path, with a trust policy admitting the
/// account itself; the role's own `RoleId` is read back from the store IAM minted it in.
async fn create_role(gateway: &Gateway, name: &str) {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{}:root", account()) },
            "Action": "sts:AssumeRole",
        }]
    })
    .to_string();
    iam_query(
        gateway,
        &format!("CreateRole({name:?})"),
        format!(
            "Action=CreateRole&Version=2010-05-08&RoleName={}&Path=%2F&\
             AssumeRolePolicyDocument={}",
            form_encoded(name),
            form_encoded(&trust)
        ),
    )
    .await;
}

/// `iam:DeleteRole` for `name`.
async fn delete_role(gateway: &Gateway, name: &str) {
    iam_query(
        gateway,
        &format!("DeleteRole({name:?})"),
        format!(
            "Action=DeleteRole&Version=2010-05-08&RoleName={}",
            form_encoded(name)
        ),
    )
    .await;
}

/// `iam:CreateUser` for `name` under the default path.
async fn create_user(gateway: &Gateway, name: &str) {
    iam_query(
        gateway,
        &format!("CreateUser({name:?})"),
        format!(
            "Action=CreateUser&Version=2010-05-08&UserName={}&Path=%2F",
            form_encoded(name)
        ),
    )
    .await;
}

/// `iam:DeleteUser` for `name`.
async fn delete_user(gateway: &Gateway, name: &str) {
    iam_query(
        gateway,
        &format!("DeleteUser({name:?})"),
        format!(
            "Action=DeleteUser&Version=2010-05-08&UserName={}",
            form_encoded(name)
        ),
    )
    .await;
}

/// The `RoleId` IAM minted for the role `name`, read out of the store IAM holds it in — the
/// value a policy's grant is held against, never one written here.
fn role_unique_id(gateway: &Gateway, name: &str) -> String {
    let store = iam::service_state(gateway.engine()).expect("the IAM store");
    let held = store.lock();
    held.roles
        .get(&iam::name_key(name))
        .map(|role| role.role_id.clone())
        .unwrap_or_else(|| panic!("IAM holds the role {name:?} it was asked to create"))
}

/// The `UserId` IAM minted for the user `name`, read the same way.
fn user_unique_id(gateway: &Gateway, name: &str) -> String {
    let store = iam::service_state(gateway.engine()).expect("the IAM store");
    let held = store.lock();
    held.users
        .get(&iam::name_key(name))
        .map(|user| user.user_id.clone())
        .unwrap_or_else(|| panic!("IAM holds the user {name:?} it was asked to create"))
}

#[tokio::test]
async fn a_grant_follows_the_entity_it_was_saved_for() {
    let gateway = gateway_with_iam();
    // Rows differ along the ENTITY KIND the grant names: a role and a user, each created
    // through IAM's own API, each named by the ARN this account holds it under.
    let rows: Vec<(&str, String, String)> = vec![
        (
            "role",
            "rp-deployer".to_string(),
            format!("arn:aws:iam::{}:role/rp-deployer", account()),
        ),
        (
            "user",
            "rp-analyst".to_string(),
            format!("arn:aws:iam::{}:user/rp-analyst", account()),
        ),
    ];

    for (kind, name, principal) in &rows {
        if *kind == "role" {
            create_role(&gateway, name).await;
        } else {
            create_user(&gateway, name).await;
        }
        let bound = if *kind == "role" {
            role_unique_id(&gateway, name)
        } else {
            user_unique_id(&gateway, name)
        };
        let api = api_with_policy(&gateway, &format!("{kind}-grant"), &granting(principal)).await;

        // While the account holds the entity the grant was saved for, the member names the
        // ARN — the text the caller wrote.
        let case = format!("a {kind} the account holds");
        let read = reported_principal(&gateway, &api, &case).await;
        assert_eq!(
            &read, principal,
            "case {case:?}: expected the ARN back, got {read:?}"
        );
        let listed = listed_principal(&gateway, &api, &case).await;
        assert_eq!(
            listed, read,
            "case {case:?}: expected the collection to report what the read reports, got \
             {listed:?}"
        );

        // Once the entity is DELETED, the member names the unique id the grant is held
        // against, which names an entity that is gone and nothing else.
        if *kind == "role" {
            delete_role(&gateway, name).await;
        } else {
            delete_user(&gateway, name).await;
        }
        let case = format!("a deleted {kind}");
        let read = reported_principal(&gateway, &api, &case).await;
        assert_eq!(
            read, bound,
            "case {case:?}: expected the unique id {bound:?}, got {read:?}"
        );
        let listed = listed_principal(&gateway, &api, &case).await;
        assert_eq!(
            listed, read,
            "case {case:?}: expected the collection to report what the read reports, got \
             {listed:?}"
        );

        // An entity created again under the SAME NAME is a different identity — IAM mints it
        // a new unique id — so the stored grant still names the one it was saved for.
        if *kind == "role" {
            create_role(&gateway, name).await;
        } else {
            create_user(&gateway, name).await;
        }
        let successor = if *kind == "role" {
            role_unique_id(&gateway, name)
        } else {
            user_unique_id(&gateway, name)
        };
        let case = format!("a {kind} created again under the same name");
        assert_ne!(
            successor, bound,
            "case {case:?}: expected a successor to carry a unique id of its own, got \
             {successor:?}"
        );
        let read = reported_principal(&gateway, &api, &case).await;
        assert_eq!(
            read, bound,
            "case {case:?}: expected the grant to still name {bound:?}, got {read:?}"
        );
    }
}

#[tokio::test]
async fn a_principal_naming_no_identity_of_this_account_is_reported_as_it_was_stored() {
    let gateway = gateway_with_iam();
    let name = "rp-unbound";
    create_role(&gateway, name).await;

    // Rows differ along the FORM of the principal: every value the policy language writes
    // that names no identity THIS account holds, so nothing about the account's entities can
    // change what a read reports for it.
    let rows: Vec<(&str, String)> = vec![
        ("the wildcard", "*".to_string()),
        ("a bare account id", account()),
        (
            "the account's own root",
            format!("arn:aws:iam::{}:root", account()),
        ),
        (
            "a service principal",
            "apigateway.amazonaws.com".to_string(),
        ),
        (
            "a role of another account",
            format!("arn:aws:iam::111122223333:role/{name}"),
        ),
        (
            "the role's name under another path",
            format!("arn:aws:iam::{}:role/team/{name}", account()),
        ),
    ];

    let mut apis = Vec::new();
    for (case, principal) in &rows {
        let api = api_with_policy(&gateway, &format!("unbound-{case}"), &granting(principal)).await;
        let read = reported_principal(&gateway, &api, case).await;
        assert_eq!(
            &read, principal,
            "case {case:?}: expected the stored value back, got {read:?}"
        );
        apis.push((case, principal, api));
    }

    // Deleting the one role the account DOES hold changes none of them: a value that bound no
    // identity is reported as it was stored whatever the account holds.
    delete_role(&gateway, name).await;
    for (case, principal, api) in &apis {
        let read = reported_principal(&gateway, api, case).await;
        assert_eq!(
            &read, *principal,
            "case {case:?} after the delete: expected the stored value back, got {read:?}"
        );
    }
}

#[tokio::test]
async fn saving_the_document_again_binds_the_identity_the_account_holds_then() {
    let gateway = gateway_with_iam();
    let name = "rp-rebound";
    let principal = format!("arn:aws:iam::{}:role/{name}", account());
    create_role(&gateway, name).await;
    let first = role_unique_id(&gateway, name);
    let api = api_with_policy(&gateway, "rebound-grant", &granting(&principal)).await;
    delete_role(&gateway, name).await;
    create_role(&gateway, name).await;
    let successor = role_unique_id(&gateway, name);

    // The grant saved for the FIRST role still names it, even though the account holds a role
    // at that ARN again.
    let case = "the grant saved for the first role";
    let read = reported_principal(&gateway, &api, case).await;
    assert_eq!(
        read, first,
        "case {case:?}: expected the unique id {first:?}, got {read:?}"
    );

    // Saving the SAME TEXT again through `UpdateRestApi` is a new save, so the grant is bound
    // to the identity the account holds at that ARN now and the member names the ARN again.
    let patched = gateway
        .call(
            "PATCH",
            &format!("/restapis/{api}"),
            Some(json!({
                "patchOperations": [{
                    "op": "replace",
                    "path": "/policy",
                    "value": granting(&principal).to_string(),
                }]
            })),
        )
        .await;
    assert_eq!(
        patched.status, 200,
        "case \"the document saved again\": expected UpdateRestApi to answer 200, got {} with \
         {:?}",
        patched.status, patched.body
    );
    let case = "the document saved again";
    let reported = principal_of(&string_member(&patched.body, "policy", case), case);
    assert_eq!(
        reported, principal,
        "case {case:?}: expected the patch to report the ARN, got {reported:?}"
    );
    let read = reported_principal(&gateway, &api, case).await;
    assert_eq!(
        read, principal,
        "case {case:?}: expected the ARN back, got {read:?}"
    );

    // And once THAT role is deleted the grant names the successor's own unique id, not the
    // first role's.
    delete_role(&gateway, name).await;
    let case = "the rebound grant after its own role is deleted";
    let read = reported_principal(&gateway, &api, case).await;
    assert_eq!(
        read, successor,
        "case {case:?}: expected the unique id {successor:?}, got {read:?}"
    );
}
