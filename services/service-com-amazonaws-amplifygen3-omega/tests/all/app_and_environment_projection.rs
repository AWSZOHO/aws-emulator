// SPDX-License-Identifier: CC0-1.0

//! What an app read and an environment read PROJECT, end to end over the wire.
//!
//! Every case drives the real wire path — an `http::Request` through
//! [`MultiServiceRouter::dispatch`] — and asserts the response BODY.
//!
//! The rules under test:
//!
//! 1. a last-updated instant is part of an app's and an environment's record from the
//!    moment it is created — the creation instant until a write changes the record, and
//!    the instant of that write afterwards — so every read that models `UpdatedAt`
//!    reports one;
//! 2. the configuration an environment read projects is PERSISTED at create with this
//!    service's own defaults for every setting the create request leaves unnamed, so the
//!    read reports the gradual rollout, the network wiring and the web hosting settings
//!    in force rather than nothing;
//! 3. an app's web hosting settings are the CALLER's: a read reports them only once a
//!    request has set them, and reports exactly what the last request set.
//!
//! The rows differ along what each rule generalises over: which read projects the
//! record, which create made it, and which members the create and the update name.

use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_amplifygen3_omega::state::{
    DEFAULT_ALIAS_ROUTING_MODE, DEFAULT_BUILD_COMMAND, DEFAULT_INSTALL_COMMAND,
    DEFAULT_OUTPUT_DIRECTORY, DEFAULT_ROLLOUT_PRESET,
    DEFAULT_SKEW_PROTECTION_COOKIE_MAX_AGE_SECONDS, SKEW_PROTECTION_ENABLED,
};
use service_com_amazonaws_amplifygen3_omega::EmulatedService;

/// The region every request below signs for.
const REGION: &str = "us-east-1";

/// The account id every ARN this emulator mints carries (`engine::emulator_account_id`).
const ACCOUNT: &str = "000000000000";

/// The names `CreateApp` gives the two environments it creates, from
/// `state::default_environment_name`.
const PRODUCTION_ENVIRONMENT: &str = "production";
const PREVIEW_ENVIRONMENT: &str = "preview";

/// How long a case may wait for the host clock to pass the instant a record was created
/// at. Generous, because what is being waited for is a condition and not a duration.
const CLOCK_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between two looks at a condition.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// An emulator holding only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: std::sync::Arc<engine::InMemoryEngine> =
        std::sync::Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// Send one request through the router, exactly as the server front door does, and
/// answer its status and body.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://amplifygen3.{REGION}.amazonaws.com{path}"))
        // An unverifiable placeholder signature: this suite tests the operations, not
        // SigV4.
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/amplifygen3/\
                 aws4_request, SignedHeaders=host, Signature=00"
            ),
        );
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let response = router
        .dispatch(request.body(payload).expect("a well-formed request"))
        .await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let body = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or_else(|_| json!({"raw": String::from_utf8_lossy(&raw)}))
    };
    (status, body)
}

/// Send one request and assert it succeeded, answering its body.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Value {
    let (status, answered) = send(router, method, path, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {method} {path}, got {status} {answered:?}"
    );
    answered
}

/// `CreateApp`: `POST /apps`.
async fn create_app(router: &MultiServiceRouter, case: &str, body: &Value) -> Value {
    ok(router, case, "POST", "/apps", Some(body)).await
}

/// `UpdateApp`: `PATCH /apps/{AppName}`.
async fn update_app(
    router: &MultiServiceRouter,
    case: &str,
    app_name: &str,
    body: &Value,
) -> Value {
    ok(
        router,
        case,
        "PATCH",
        &format!("/apps/{app_name}"),
        Some(body),
    )
    .await
}

/// `GetApp`: `GET /apps/{AppName}`.
async fn get_app(router: &MultiServiceRouter, case: &str, app_name: &str) -> Value {
    ok(router, case, "GET", &format!("/apps/{app_name}"), None).await
}

/// `ListApps`: `GET /apps`.
async fn list_apps(router: &MultiServiceRouter, case: &str) -> Value {
    ok(router, case, "GET", "/apps", None).await
}

