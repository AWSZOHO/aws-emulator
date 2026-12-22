// SPDX-License-Identifier: CC0-1.0

//! Which level of its path the write into the hosted configuration store is refused as.
//!
//! The rule under test, in one sentence: `CreateHostedConfigurationVersion` MINTS a version
//! rather than addressing one that exists, so it resolves its path top-down — the
//! `{ApplicationId}` label against the account's applications FIRST — and an identifier that
//! names no application of the account is refused with `ResourceNotFoundException` (HTTP
//! 404) naming the APPLICATION (`Application with Id <ApplicationId> could not be found for
//! account <account>.`, the application id exactly as the path carried it and the serving
//! account), the configuration profile being reported missing only once the application
//! resolved and does not hold it; no version is stored by either refusal.
//!
//! Every row drives real HTTP requests through the router the emulator's front door uses, so
//! what is asserted is the refusal an AppConfig client reads on the wire.
//!
//! The table spans what the rule generalises over rather than the one recorded request: the
//! FORM the unresolvable application identifier takes (an id of the minted shape that was
//! never minted, one character, the member's own modelled `@length` maximum —
//! `ApplicationId` targets `Name` at 1..64,
//! `smithy_query(query="operation",operation="CreateHostedConfigurationVersion")` — a case
//! variant of a real application id, a name that was never created, and an id that really
//! belongs to a resource of another kind), whether the configuration profile named beside it
//! EXISTS under another application, and which level is unresolvable (the application, the
//! profile, or both), plus the resolvable control the same table drives through — by id and
//! by name — which must still answer the modelled 201.

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::appconfig_workflow::{
    account, create_application, create_profile, json_call, router, send, Answer,
};

/// The `@length` maximum of `ApplicationId`, which the model targets at `Name`
/// (`smithy_query(query="operation",operation="CreateHostedConfigurationVersion")`).
const APPLICATION_ID_MAX_LENGTH: usize = 64;

/// The bytes every row of the table writes, so a stored version would be visible in the
/// listing the row checks afterwards.
const CONTENT: &[u8] = br#"{"limit":7}"#;

/// `POST …/configurationprofiles/{ConfigurationProfileId}/hostedconfigurationversions`, this
/// operation's modelled URI, with the content travelling as its `@httpPayload`.
async fn create_hosted_version(
    router: &MultiServiceRouter,
    application: &str,
    profile: &str,
) -> Answer {
    send(
        router,
        "POST",
        &format!(
            "/applications/{application}/configurationprofiles/{profile}\
             /hostedconfigurationversions"
        ),
        "application/json",
        CONTENT.to_vec(),
        &[],
    )
    .await
}

/// The version numbers `ListHostedConfigurationVersions` reports for a profile, so a row can
/// assert a refused write stored nothing.
async fn hosted_version_numbers(
    router: &MultiServiceRouter,
    application: &str,
    profile: &str,
) -> Vec<i64> {
    let answer = json_call(
        router,
        "GET",
        &format!(
            "/applications/{application}/configurationprofiles/{profile}\
             /hostedconfigurationversions"
        ),
        &Value::Null,
    )
    .await;
    assert_eq!(
        answer.status,
        200,
        "ListHostedConfigurationVersions must answer 200, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    answer
        .json()
        .get("Items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("VersionNumber").and_then(Value::as_i64))
                .collect()
        })
        .unwrap_or_default()
}

/// Which resource a row's refusal must name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Subject {
    /// The `{ApplicationId}` label resolved no application, the first level of the path.
    Application,
    /// The application resolved and holds no such configuration profile.
    ConfigurationProfile,
}

