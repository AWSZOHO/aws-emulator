// SPDX-License-Identifier: CC0-1.0

//! Which resource a hosted-configuration-version lookup that resolves nothing is refused as.
//!
//! The rule under test, in one sentence: an operation whose addressed resource is a hosted
//! configuration version refuses a path that resolves no such version with
//! `ResourceNotFoundException` (HTTP 404) naming the HOSTED CONFIGURATION VERSION — the two
//! identifiers the request supplied and the version number it asked for, plus the account the
//! lookup was scoped to — whichever level of the path is the unresolvable one, so the refusal
//! does not disclose which of them failed to resolve. It is the reading
//! `crate::configuration_profile_lookup_subject` pins one level up, applied to the resource
//! `GetHostedConfigurationVersion` and `DeleteHostedConfigurationVersion` address.
//!
//! Every row drives real HTTP requests through the router the emulator's front door uses, so
//! what is asserted is the refusal an AppConfig client reads on the wire.
//!
//! The table spans what the rule generalises over rather than one recorded lookup: WHICH level
//! of the path is unresolvable (the version number, the profile, the application, or more than
//! one at once), the FORM the unresolvable value takes (a number the profile never issued, the
//! published bounds of the `VersionNumber` member, an identifier of the minted id shape, a case
//! variant of a real id, and an id that resolves a resource under another parent), and WHICH
//! operation does the lookup — `GetHostedConfigurationVersion` and
//! `DeleteHostedConfigurationVersion` address a version by the same three labels, so both are
//! asserted to report a miss the same way.
//!
//! The second test is the case a stack's deletion leaves behind: the application a version was
//! written under has since been deleted, so the whole path below it is gone — and the version is
//! still the resource the refusal names.

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::appconfig_workflow::{
    account, create_application, create_profile, json_call, router, send, Answer,
};

/// The bounds of a `VersionNumber`, which the model targets at `Integer`
/// (`smithy_query(query="operation",operation="GetHostedConfigurationVersion")`).
const MIN_VERSION_NUMBER: i64 = i32::MIN as i64;
const MAX_VERSION_NUMBER: i64 = i32::MAX as i64;

/// One operation that addresses a hosted configuration version by `(ApplicationId,
/// ConfigurationProfileId, VersionNumber)`, and how to call it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reader {
    /// `GET …/hostedconfigurationversions/{VersionNumber}`.
    Get,
    /// `DELETE` on the same URI.
    Delete,
}

impl Reader {
    /// The operation's name, for the assertion messages.
    fn operation(self) -> &'static str {
        match self {
            Reader::Get => "GetHostedConfigurationVersion",
            Reader::Delete => "DeleteHostedConfigurationVersion",
        }
    }

    /// Address one version through this operation.
    async fn call(
        self,
        router: &MultiServiceRouter,
        application: &str,
        profile: &str,
        version: i64,
    ) -> Answer {
        let uri = format!(
            "/applications/{application}/configurationprofiles/{profile}\
             /hostedconfigurationversions/{version}"
        );
        match self {
            Reader::Get => json_call(router, "GET", &uri, &Value::Null).await,
            Reader::Delete => {
                send(router, "DELETE", &uri, "application/json", Vec::new(), &[]).await
            }
        }
    }
}

/// Every operation whose addressed resource is a hosted configuration version.
const READERS: [Reader; 2] = [Reader::Get, Reader::Delete];

/// The refusal every row expects: the version's own template, built from the values the request
/// carried. (AppConfig ends this one WITHOUT the full stop every other not-found message ends
/// with, which `crate::control_plane_fidelity` pins beside the other templates.)
fn expected_refusal(
    application_id: &str,
    configuration_profile_id: &str,
    version: i64,
    account: &str,
) -> String {
    format!(
        "Hosted Configuration Version with Application Id {application_id}, Configuration \
         Profile Id {configuration_profile_id}, and Version {version} could not be found for \
         account {account}"
    )
}

