// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the MLflow UI endpoint a READ of an MLflow surface reports.
//!
//! RULE: a successful read of a SageMaker resource whose managed web UI this emulator serves
//! reports the address of that UI — `DescribeMlflowApp`'s `Url` and
//! `DescribeMlflowTrackingServer`'s `TrackingServerUrl` — built on the endpoint the request
//! arrived on plus the resource's own path, read off the stored resource, so it is reported
//! for the life of the resource, stable across reads, distinct per resource, and an address
//! THIS emulator answers at: fetched with no grant it refuses the sign-in, and fetched with
//! the grant the presign minted it opens that resource's own session.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router uses, on the shared `Emulator`
//! harness in `inference_deployment_lifecycle`; the published address is fetched the way a
//! browser fetches it (`Emulator::fetch`).
//!
//! In this harness the router is served on no port, so the base it publishes is
//! `smithy_server_runtime::UNSERVED_URL_BASE` — the same value `ctx.endpoint()` answers
//! in-process, where a served emulator answers its data port's base. What the rows pin is
//! that the reported address is built on THAT base, never on a host of AWS's own: a client of
//! the emulator resolves no `*.sagemaker.aws` name.

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state as sm;

use crate::inference_deployment_lifecycle::{str_field, Emulator};
use crate::mlflow_app_lifecycle::{minimal as mlflow_app_body, mlflow_app_id, ROLE};

/// Which MLflow surface a row exercises: the two resources this service publishes a managed
/// MLflow UI for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Surface {
    /// An MLflow App, addressed by the ARN its create minted.
    App,
    /// An MLflow tracking server, addressed by its `TrackingServerName`.
    TrackingServer,
}

impl Surface {
    /// The operation that stands the surface up.
    fn create(self) -> &'static str {
        match self {
            Self::App => "CreateMlflowApp",
            Self::TrackingServer => "CreateMlflowTrackingServer",
        }
    }

    /// The read whose projection must carry the UI address.
    fn read(self) -> &'static str {
        match self {
            Self::App => "DescribeMlflowApp",
            Self::TrackingServer => "DescribeMlflowTrackingServer",
        }
    }

    /// The operation that signs a holder in to that UI.
    fn presign(self) -> &'static str {
        match self {
            Self::App => "CreatePresignedMlflowAppUrl",
            Self::TrackingServer => "CreatePresignedMlflowTrackingServerUrl",
        }
    }

    /// The read's output member the UI address travels in: `Url` for an MLflow App (recorded
    /// behaviour — the on-disk `DescribeMlflowAppResponse` declares no such member), and the
    /// modelled `TrackingServerUrl` for a tracking server
    /// (`smithy_query(query="operation",operation="DescribeMlflowTrackingServer")`, "The URL
    /// to connect to the MLflow UI attached to the tracking server").
    fn url_member(self) -> &'static str {
        match self {
            Self::App => "Url",
            Self::TrackingServer => "TrackingServerUrl",
        }
    }

    /// The resource kind the UI address names the surface by, as that resource's own ARN
    /// pattern spells it (`…:mlflow-app/`, `…:mlflow-tracking-server/`).
    fn kind(self) -> &'static str {
        match self {
            Self::App => "mlflow-app",
            Self::TrackingServer => "mlflow-tracking-server",
        }
    }
}

/// The smallest `CreateMlflowTrackingServer` request: the three members the model marks
/// required.
fn tracking_server_body(name: &str) -> Value {
    json!({
        "TrackingServerName": name,
        "ArtifactStoreUri": "s3://artifacts-bucket/mlflow",
        "RoleArn": ROLE,
    })
}

/// One created surface: how a read addresses it, how the UI address names it, and the ARN its
/// session reports.
struct Created {
    surface: Surface,
    /// The body a read of this surface carries.
    read: Value,
    /// The resource's own identifier in the published address.
    resource: String,
    arn: String,
}

/// Create the surface a row names in `region` through this service's own API.
async fn create(
    emulator: &Emulator,
    case: &str,
    region: &str,
    surface: Surface,
    body: &Value,
) -> Created {
    let (status, created) = emulator.call_in(region, surface.create(), body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {} must answer HTTP 200, got {status} with {created:?}",
        surface.create()
    );
    match surface {
        Surface::App => {
            let arn = str_field(&created, "Arn");
            Created {
                surface,
                read: json!({ "Arn": arn.clone() }),
                resource: mlflow_app_id(&arn).to_string(),
                arn,
            }
        }
        Surface::TrackingServer => {
            let name = str_field(body, "TrackingServerName");
            Created {
                surface,
                read: json!({ "TrackingServerName": name.clone() }),
                resource: name,
                arn: str_field(&created, "TrackingServerArn"),
            }
        }
    }
}