/// `CreateEnvironment`: `POST /apps/{AppName}/environments`.
async fn create_environment(
    router: &MultiServiceRouter,
    case: &str,
    app_name: &str,
    body: &Value,
) -> Value {
    ok(
        router,
        case,
        "POST",
        &format!("/apps/{app_name}/environments"),
        Some(body),
    )
    .await
}

/// `GetEnvironment`: `GET /apps/{AppName}/environments/{EnvironmentName}`.
async fn get_environment(
    router: &MultiServiceRouter,
    case: &str,
    app_name: &str,
    environment_name: &str,
) -> Value {
    ok(
        router,
        case,
        "GET",
        &format!("/apps/{app_name}/environments/{environment_name}"),
        None,
    )
    .await
}

/// The IAM role an environment runs under, within `EnvironmentRoleArn`'s
/// `@length(min: 20, max: 2048)`.
fn role_arn(app_name: &str, suffix: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{app_name}-{suffix}")
}

/// A `CreateApp` body naming only the two members the model makes `@required`.
fn minimal_app(app_name: &str) -> Value {
    json!({
        "AppName": app_name,
        "DefaultEnvironmentsConfiguration": [
            {
                "EnvironmentType": "PRODUCTION",
                "EnvironmentPermissionsConfig": {"ExecutionRoleArn": role_arn(app_name, "prod")},
            },
            {
                "EnvironmentType": "PREVIEW",
                "EnvironmentPermissionsConfig": {
                    "ExecutionRoleArn": role_arn(app_name, "preview"),
                },
            },
        ],
    })
}

/// The `UpdatedAt` a body reports, as epoch seconds.
fn updated_at(body: &Value) -> Option<f64> {
    body.get("UpdatedAt").and_then(Value::as_f64)
}

