// SPDX-License-Identifier: CC0-1.0

//! The dependents that block `DeleteUser`, end to end over the awsQuery wire.
//!
//! RULE under test: "when you delete a user programmatically, you must delete the items attached
//! to the user manually, or the deletion fails" (`DeleteUser`), so a user that still holds a
//! dependent is refused with the modelled `DeleteConflictException` (HTTP 409, awsQuery code
//! `DeleteConflict`) and the user — and the dependent — survive the refusal. The sentence names
//! the CLASS of dependent and nothing else: an MFA device enrolled for the user is a TOKEN of
//! that principal, and the per-user credentials the sentence does not name individually (an SSH
//! public key, a service-specific credential) are REFERENCED OBJECTS. Once the dependent is
//! removed the IDENTICAL `DeleteUser` is served, after which `GetUser` reports the user as not
//! found — which is what says the refusal withheld a delete rather than performing a partial
//! one.
//!
//! No single recorded request is the specification, so the suite is a TABLE whose rows differ
//! along what the rule generalises over: WHICH class of dependent the user holds, the sentence
//! that class is worded with, and the operation that removes it (`DeactivateMFADevice`,
//! `DeleteSSHPublicKey`, `DeleteServiceSpecificCredential`).
//!
//! The awsQuery harness (router, call, element, error_code) is the one
//! `tests/all/user_lifecycle.rs` owns; the MFA device fixture is the one
//! `tests/all/mfa_device_listing.rs` owns and the SSH key material the one
//! `tests/all/ssh_public_keys.rs` owns, so each dependent is provisioned exactly one way.

use smithy_server_runtime::MultiServiceRouter;

use crate::mfa_device_listing::given_enabled_device;
use crate::ssh_public_keys::{modulus, openssh_line, upload, PUBLISHED_MINIMUM_BITS};
use crate::user_lifecycle::{call, element, error_code, router};
use crate::virtual_mfa_device_enablement::given_user;

/// The two sentences, written out here rather than read off the implementation's constants,
/// because what this suite pins is the text on the WIRE. Both are entirely fixed: neither names
/// the user, the dependent, or how many there are.
const REMOVE_TOKENS: &str = "Cannot delete entity, must remove tokens from principal first.";
const REMOVE_REFERENCED_OBJECTS: &str =
    "Cannot delete entity, must remove referenced objects first.";

/// The service a service-specific credential is issued for — "the name of the Amazon Web
/// Services service that is to be associated with the credentials"
/// (`CreateServiceSpecificCredential$ServiceName`), of which CodeCommit is the one AWS's own
/// documentation names.
const CREDENTIAL_SERVICE: &str = "codecommit.amazonaws.com";

/// Which dependent a row gives the user.
#[derive(Debug, Clone, Copy)]
enum Dependent {
    /// A virtual MFA device enrolled for the user by `EnableMFADevice`.
    EnabledMfaDevice,
    /// An SSH public key `UploadSSHPublicKey` associated with the user.
    SshPublicKey,
    /// A service-specific credential `CreateServiceSpecificCredential` issued to the user.
    ServiceSpecificCredential,
}

/// One row: the class of dependent and the sentence the refusal must carry.
struct Row {
    case: &'static str,
    user_name: &'static str,
    dependent: Dependent,
    refused_with: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "an enabled virtual MFA device",
        user_name: "token-holder",
        dependent: Dependent::EnabledMfaDevice,
        refused_with: REMOVE_TOKENS,
    },
    Row {
        case: "an SSH public key",
        user_name: "key-holder",
        dependent: Dependent::SshPublicKey,
        refused_with: REMOVE_REFERENCED_OBJECTS,
    },
    Row {
        case: "a service-specific credential",
        user_name: "credential-holder",
        dependent: Dependent::ServiceSpecificCredential,
        refused_with: REMOVE_REFERENCED_OBJECTS,
    },
];

