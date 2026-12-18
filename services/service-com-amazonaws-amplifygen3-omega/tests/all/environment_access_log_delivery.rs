// SPDX-License-Identifier: CC0-1.0

//! An environment's access-log delivery, end to end over each service's own wire
//! protocol.
//!
//! Amplify Gen 3 and CloudWatch Logs are mounted on ONE engine — the shape
//! `core/router/src/lib.rs` mounts them in — so the log group an environment's access-log
//! delivery is configured against is created in the store CloudWatch Logs' own readers
//! answer from, and `DescribeLogGroups` is what observes it.
//!
//! The rules under test:
//!
//! 1. creating an environment whose access logs are delivered to CloudWatch Logs CREATES
//!    the log group that delivery writes to — the group is the service's, since no
//!    modelled request member names one — so `DescribeLogGroups` reports it, named for the
//!    service, the app, the environment and the access-log stream, of the standard class,
//!    with the retention the vended group is created with, no metric filter, nothing
//!    stored and both per-group switches off;
//! 2. the environment REPORTS that group: its `Web.AccessLogConfig.CloudWatchLogsConfig`
//!    names the ARN `DescribeLogGroups` reports, so the ARN a client reads resolves to a
//!    group that exists;
//! 3. an environment created delivering NOTHING to CloudWatch Logs gets no group and
//!    names none — the delivery it reports is off, and no group appears for it.
//!
//! The rows differ along what the rules generalise over: the Region the call is signed
//! for, the app's name, the environment's name and its character classes, and which
//! create made the environment — the app's production environment, the preview
//! environment `CreateApp` creates beside it, or one `CreateEnvironment` added.

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_amplifygen3_omega::state::{
    access_log_group_name, delivers_access_logs_to_cloud_watch_logs,
    ACCESS_LOG_DELIVERY_DISABLED, ACCESS_LOG_RETENTION_IN_DAYS,
    CLOUD_WATCH_LOGS_DELIVERY_ENABLED, DEFAULT_ACCESS_LOG_SAMPLING_RATE,
    DISABLED_ACCESS_LOG_SAMPLING_RATE,
};

/// The account id every ARN this emulator mints carries (`engine::emulator_account_id`).
const ACCOUNT: &str = "000000000000";

/// The log group class a group that is not reserved for vended delivery is created in,
/// from `logs::DEFAULT_LOG_GROUP_CLASS`.
const STANDARD_LOG_GROUP_CLASS: &str = "STANDARD";

/// The names `CreateApp` gives the two environments it creates, from
/// `state::default_environment_name`: the lowercased `AppEnvironmentType` value.
const PRODUCTION_ENVIRONMENT: &str = "production";
const PREVIEW_ENVIRONMENT: &str = "preview";