/// The UI address `created` must report, spelled out here rather than taken from the service:
/// the base this emulator publishes, the reserved `_aws` namespace, this service's plane, the
/// resource, and the `auth` segment the UI signs a holder in at.
fn expected_url(created: &Created) -> String {
    format!(
        "{}/_aws/sagemaker/{}/{}/auth",
        smithy_server_runtime::UNSERVED_URL_BASE,
        created.surface.kind(),
        created.resource
    )
}

/// The UI address a read of `created` reports, with the structural checks every caller makes:
/// the address the rule prescribes, inside the published length bound, and naming no host AWS
/// serves.
async fn reported_url(emulator: &Emulator, case: &str, region: &str, created: &Created) -> String {
    let (status, read) = emulator
        .call_in(region, created.surface.read(), &created.read)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: {} must answer HTTP 200, got {status} with {read:?}",
        created.surface.read()
    );
    let member = created.surface.url_member();
    let url = read
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {case:?}: a successful {} must report {member}, got {read:?}",
                created.surface.read())
        })
        .to_string();
    assert_eq!(
        url,
        expected_url(created),
        "case {case:?}: {member} must address this emulator's own endpoint and the \
         resource's own path, got {url:?}"
    );
    // Both members are modelled (or recorded) as a URL of at most 2048 bytes
    // (`MlflowAppUrl`, `TrackingServerUrl`: len 0..2048).
    assert!(
        url.len() <= 2048,
        "case {case:?}: {member} must stay inside len 0..2048, got {} bytes in {url:?}",
        url.len()
    );
    assert!(
        !url.contains("sagemaker.aws") && !url.contains("amazonaws.com"),
        "case {case:?}: a published address must not name a host AWS serves, got {url:?}"
    );
    url
}

/// The rows the rule is asserted over: both surfaces, each with resource shapes that differ
/// along what the rule generalises over — which surface publishes the UI, the signed region,
/// the name's length and shape (both published bounds of the 1..256 name), and which optional
/// create members the request carries.
fn rows() -> Vec<(&'static str, &'static str, Surface, Value)> {
    let longest_app_name = format!("a{}", "b".repeat(255));
    let longest_server_name = format!("s{}", "t".repeat(255));
    vec![
        (
            "an MLflow App with the required members only",
            "us-east-1",
            Surface::App,
            mlflow_app_body("ui-minimal"),
        ),
        (
            "an MLflow App with every optional member, in another region",
            "eu-west-3",
            Surface::App,
            json!({
                "Name": "ui-full",
                "ArtifactStoreUri": "s3://mlflow-artifacts/full/",
                "RoleArn": ROLE,
                "KmsKeyId": "alias/mlflow-key",
                "ModelRegistrationMode": "AutoModelRegistrationEnabled",
                "WeeklyMaintenanceWindowStart": "Tue:03:30",
                "AccountDefaultStatus": "ENABLED",
                "DefaultDomainIdList": ["d-abc123456789"],
                "Tags": [{ "Key": "team", "Value": "ml" }],
            }),
        ),
        (
            "an MLflow App whose name is at the published upper bound",
            "us-gov-west-1",
            Surface::App,
            mlflow_app_body(&longest_app_name),
        ),
        (
            "an MLflow App whose name is a single character",
            "ap-southeast-2",
            Surface::App,
            mlflow_app_body("a"),
        ),
        (
            "a tracking server with the required members only",
            "us-east-1",
            Surface::TrackingServer,
            tracking_server_body("ui-server"),
        ),
        (
            "a tracking server with every optional member, in another region",
            "eu-west-3",
            Surface::TrackingServer,
            json!({
                "TrackingServerName": "ui-server-full",
                "ArtifactStoreUri": "https://artifacts.example.invalid/mlflow",
                "RoleArn": ROLE,
                "TrackingServerSize": "Medium",
                "MlflowVersion": "2.16.2",
                "AutomaticModelRegistration": true,
                "WeeklyMaintenanceWindowStart": "Sat:23:59",
            }),
        ),
        (
            "a tracking server whose name is at the published upper bound",
            "us-gov-west-1",
            Surface::TrackingServer,
            tracking_server_body(&longest_server_name),
        ),
    ]
}