/// Rule 3's boundary: an update that names `BuildConfig` REPLACES the app's build
/// settings, so every setting the reported `AppBuildConfig` makes `@required` must arrive
/// with something in it and the refusal names the setting that did not; at create every
/// build setting the request DOES name must carry something too.
#[tokio::test]
async fn a_build_setting_with_nothing_in_it_is_refused_naming_the_member() {
    let router = emulator();
    const APP: &str = "build-settings";
    create_app(&router, "the app", &minimal_app(APP)).await;

    /// What a row expects of the call it makes.
    enum Expected {
        /// A 400 whose message names this member, the service's own refusal.
        RefusedNaming(&'static str),
        /// A 400 from the modelled `@length` constraint, whose message the boundary
        /// validator words for every service alike.
        RefusedByConstraint,
        /// Accepted.
        Accepted,
    }

    // Rows differ along which setting carries nothing and HOW it carries nothing — the
    // empty string the model itself refuses, whitespace it cannot, and, on the update
    // path, a required setting left out altogether — on both request shapes, because the
    // two bound `RootDirectory` differently.
    let rows: Vec<(&str, bool, Value, Expected)> = vec![
        (
            "a blank install command at create",
            true,
            json!({"InstallCommand": " "}),
            Expected::RefusedNaming("installCommand"),
        ),
        (
            "a blank build command at create",
            true,
            json!({"BuildCommand": "\t"}),
            Expected::RefusedNaming("buildCommand"),
        ),
        (
            "a blank root directory at create",
            true,
            json!({"RootDirectory": "  "}),
            Expected::RefusedNaming("rootDirectory"),
        ),
        (
            "a blank output directory at create",
            true,
            json!({"OutputDirectory": " "}),
            Expected::RefusedNaming("outputDirectory"),
        ),
        (
            "an empty install command at create",
            true,
            json!({"InstallCommand": ""}),
            Expected::RefusedByConstraint,
        ),
        (
            "build settings naming nothing in an update",
            false,
            json!({}),
            Expected::RefusedNaming("installCommand"),
        ),
        (
            "an update naming only the build command",
            false,
            json!({"BuildCommand": "echo build"}),
            Expected::RefusedNaming("installCommand"),
        ),
        (
            "an update leaving out only the output directory",
            false,
            json!({"InstallCommand": "echo install", "BuildCommand": "echo build"}),
            Expected::RefusedNaming("outputDirectory"),
        ),
        (
            "a blank install command in an update",
            false,
            json!({
                "InstallCommand": " ",
                "BuildCommand": "echo build",
                "OutputDirectory": "dist",
            }),
            Expected::RefusedNaming("installCommand"),
        ),
        (
            "an empty install command in an update",
            false,
            json!({
                "InstallCommand": "",
                "BuildCommand": "echo build",
                "OutputDirectory": "dist",
            }),
            Expected::RefusedByConstraint,
        ),
        (
            "an update naming every required setting",
            false,
            json!({
                "InstallCommand": "echo install",
                "BuildCommand": "echo build",
                "RootDirectory": "",
                "OutputDirectory": "dist",
            }),
            Expected::Accepted,
        ),
    ];

    for (index, (case, at_create, build_config, expected)) in rows.into_iter().enumerate() {
        let (method, path, body) = if at_create {
            let mut request = minimal_app(&format!("blank-{index}"));
            request["Web"] = json!({"BuildConfig": build_config});
            ("POST", "/apps".to_string(), request)
        } else {
            (
                "PATCH",
                format!("/apps/{APP}"),
                json!({"Web": {"BuildConfig": build_config}}),
            )
        };
        let (status, answered) = send(&router, method, &path, Some(&body)).await;
        let message = answered
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        match expected {
            Expected::RefusedNaming(member) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} {answered:?}"
                );
                assert_eq!(
                    message,
                    format!("buildConfig.{member} must not be empty"),
                    "case {case:?}: expected the refusal to name {member}, got {message:?}"
                );
            }
            Expected::RefusedByConstraint => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} {answered:?}"
                );
                assert!(
                    message.contains("buildConfig.installCommand"),
                    "case {case:?}: expected the constraint violation to name the \
                     member's path, got {message:?}"
                );
            }
            Expected::Accepted => assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} {answered:?}"
            ),
        }
    }

    // The update that was accepted named an empty root directory, so the app has none: a
    // read cannot report an empty one, since the member it reports is `@length(min: 1)`.
    let app = get_app(&router, "the app after the updates", APP).await;
    assert!(
        app["Web"]["BuildConfig"].get("RootDirectory").is_none(),
        "expected no RootDirectory after an update named it empty, got {:?}",
        app["Web"]["BuildConfig"]
    );
}