/// Write one hosted configuration version and answer the number AppConfig gave it.
async fn given_version(
    router: &MultiServiceRouter,
    application: &str,
    profile: &str,
    content: &[u8],
) -> String {
    let created = send(
        router,
        "POST",
        &format!(
            "/applications/{application}/configurationprofiles/{profile}\
             /hostedconfigurationversions"
        ),
        "application/json",
        content.to_vec(),
        &[],
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateHostedConfigurationVersion must answer 201, got {} / {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    created
        .header("Version-Number")
        .expect("CreateHostedConfigurationVersion answers a Version-Number")
}

/// A path that resolves no hosted configuration version is refused as that version, by every
/// operation addressed through one and whichever level of the path is unresolvable.
#[tokio::test]
async fn a_version_lookup_that_misses_names_the_version_whichever_level_is_missing() {
    let router = router();
    let account = account();
    let application = create_application(&router, "version-lookup-subject").await;
    let profile = create_profile(&router, &application, "addressed").await;
    let version = given_version(&router, &application, &profile, br#"{"v":1}"#).await;
    // A second application holding a profile of its own, so a row can name an identifier that
    // resolves — just not under the parent the request scoped the lookup to.
    let other_application = create_application(&router, "version-lookup-elsewhere").await;
    let other_profile = create_profile(&router, &other_application, "elsewhere").await;

    // (case, the ApplicationId the request carries, the ConfigurationProfileId it carries, the
    // VersionNumber it asks for).
    let rows: Vec<(&str, String, String, i64)> = vec![
        (
            "a version number the profile never issued",
            application.clone(),
            profile.clone(),
            42,
        ),
        (
            "the version number no profile ever issues",
            application.clone(),
            profile.clone(),
            0,
        ),
        (
            "the member's own lower bound",
            application.clone(),
            profile.clone(),
            MIN_VERSION_NUMBER,
        ),
        (
            "the member's own upper bound",
            application.clone(),
            profile.clone(),
            MAX_VERSION_NUMBER,
        ),
        (
            "a profile id of the minted shape that was never minted",
            application.clone(),
            "nope123".to_string(),
            1,
        ),
        (
            "a profile id differing from the real one only in case",
            application.clone(),
            profile.to_uppercase(),
            1,
        ),
        (
            "a profile id that belongs to another application",
            application.clone(),
            other_profile.clone(),
            1,
        ),
        (
            "an application id that was never minted",
            "zzzzzzz".to_string(),
            profile.clone(),
            1,
        ),
        (
            "an application id differing from the real one only in case",
            application.to_uppercase(),
            profile.clone(),
            1,
        ),
        (
            "a real version read through another application",
            other_application.clone(),
            profile.clone(),
            1,
        ),
        (
            "no level of the path resolves",
            "zzzzzzz".to_string(),
            "nope123".to_string(),
            7,
        ),
    ];

    for (case, application_id, configuration_profile_id, asked_for) in &rows {
        let expected = expected_refusal(
            application_id,
            configuration_profile_id,
            *asked_for,
            account,
        );
        for reader in READERS {
            let answer = reader
                .call(&router, application_id, configuration_profile_id, *asked_for)
                .await;
            let operation = reader.operation();
            assert_eq!(
                answer.status,
                404,
                "case {case:?}: {operation} must answer 404, got {} / {}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
            assert!(
                answer.error_code().contains("ResourceNotFoundException"),
                "case {case:?}: {operation} must answer ResourceNotFoundException, got {:?}",
                answer.error_code()
            );
            assert_eq!(
                answer.string("Message"),
                Some(expected.clone()),
                "case {case:?}: {operation} must answer the hosted configuration version \
                 template, got {:?}",
                answer.string("Message")
            );
        }

        // None of the refusals removed anything: the version the profile holds still reads
        // back, byte for byte.
        let held = Reader::Get
            .call(&router, &application, &profile, version.parse().unwrap_or(1))
            .await;
        assert_eq!(
            held.status,
            200,
            "case {case:?}: the version the profile holds must still be reported, got {} / {}",
            held.status,
            String::from_utf8_lossy(&held.body)
        );
    }
}

/// The version is the resource the refusal names even when the APPLICATION it was written under
/// is gone — the state a stack's deletion leaves behind, which is where a client that kept the
/// number the stack published reads it back.
#[tokio::test]
async fn a_version_whose_application_was_deleted_is_still_named_as_the_version() {
    let router = router();
    let account = account();
    let application = create_application(&router, "version-lookup-deleted-parent").await;
    let profile = create_profile(&router, &application, "doomed").await;
    let version = given_version(&router, &application, &profile, br#"{"v":1}"#).await;
    let asked_for: i64 = version.parse().expect("the version number is a number");

    // The estate is taken down as a stack's deletion takes it: the version first — a profile
    // refuses to go while it still holds one — then the profile, then the application.
    for uri in [
        format!(
            "/applications/{application}/configurationprofiles/{profile}\
             /hostedconfigurationversions/{asked_for}"
        ),
        format!("/applications/{application}/configurationprofiles/{profile}"),
        format!("/applications/{application}"),
    ] {
        let deleted = send(&router, "DELETE", &uri, "application/json", Vec::new(), &[]).await;
        assert_eq!(
            deleted.status,
            204,
            "deleting {uri} must answer 204, got {} / {}",
            deleted.status,
            String::from_utf8_lossy(&deleted.body)
        );
    }

    let expected = expected_refusal(&application, &profile, asked_for, account);
    for reader in READERS {
        let answer = reader
            .call(&router, &application, &profile, asked_for)
            .await;
        let operation = reader.operation();
        assert_eq!(
            answer.status,
            404,
            "case \"a deleted estate\": {operation} must answer 404, got {} / {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        assert_eq!(
            answer.string("Message"),
            Some(expected.clone()),
            "case \"a deleted estate\": {operation} must still name the version, got {:?}",
            answer.string("Message")
        );
    }
}