/// An application that does not resolve is refused as the APPLICATION, whatever form the
/// identifier takes and whether the profile named beside it exists elsewhere; the profile is
/// reported only once the application resolved.
#[tokio::test]
async fn a_hosted_version_write_names_the_first_level_that_resolves_nothing() {
    let router = router();
    let account = account();
    let application_name = "hosted-version-create-first-level";
    let application = create_application(&router, application_name).await;
    let profile_name = "written-into";
    let profile = create_profile(&router, &application, profile_name).await;
    // A second application holding a profile of its own, so a row can name a profile id that
    // exists — just not under the identifier the request scoped the write to.
    let other_application = create_application(&router, "hosted-version-create-elsewhere").await;
    let other_profile = create_profile(&router, &other_application, "elsewhere").await;

    // (case, the ApplicationId the request carries, the ConfigurationProfileId it carries,
    // the resource the refusal must name).
    let rows: Vec<(&str, String, String, Subject)> = vec![
        (
            "an application id of the minted shape that was never minted",
            "zzzzzzz".to_string(),
            profile.clone(),
            Subject::Application,
        ),
        (
            "an application id of one character",
            "a".to_string(),
            profile.clone(),
            Subject::Application,
        ),
        (
            "an application id at the member's length maximum",
            "a".repeat(APPLICATION_ID_MAX_LENGTH),
            profile.clone(),
            Subject::Application,
        ),
        (
            "an application id differing from the real one only in case",
            application.to_uppercase(),
            profile.clone(),
            Subject::Application,
        ),
        (
            "an application name that was never created",
            "no-such-application".to_string(),
            profile.clone(),
            Subject::Application,
        ),
        (
            "an application id that is really the profile's own id",
            profile.clone(),
            profile.clone(),
            Subject::Application,
        ),
        (
            "an unknown application beside a profile that exists under another application",
            "zzzzzzz".to_string(),
            other_profile.clone(),
            Subject::Application,
        ),
        (
            "neither identifier resolves",
            "zzzzzzz".to_string(),
            "nope123".to_string(),
            Subject::Application,
        ),
        (
            "a real application holding no such profile",
            application.clone(),
            "nope123".to_string(),
            Subject::ConfigurationProfile,
        ),
        (
            "a real application named by name, holding no such profile",
            application_name.to_string(),
            "nope123".to_string(),
            Subject::ConfigurationProfile,
        ),
        (
            "a real application beside a profile of another application",
            application.clone(),
            other_profile.clone(),
            Subject::ConfigurationProfile,
        ),
    ];

    for (case, application_id, configuration_profile_id, subject) in &rows {
        let expected = match subject {
            Subject::Application => format!(
                "Application with Id {application_id} could not be found for account {account}."
            ),
            Subject::ConfigurationProfile => format!(
                "Configuration Profile with Application Id {} and Configuration Profile Id \
                 {configuration_profile_id} could not be found for account {account}.",
                // The profile clause names the application as the call RESOLVED it, which is
                // the stored id even where the request spelled the name.
                application,
            ),
        };
        let answer =
            create_hosted_version(&router, application_id, configuration_profile_id).await;
        assert_eq!(
            answer.status,
            404,
            "case {case:?}: expected 404, got {} / {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        assert!(
            answer.error_code().contains("ResourceNotFoundException"),
            "case {case:?}: expected ResourceNotFoundException, got {:?}",
            answer.error_code()
        );
        assert_eq!(
            answer.string("Message"),
            Some(expected.clone()),
            "case {case:?}: expected the refusal {expected:?}, got {:?}",
            answer.string("Message")
        );
        // The subject is the resource the refusal is ABOUT, so `ResourceName` names the same
        // level the sentence does.
        let expected_resource = match subject {
            Subject::Application => application_id.clone(),
            Subject::ConfigurationProfile => configuration_profile_id.clone(),
        };
        assert_eq!(
            answer.string("ResourceName"),
            Some(expected_resource.clone()),
            "case {case:?}: expected ResourceName {expected_resource:?}, got {:?}",
            answer.string("ResourceName")
        );

        // Nothing was written anywhere: neither the profile the request named by mistake nor
        // the real one holds a version.
        assert_eq!(
            hosted_version_numbers(&router, &application, &profile).await,
            Vec::<i64>::new(),
            "case {case:?}: the refused write must store no version"
        );
        assert_eq!(
            hosted_version_numbers(&router, &other_application, &other_profile).await,
            Vec::<i64>::new(),
            "case {case:?}: the refused write must store no version under the other application"
        );
    }

    // The same write through identifiers that DO resolve still answers the modelled 201, by
    // id and by name, so the rows above pin the lookup order rather than a write that stopped
    // working.
    for (case, named_application, named_profile) in [
        ("addressed by id", application.as_str(), profile.as_str()),
        ("addressed by name", application_name, profile_name),
    ] {
        let answer = create_hosted_version(&router, named_application, named_profile).await;
        assert_eq!(
            answer.status,
            201,
            "case {case:?}: CreateHostedConfigurationVersion must answer 201, got {} / {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        // The output's `ApplicationId` is bound to a response HEADER, the content itself
        // being this operation's `@httpPayload`.
        assert_eq!(
            answer.header("Application-Id"),
            Some(application.clone()),
            "case {case:?}: expected the stored application id, got {:?}",
            answer.header("Application-Id")
        );
    }
    // Byte-identical content reuses the version the profile already holds, so the two writes
    // above leave exactly the one version stored.
    assert_eq!(
        hosted_version_numbers(&router, &application, &profile).await,
        vec![1],
        "the resolvable writes must leave the profile holding the version they stored"
    );
}