/// Rule 1, on the app: `GetApp` and `ListApps` report an app's last-updated instant from
/// the moment it is created, and `UpdateApp` moves it.
#[tokio::test]
async fn an_apps_updated_at_is_reported_from_create_and_moves_on_update() {
    let router = emulator();

    // Rows differ along which members the create names, because the last-updated instant
    // belongs to the RECORD and not to any one of them.
    let rows: Vec<(&str, Value)> = vec![
        ("only the required members", minimal_app("plain")),
        (
            "a source and web settings",
            json!({
                "AppName": "configured",
                "DefaultEnvironmentsConfiguration":
                    minimal_app("configured")["DefaultEnvironmentsConfiguration"].clone(),
                "SourceConfig": {"GitHubSource": {
                    "RepositoryUrl": "https://github.com/example/site",
                    "ProductionBranch": "main",
                }},
                "Web": {"BuildConfig": {"BuildCommand": "pnpm build"}},
                "Tags": {"team": "web"},
            }),
        ),
    ];

    for (case, request) in rows {
        let app_name = request["AppName"].as_str().expect("the row names the app");
        create_app(&router, case, &request).await;

        let app = get_app(&router, case, app_name).await;
        let created = app["CreatedAt"].as_f64();
        assert!(
            created.is_some_and(|at| at > 0.0),
            "case {case:?}: expected a CreatedAt instant, got {:?}",
            app["CreatedAt"]
        );
        assert_eq!(
            updated_at(&app),
            created,
            "case {case:?}: an app nothing has changed was last updated when it was \
             created, got {:?}",
            app.get("UpdatedAt")
        );

        // The summary view projects the same record, so it reports the same instant.
        let listed = list_apps(&router, case).await;
        let summary = listed["Apps"]
            .as_array()
            .and_then(|apps| {
                apps.iter()
                    .find(|summary| summary["AppName"].as_str() == Some(app_name))
            })
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            updated_at(&summary),
            updated_at(&app),
            "case {case:?}: expected the summary to report the app's last update, got {:?}",
            summary
        );

        // A write MOVES it: update until the reported instant has passed the creation
        // instant, which it does as soon as the host clock has. The wait is for that
        // condition, under a deadline generous enough that a loaded host cannot fail it.
        let deadline = Instant::now() + CLOCK_DEADLINE;
        let mut moved = None;
        loop {
            update_app(
                &router,
                case,
                app_name,
                &json!({"Web": {"BuildConfig": {
                    "InstallCommand": "echo install",
                    "BuildCommand": "echo build",
                    "OutputDirectory": "dist",
                }}}),
            )
            .await;
            let read = get_app(&router, case, app_name).await;
            let now_reported = updated_at(&read);
            assert_eq!(
                read["CreatedAt"].as_f64(),
                created,
                "case {case:?}: an update must not move the creation instant, got {:?}",
                read["CreatedAt"]
            );
            assert!(
                now_reported >= created,
                "case {case:?}: expected UpdatedAt at or after CreatedAt, got {now_reported:?}"
            );
            if now_reported > created {
                moved = now_reported;
                break;
            }
            if Instant::now() >= deadline {
                break;
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        }
        assert!(
            moved.is_some(),
            "case {case:?}: expected UpdateApp to move UpdatedAt past the creation \
             instant {created:?}"
        );
    }
}

/// Rule 1, on the environment: every environment reports a last-updated instant, however
/// it came to exist.
#[tokio::test]
async fn an_environments_updated_at_is_reported_from_create() {
    let router = emulator();
    const APP: &str = "env-host";
    create_app(&router, "the app", &minimal_app(APP)).await;
    create_environment(
        &router,
        "the added environment",
        APP,
        &json!({
            "EnvironmentName": "staging",
            "EnvironmentRoleArn": role_arn(APP, "staging"),
        }),
    )
    .await;

    // Rows: the two environments `CreateApp` materialises and one `CreateEnvironment`
    // added — the three ways an environment of this service comes to exist.
    for environment_name in [PRODUCTION_ENVIRONMENT, PREVIEW_ENVIRONMENT, "staging"] {
        let case = format!("the {environment_name} environment");
        let environment = get_environment(&router, &case, APP, environment_name).await;
        let created = environment["CreatedAt"].as_f64();
        assert!(
            created.is_some_and(|at| at > 0.0),
            "case {case:?}: expected a CreatedAt instant, got {:?}",
            environment["CreatedAt"]
        );
        assert_eq!(
            updated_at(&environment),
            created,
            "case {case:?}: an environment nothing has changed was last updated when it \
             was created, got {:?}",
            environment.get("UpdatedAt")
        );
    }
}