/// Amplify Gen 3 and CloudWatch Logs over ONE engine, addressed through the production
/// router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These requests carry an unverifiable placeholder signature: this suite tests
        // the operations, not SigV4.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_amplifygen3_omega::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(
            service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        Self { router }
    }

    /// One Amplify Gen 3 call: restJson1, addressed by path.
    async fn amplify(
        &self,
        region: &str,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> (u16, Value) {
        let payload = body.map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
        let mut request = ::http::Request::builder()
            .method(method)
            .uri(format!("https://amplifygen3.{region}.amazonaws.com{path}"))
            .header("host", format!("amplifygen3.{region}.amazonaws.com"))
            .header("authorization", authorization(region, "amplifygen3"));
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        self.dispatch(request.body(payload).expect("the request builds"))
            .await
    }

    /// One CloudWatch Logs call: awsJson1_1, addressed by `x-amz-target`.
    async fn logs(&self, region: &str, operation: &str, body: &Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri(format!("https://logs.{region}.amazonaws.com/"))
            .header("host", format!("logs.{region}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("Logs_20140328.{operation}"))
            .header("authorization", authorization(region, "logs"))
            .body(Bytes::from(body.to_string()))
            .expect("the request builds");
        self.dispatch(request).await
    }

    async fn dispatch(&self, request: ::http::Request<Bytes>) -> (u16, Value) {
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        (status, body)
    }

    /// `CreateApp`, which creates the app's two default environments with it.
    async fn create_app(&self, region: &str, app_name: &str) -> (u16, Value) {
        let role = json!({"ExecutionRoleArn": format!("arn:aws:iam::{ACCOUNT}:role/amplify")});
        let body = json!({
            "AppName": app_name,
            "DefaultEnvironmentsConfiguration": [
                {"EnvironmentType": "PRODUCTION", "EnvironmentPermissionsConfig": role},
                {"EnvironmentType": "PREVIEW", "EnvironmentPermissionsConfig": role},
            ],
        });
        self.amplify(region, "POST", "/apps", Some(&body)).await
    }

    /// `CreateEnvironment`, which adds one environment to an app that exists.
    async fn create_environment(
        &self,
        region: &str,
        app_name: &str,
        environment_name: &str,
    ) -> (u16, Value) {
        let body = json!({
            "EnvironmentName": environment_name,
            "EnvironmentRoleArn": format!("arn:aws:iam::{ACCOUNT}:role/amplify"),
        });
        self.amplify(
            region,
            "POST",
            &format!("/apps/{app_name}/environments"),
            Some(&body),
        )
        .await
    }

    /// `GetEnvironment`.
    async fn get_environment(
        &self,
        region: &str,
        app_name: &str,
        environment_name: &str,
    ) -> (u16, Value) {
        self.amplify(
            region,
            "GET",
            &format!("/apps/{app_name}/environments/{environment_name}"),
            None,
        )
        .await
    }

    /// The log groups `DescribeLogGroups` reports under `prefix`, keyed by name.
    async fn log_groups_under(&self, region: &str, prefix: &str) -> BTreeMap<String, Value> {
        let (status, body) = self
            .logs(
                region,
                "DescribeLogGroups",
                &json!({"logGroupNamePrefix": prefix}),
            )
            .await;
        assert_eq!(
            status, 200,
            "DescribeLogGroups for {prefix:?} must answer 200, got {status} {body:?}"
        );
        body["logGroups"]
            .as_array()
            .map(|groups| {
                groups
                    .iter()
                    .map(|group| {
                        (
                            group["logGroupName"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string(),
                            group.clone(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The app of `case`, with every environment the case names created.
    async fn with_app(&self, case: &Case) {
        let (status, body) = self.create_app(case.region, case.app_name).await;
        assert_eq!(
            status, 200,
            "case {:?}: CreateApp must answer 200, got {status} {body:?}",
            case.app_name
        );
        for added in case.added {
            let (status, body) = self
                .create_environment(case.region, case.app_name, added)
                .await;
            assert_eq!(
                status, 200,
                "case {:?}: CreateEnvironment {added:?} must answer 200, got {status} {body:?}",
                case.app_name
            );
        }
    }
}

/// A credential-scope header for `signing_name`: these cases exercise handlers rather
/// than SigV4, but the scope is where a handler reads its Region from.
fn authorization(region: &str, signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20240101/{region}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=not-verified"
    )
}

/// One app to create and the environments it ends up with: the two `CreateApp` creates
/// and, for each name in `added`, one `CreateEnvironment` adds.
struct Case {
    region: &'static str,
    app_name: &'static str,
    added: &'static [&'static str],
}

impl Case {
    /// Every environment the app holds, and the `EnvironmentType` each is of.
    fn environments(&self) -> Vec<(String, &'static str)> {
        let mut environments = vec![
            (PRODUCTION_ENVIRONMENT.to_string(), "PRODUCTION"),
            (PREVIEW_ENVIRONMENT.to_string(), "PREVIEW"),
        ];
        environments.extend(
            self.added
                .iter()
                // An environment a caller adds is neither the app's production nor its
                // preview environment (`state::ENVIRONMENT_TYPE_CUSTOM`).
                .map(|added| ((*added).to_string(), "CUSTOM")),
        );
        environments
    }
}

/// The cases, differing along the Region, the app name, the environment names and their
/// character classes, and which create made each environment.
const CASES: &[Case] = &[
    Case {
        region: "us-east-1",
        app_name: "storefront",
        added: &[],
    },
    Case {
        region: "eu-west-2",
        app_name: "my-shop-2",
        added: &["staging"],
    },
    Case {
        region: "ap-southeast-1",
        app_name: "A",
        added: &["qa_1", "load-test-7"],
    },
];

/// The access-log group of every environment created delivering to CloudWatch Logs is
/// created with that environment, and `DescribeLogGroups` reports it with the members a
/// vended access-log group carries — while an environment created delivering nothing gets
/// no group at all.
#[tokio::test]
async fn describe_log_groups_reports_the_group_of_every_delivering_environment() {
    for case in CASES {
        let emulator = Emulator::new();
        emulator.with_app(case).await;

        let reported = emulator
            .log_groups_under(
                case.region,
                &format!("/aws/amplifygen3/{}/", case.app_name),
            )
            .await;
        let names: Vec<&String> = reported.keys().collect();
        let delivering: Vec<(String, &str)> = case
            .environments()
            .into_iter()
            .filter(|(_, environment_type)| {
                delivers_access_logs_to_cloud_watch_logs(environment_type)
            })
            .collect();
        assert_eq!(
            names.len(),
            delivering.len(),
            "case {:?}: expected one group per delivering environment ({delivering:?}), got \
             {names:?}",
            case.app_name
        );

        for (environment, _) in &delivering {
            let name = access_log_group_name(case.app_name, environment);
            let group = reported.get(&name).unwrap_or_else(|| {
                panic!(
                    "case {:?}: DescribeLogGroups must report {name:?}, got {names:?}",
                    case.app_name
                )
            });
            let expected_arn = format!("arn:aws:logs:{}:{ACCOUNT}:log-group:{name}", case.region);
            let case_name = format!("{} {environment}", case.app_name);
            assert_eq!(
                group["logGroupArn"].as_str(),
                Some(expected_arn.as_str()),
                "case {case_name:?}: expected the group's logGroupArn, got {:?}",
                group["logGroupArn"]
            );
            assert_eq!(
                group["arn"].as_str(),
                Some(format!("{expected_arn}:*").as_str()),
                "case {case_name:?}: expected the group's arn, got {:?}",
                group["arn"]
            );
            assert_eq!(
                group["logGroupClass"].as_str(),
                Some(STANDARD_LOG_GROUP_CLASS),
                "case {case_name:?}: expected the standard log group class, got {:?}",
                group["logGroupClass"]
            );
            assert_eq!(
                group["retentionInDays"].as_i64(),
                Some(i64::from(ACCESS_LOG_RETENTION_IN_DAYS)),
                "case {case_name:?}: expected the vended group's retention, got {:?}",
                group["retentionInDays"]
            );
            assert_eq!(
                group["metricFilterCount"].as_i64(),
                Some(0),
                "case {case_name:?}: expected no metric filter, got {:?}",
                group["metricFilterCount"]
            );
            assert_eq!(
                group["storedBytes"].as_i64(),
                Some(0),
                "case {case_name:?}: expected nothing stored, got {:?}",
                group["storedBytes"]
            );
            assert_eq!(
                group["deletionProtectionEnabled"].as_bool(),
                Some(false),
                "case {case_name:?}: expected deletion protection off, got {:?}",
                group["deletionProtectionEnabled"]
            );
            assert_eq!(
                group["bearerTokenAuthenticationEnabled"].as_bool(),
                Some(false),
                "case {case_name:?}: expected bearer token authentication off, got {:?}",
                group["bearerTokenAuthenticationEnabled"]
            );
            assert!(
                group["creationTime"].as_i64().is_some_and(|at| at > 0),
                "case {case_name:?}: expected a creation instant, got {:?}",
                group["creationTime"]
            );
        }

        // An environment created delivering nothing has no group under its own name
        // either: the group follows the delivery, not the environment.
        for (environment, environment_type) in case.environments() {
            if delivers_access_logs_to_cloud_watch_logs(environment_type) {
                continue;
            }
            let name = access_log_group_name(case.app_name, &environment);
            assert!(
                !reported.contains_key(&name),
                "case {:?}: expected no group for {environment:?}, got {name:?} among {names:?}",
                case.app_name
            );
        }
    }
}

/// The environment REPORTS the delivery it was created with: a delivering environment's
/// `Web.AccessLogConfig.CloudWatchLogsConfig` names the ARN `DescribeLogGroups` reports,
/// and one created delivering nothing reports the delivery off and names no group.
#[tokio::test]
async fn an_environment_reports_the_delivery_it_was_created_with() {
    for case in CASES {
        let emulator = Emulator::new();
        emulator.with_app(case).await;
        let reported = emulator
            .log_groups_under(
                case.region,
                &format!("/aws/amplifygen3/{}/", case.app_name),
            )
            .await;

        for (environment, environment_type) in case.environments() {
            let case_name = format!("{} {environment}", case.app_name);
            let delivers = delivers_access_logs_to_cloud_watch_logs(environment_type);
            let (status, body) = emulator
                .get_environment(case.region, case.app_name, &environment)
                .await;
            assert_eq!(
                status, 200,
                "case {case_name:?}: GetEnvironment must answer 200, got {status} {body:?}"
            );
            let delivery = &body["Web"]["AccessLogConfig"]["CloudWatchLogsConfig"];
            assert_eq!(
                delivery["Status"].as_str(),
                Some(if delivers {
                    CLOUD_WATCH_LOGS_DELIVERY_ENABLED
                } else {
                    ACCESS_LOG_DELIVERY_DISABLED
                }),
                "case {case_name:?}: expected the delivery this environment is created \
                 with, got {:?}",
                body["Web"]
            );
            assert_eq!(
                delivery["SamplingRate"].as_i64(),
                Some(i64::from(if delivers {
                    DEFAULT_ACCESS_LOG_SAMPLING_RATE
                } else {
                    DISABLED_ACCESS_LOG_SAMPLING_RATE
                })),
                "case {case_name:?}: expected the sampling rate of that delivery, got {:?}",
                delivery["SamplingRate"]
            );
            // An environment delivering to a group names that group, and one delivering
            // nothing names none — an ARN is only reported for a group that exists.
            let named = delivery["LogGroupArn"].as_str();
            let held = reported
                .get(&access_log_group_name(case.app_name, &environment))
                .and_then(|group| group["logGroupArn"].as_str().map(str::to_string));
            assert_eq!(
                named.map(str::to_string),
                held,
                "case {case_name:?}: the environment must name the group \
                 DescribeLogGroups reports, got {named:?}"
            );
            assert_eq!(
                named.is_some(),
                delivers,
                "case {case_name:?}: a group is named only where the delivery is on, got \
                 {named:?}"
            );
            // "The Amazon S3 delivery settings": an environment is created delivering to
            // no bucket, so that delivery is off and names none.
            let s3 = &body["Web"]["AccessLogConfig"]["S3Config"];
            assert_eq!(
                (s3["Status"].as_str(), s3["SamplingRate"].as_i64()),
                (
                    Some(ACCESS_LOG_DELIVERY_DISABLED),
                    Some(i64::from(DISABLED_ACCESS_LOG_SAMPLING_RATE))
                ),
                "case {case_name:?}: expected the Amazon S3 delivery off, got {s3:?}"
            );
        }
    }
}

/// One app's group is not another's: the name carries the app and the environment it
/// belongs to, so two apps cannot share one group, and each app's prefix selects its own.
#[tokio::test]
async fn each_app_gets_its_own_access_log_group() {
    const REGION: &str = "us-east-1";
    const APPS: [&str; 2] = ["first-app", "second-app"];
    let emulator = Emulator::new();
    for app_name in APPS {
        let (status, body) = emulator.create_app(REGION, app_name).await;
        assert_eq!(
            status, 200,
            "case {app_name:?}: CreateApp must answer 200, got {status} {body:?}"
        );
    }

    for app_name in APPS {
        let reported = emulator
            .log_groups_under(REGION, &format!("/aws/amplifygen3/{app_name}/"))
            .await;
        let names: Vec<&String> = reported.keys().collect();
        assert_eq!(
            names,
            vec![&access_log_group_name(app_name, PRODUCTION_ENVIRONMENT)],
            "case {app_name:?}: expected this app's own group alone, got {names:?}"
        );
    }

    // Both are in the account, which is what the read across the service's groups
    // reports.
    let all = emulator.log_groups_under(REGION, "/aws/amplifygen3/").await;
    let names: Vec<&String> = all.keys().collect();
    assert_eq!(
        names.len(),
        APPS.len(),
        "expected one group per app, got {names:?}"
    );
}