/// RULE: every successful read of an MLflow surface reports the address this emulator serves
/// that surface's MLflow UI at — distinct per resource, identical on a repeated read, refused
/// to a fetch that signs in with nothing, and opening that resource's own session once the
/// presign's grant travels with it.
#[tokio::test]
async fn every_read_of_an_mlflow_surface_reports_the_ui_address_this_emulator_serves() {
    let mut published: Vec<String> = Vec::new();
    for (case, region, surface, body) in rows() {
        let emulator = Emulator::new();
        let created = create(&emulator, case, region, surface, &body).await;
        let url = reported_url(&emulator, case, region, &created).await;

        // The address belongs to THIS resource: no two resources are published at one
        // address, and a second read of the same resource reports the same one.
        assert!(
            !published.contains(&url),
            "case {case:?}: every resource must publish its own address, got {url:?} twice"
        );
        let again = reported_url(&emulator, case, region, &created).await;
        assert_eq!(
            again, url,
            "case {case:?}: the published address must be stable across reads"
        );
        published.push(url.clone());

        // The emulator ANSWERS there: a fetch that signs in with nothing is refused the
        // session rather than reaching a host that resolves nowhere.
        let (status, body) = emulator.fetch(&url).await;
        assert_eq!(
            status, 403,
            "case {case:?}: the published address must refuse a fetch carrying no grant, got \
             {status} {body:?}"
        );

        // And the presigned URL for the same resource IS this address signed in to: the UI
        // address with the grant the mint recorded appended to it.
        let minted = emulator
            .ok(created.surface.presign(), &created.read)
            .await;
        let authorized = str_field(&minted, "AuthorizedUrl");
        assert!(
            authorized.starts_with(&format!("{url}?")),
            "case {case:?}: the presigned URL must be the published address with a grant on \
             it ({url:?}), got {authorized:?}"
        );
        let (status, session) = emulator.fetch(&authorized).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the published address must open the session the grant describes, \
             got {status} {session:?}"
        );
        let session: Value = serde_json::from_str(&session).unwrap_or_else(|error| {
            panic!("case {case:?}: the session must be JSON, got {session:?}: {error}")
        });
        assert_eq!(
            str_field(&session, "ResourceArn"),
            created.arn,
            "case {case:?}: the session must name the resource whose UI it opens, got \
             {session:?}"
        );
    }
}

/// Bring the stored resource's `Creating` -> `Created` transition due by moving the instant
/// the clock owes it into the past, so the next reporting call materialises it. The clock is
/// what owes the transition, so this waits on nothing and asserts on no elapsed time.
fn due_now(emulator: &Emulator, created: &Created) {
    let state =
        sm::service_state(&*emulator.engine).expect("the SageMaker store is on the shared engine");
    let mut guard = state.lock();
    match created.surface {
        Surface::App => {
            let app = guard
                .mlflow_apps
                .get_mut(&created.arn)
                .expect("the created MLflow App is in the store");
            app.created_at -= sm::MLFLOW_APP_CREATED_AFTER;
        }
        Surface::TrackingServer => {
            let server = guard
                .mlflow_tracking_servers
                .get_mut(&created.resource)
                .expect("the created tracking server is in the store");
            server.created_due_at -= sm::TRACKING_SERVER_CREATED_AFTER;
        }
    }
}

/// RULE: the address is a property of the resource, not of the call that read it — a surface
/// still coming up publishes the same UI address as the settled one, and a change to the
/// resource's own configuration does not move it.
#[tokio::test]
async fn the_published_ui_address_survives_the_clock_and_a_later_change() {
    for (case, region, surface, body) in rows() {
        let emulator = Emulator::new();
        let created = create(&emulator, case, region, surface, &body).await;

        // While the service is still standing the resource up.
        let coming_up = reported_url(&emulator, case, region, &created).await;

        // Once the transition the clock owed has been materialised.
        due_now(&emulator, &created);
        let settled = reported_url(&emulator, case, region, &created).await;
        assert_eq!(
            settled, coming_up,
            "case {case:?}: the published address must not move when the status does"
        );

        // And after a change to the resource's own configuration.
        let changed = match surface {
            Surface::App => {
                let mut update = created.read.clone();
                update["Name"] = json!("ui-renamed");
                emulator.call_in(region, "UpdateMlflowApp", &update).await
            }
            Surface::TrackingServer => {
                let mut update = created.read.clone();
                update["TrackingServerSize"] = json!("Large");
                emulator
                    .call_in(region, "UpdateMlflowTrackingServer", &update)
                    .await
            }
        };
        assert_eq!(
            changed.0, 200,
            "case {case:?}: the update must be accepted, got {} with {:?}",
            changed.0, changed.1
        );
        let after_change = reported_url(&emulator, case, region, &created).await;
        assert_eq!(
            after_change, settled,
            "case {case:?}: the published address must survive a change to the resource"
        );
    }
}