/// Rule 2: an environment read projects the gradual rollout, the network wiring and the
/// web hosting settings in force — the ones the create request named, and this service's
/// own defaults for the rest.
#[tokio::test]
async fn an_environment_reports_the_configuration_it_was_created_with() {
    let router = emulator();
    const APP: &str = "config-host";
    create_app(&router, "the app", &minimal_app(APP)).await;

    let connector_arn =
        format!("arn:aws:amplifygen3:{REGION}:{ACCOUNT}:network-connector/compute-1");
    // The defaults, from the constants the service applies them from.
    let default_rollout = json!({"PresetConfig": {"Preset": DEFAULT_ROLLOUT_PRESET}});
    let default_alias = json!({"RoutingMode": DEFAULT_ALIAS_ROUTING_MODE});
    let default_skew = json!({
        "Status": SKEW_PROTECTION_ENABLED,
        "CookieMaxAgeSeconds": DEFAULT_SKEW_PROTECTION_COOKIE_MAX_AGE_SECONDS,
    });

    // Rows differ along which of the three member groups the create request names: none
    // of them, each one on its own, and all of them.
    let rows: Vec<(&str, Value, Value, Value, Value, Value)> = vec![
        (
            "an environment CreateApp materialised",
            Value::Null,
            default_rollout.clone(),
            json!({}),
            default_alias.clone(),
            default_skew.clone(),
        ),
        (
            "a create naming nothing optional",
            json!({
                "EnvironmentName": "bare",
                "EnvironmentRoleArn": role_arn(APP, "bare"),
            }),
            default_rollout.clone(),
            json!({}),
            default_alias.clone(),
            default_skew.clone(),
        ),
        (
            "a create naming only the rollout",
            json!({
                "EnvironmentName": "canary",
                "EnvironmentRoleArn": role_arn(APP, "canary"),
                "GradualRolloutConfig": {"PresetConfig": {
                    "Preset": "LINEAR_10_PERCENT_EVERY_10_MINUTES",
                }},
            }),
            json!({"PresetConfig": {"Preset": "LINEAR_10_PERCENT_EVERY_10_MINUTES"}}),
            json!({}),
            default_alias.clone(),
            default_skew.clone(),
        ),
        (
            "a create naming only the alias routing",
            json!({
                "EnvironmentName": "pinned",
                "EnvironmentRoleArn": role_arn(APP, "pinned"),
                "Web": {"EnvironmentAliasConfig": {"RoutingMode": "MANUAL"}},
            }),
            default_rollout.clone(),
            json!({}),
            json!({"RoutingMode": "MANUAL"}),
            default_skew.clone(),
        ),
        (
            "a create naming every group",
            json!({
                "EnvironmentName": "wired",
                "EnvironmentRoleArn": role_arn(APP, "wired"),
                "GradualRolloutConfig": {"PresetConfig": {"Preset": "CANARY_10_PERCENT_5_MINUTES"}},
                "Web": {
                    "EnvironmentAliasConfig": {"RoutingMode": "MANUAL"},
                    "SkewProtectionConfig": {"Status": "DISABLED", "CookieMaxAgeSeconds": 0},
                },
                "NetworkConfig": {"ComputeNetworkConnectorArn": connector_arn.clone()},
            }),
            json!({"PresetConfig": {"Preset": "CANARY_10_PERCENT_5_MINUTES"}}),
            json!({"ComputeNetworkConnectorArn": connector_arn.clone()}),
            json!({"RoutingMode": "MANUAL"}),
            json!({"Status": "DISABLED", "CookieMaxAgeSeconds": 0}),
        ),
    ];

    for (case, request, rollout, network, alias, skew) in rows {
        let environment_name = if request.is_null() {
            PRODUCTION_ENVIRONMENT.to_string()
        } else {
            let name = request["EnvironmentName"]
                .as_str()
                .expect("the row names the environment")
                .to_string();
            create_environment(&router, case, APP, &request).await;
            name
        };

        let environment = get_environment(&router, case, APP, &environment_name).await;
        assert_eq!(
            environment.get("GradualRolloutConfig").cloned().unwrap_or(Value::Null),
            rollout,
            "case {case:?}: expected the gradual rollout in force, got {:?}",
            environment.get("GradualRolloutConfig")
        );
        assert_eq!(
            environment.get("NetworkConfig").cloned().unwrap_or(Value::Null),
            network,
            "case {case:?}: expected the network configuration in force, got {:?}",
            environment.get("NetworkConfig")
        );
        assert_eq!(
            environment["Web"]
                .get("EnvironmentAliasConfig")
                .cloned()
                .unwrap_or(Value::Null),
            alias,
            "case {case:?}: expected the alias routing in force, got {:?}",
            environment["Web"].get("EnvironmentAliasConfig")
        );
        assert_eq!(
            environment["Web"]
                .get("SkewProtectionConfig")
                .cloned()
                .unwrap_or(Value::Null),
            skew,
            "case {case:?}: expected the skew protection in force, got {:?}",
            environment["Web"].get("SkewProtectionConfig")
        );
        // Reading twice changes nothing a later caller sees.
        let again = get_environment(&router, case, APP, &environment_name).await;
        assert_eq!(
            again, environment,
            "case {case:?}: two reads of one environment must report the same thing"
        );
    }
}