/// Give `user_name` the row's dependent, answering the handle the removal below addresses it by.
async fn given_dependent(
    router: &MultiServiceRouter,
    case: &str,
    user_name: &str,
    dependent: Dependent,
) -> String {
    match dependent {
        Dependent::EnabledMfaDevice => {
            given_enabled_device(router, case, user_name, &format!("{user_name}-phone")).await
        }
        Dependent::SshPublicKey => {
            // The key is one the published minimum length admits, built by the same reading of
            // the material every SSH key suite of this crate shares.
            let body = openssh_line(&modulus(PUBLISHED_MINIMUM_BITS, 7), "delete-dependents");
            let (status, uploaded) = upload(router, user_name, &body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the fixture UploadSSHPublicKey must succeed, got {status}: \
                 {uploaded}"
            );
            element(&uploaded, "SSHPublicKeyId")
        }
        Dependent::ServiceSpecificCredential => {
            let (status, issued) = call(
                router,
                "CreateServiceSpecificCredential",
                &[
                    ("UserName", user_name),
                    ("ServiceName", CREDENTIAL_SERVICE),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the fixture CreateServiceSpecificCredential must succeed, got \
                 {status}: {issued}"
            );
            element(&issued, "ServiceSpecificCredentialId")
        }
    }
}

/// Remove the row's dependent through the operation AWS documents for it.
async fn remove_dependent(
    router: &MultiServiceRouter,
    case: &str,
    user_name: &str,
    dependent: Dependent,
    handle: &str,
) {
    let (action, params): (&str, Vec<(&str, &str)>) = match dependent {
        Dependent::EnabledMfaDevice => (
            "DeactivateMFADevice",
            vec![("UserName", user_name), ("SerialNumber", handle)],
        ),
        Dependent::SshPublicKey => (
            "DeleteSSHPublicKey",
            vec![("UserName", user_name), ("SSHPublicKeyId", handle)],
        ),
        Dependent::ServiceSpecificCredential => (
            "DeleteServiceSpecificCredential",
            vec![
                ("UserName", user_name),
                ("ServiceSpecificCredentialId", handle),
            ],
        ),
    };
    let (status, body) = call(router, action, &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must succeed, got {status}: {body}"
    );
}

/// RULE: a user holding any of these dependents is refused `DeleteConflict` with that class's
/// sentence, the user and the dependent survive, the identical delete is served once the
/// dependent is removed, and the user is then not found.
#[tokio::test]
async fn a_user_holding_a_dependent_is_refused_until_the_dependent_is_removed() {
    let router = router();
    for row in ROWS {
        given_user(&router, row.user_name).await;
        let handle = given_dependent(&router, row.case, row.user_name, row.dependent).await;

        let (status, refused) = call(&router, "DeleteUser", &[("UserName", row.user_name)]).await;
        assert_eq!(
            status, 409,
            "case {:?}: expected 409, got {status}: {refused}",
            row.case
        );
        let code = error_code(&refused);
        assert_eq!(
            code, "DeleteConflict",
            "case {:?}: expected the modelled awsQuery code, got {code:?}: {refused}",
            row.case
        );
        let message = element(&refused, "Message");
        assert_eq!(
            message, row.refused_with,
            "case {:?}: expected {:?}, got {message:?}",
            row.case, row.refused_with
        );

        // The user survived the refusal, and so did the dependent — which is what the removal
        // below addressing the same handle shows.
        let (status, held) = call(&router, "GetUser", &[("UserName", row.user_name)]).await;
        assert_eq!(
            status, 200,
            "case {:?}: a refused delete must leave the user readable, got {status}: {held}",
            row.case
        );

        remove_dependent(&router, row.case, row.user_name, row.dependent, &handle).await;

        let (status, deleted) = call(&router, "DeleteUser", &[("UserName", row.user_name)]).await;
        assert_eq!(
            status, 200,
            "case {:?}: the identical delete must be served once the dependent is gone, got \
             {status}: {deleted}",
            row.case
        );
        let (status, gone) = call(&router, "GetUser", &[("UserName", row.user_name)]).await;
        assert_eq!(
            status, 404,
            "case {:?}: the deleted user must be not found, got {status}: {gone}",
            row.case
        );
        let message = element(&gone, "Message");
        assert_eq!(
            message,
            format!("The user with name {} cannot be found.", row.user_name),
            "case {:?}: expected IAM's missing-user sentence, got {message:?}",
            row.case
        );
    }
}

/// RULE: the refusal is about THIS user's dependents — a second user holding none is deleted
/// while the first still holds one, so the scan is per user rather than per account.
#[tokio::test]
async fn a_dependent_of_one_user_does_not_block_the_delete_of_another() {
    let router = router();
    let holder = "scan-holder";
    let bystander = "scan-bystander";
    given_user(&router, holder).await;
    given_user(&router, bystander).await;
    let case = "a dependent of another user";
    given_dependent(&router, case, holder, Dependent::EnabledMfaDevice).await;

    let (status, body) = call(&router, "DeleteUser", &[("UserName", bystander)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the user holding nothing must be deletable, got {status}: {body}"
    );
    let (status, body) = call(&router, "DeleteUser", &[("UserName", holder)]).await;
    assert_eq!(
        status, 409,
        "case {case:?}: the user holding the device must still be refused, got {status}: {body}"
    );
}