/// Rule 3: `GetApp` reports `Web` only once a request has set the app's web hosting
/// settings, and then reports exactly what the last request set — member by member.
#[tokio::test]
async fn get_app_reports_the_web_settings_a_request_set_and_nothing_else() {
    let router = emulator();

    // Rows differ along what the create names and what the update then names: nothing at
    // all, one command, every command, and the web member with no command inside it.
    let rows: Vec<(&str, Value, Value, Value)> = vec![
        (
            "no web settings at create and none in the update",
            Value::Null,
            json!({"SourceConfig": {"NoSource": {}}}),
            Value::Null,
        ),
        (
            "no web settings at create, every required command in the update",
            Value::Null,
            json!({"Web": {"BuildConfig": {
                "InstallCommand": "echo install",
                "BuildCommand": "echo build",
                "OutputDirectory": "dist",
            }}}),
            json!({"BuildConfig": {
                "InstallCommand": "echo install",
                "BuildCommand": "echo build",
                "OutputDirectory": "dist",
            }}),
        ),
        (
            "one command at create, with the rest defaulted",
            json!({"BuildConfig": {"BuildCommand": "pnpm build"}}),
            json!({"SourceConfig": {"NoSource": {}}}),
            // The commands the CREATE left unnamed take their defaults, because
            // `AppBuildConfig` makes all three `@required`; an update that names no web
            // settings leaves them alone.
            json!({"BuildConfig": {
                "InstallCommand": DEFAULT_INSTALL_COMMAND,
                "BuildCommand": "pnpm build",
                "OutputDirectory": DEFAULT_OUTPUT_DIRECTORY,
            }}),
        ),
        (
            "every command at create, replaced by the update",
            json!({"BuildConfig": {
                "InstallCommand": "yarn install --immutable",
                "BuildCommand": "yarn build",
                "RootDirectory": "apps/web",
                "OutputDirectory": "build",
            }}),
            json!({"Web": {"BuildConfig": {
                "InstallCommand": "echo install",
                "BuildCommand": "echo build",
                "OutputDirectory": "dist",
            }}}),
            // A REPLACEMENT: the settings the update names are the app's settings, and
            // the root directory it did not name is gone.
            json!({"BuildConfig": {
                "InstallCommand": "echo install",
                "BuildCommand": "echo build",
                "OutputDirectory": "dist",
            }}),
        ),
        (
            "web settings at create naming no command, and a backend in the update",
            json!({}),
            json!({"Backend": {"MigrationsDirectory": "db/migrations"}}),
            json!({"BuildConfig": {
                "InstallCommand": DEFAULT_INSTALL_COMMAND,
                "BuildCommand": DEFAULT_BUILD_COMMAND,
                "OutputDirectory": DEFAULT_OUTPUT_DIRECTORY,
            }}),
        ),
    ];

    for (index, (case, created_web, update, expected_web)) in rows.into_iter().enumerate() {
        let app_name = format!("web-{index}");
        let mut request = minimal_app(&app_name);
        if !created_web.is_null() {
            request["Web"] = created_web.clone();
        }
        create_app(&router, case, &request).await;

        // Before the update, the app reports the web settings its CREATE set, and none
        // at all when the create set none.
        let before = get_app(&router, case, &app_name).await;
        assert_eq!(
            before.get("Web").is_some(),
            !created_web.is_null(),
            "case {case:?}: expected Web only for an app whose create set it, got {:?}",
            before.get("Web")
        );

        update_app(&router, case, &app_name, &update).await;
        let after = get_app(&router, case, &app_name).await;
        assert_eq!(
            after.get("Web").cloned().unwrap_or(Value::Null),
            expected_web,
            "case {case:?}: expected the web settings the requests set, got {:?}",
            after.get("Web")
        );
    }
}
