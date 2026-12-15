// SPDX-License-Identifier: CC0-1.0

//! The MLflow app slice of this service's state: the [`MlflowApp`] record, the id its ARN
//! is addressed by, and the values the SERVICE itself assigns an app (the MLflow release
//! it runs and the maintenance window it schedules).

use super::*;

/// The MLflow release an app this service stands up runs, reported as
/// `DescribeMlflowApp`'s `MlflowVersion` (`MlflowVersion`, `len 0..16`, `pattern
/// ^[0-9]*.[0-9]*.[0-9]*$`).
///
/// `CreateMlflowApp` takes NO version member, so the version is the service's to choose
/// and the same for every app one emulator run holds: it is a property of the managed
/// MLflow this service offers, not of any request. The value is one of the releases AWS
/// publishes for SageMaker's managed MLflow (the "How it works" page the model's
/// `CreateMlflowTrackingServer$MlflowVersion` documentation links to), spelled as the
/// MAJOR.MINOR.PATCH triple the member's pattern accepts.
pub const MLFLOW_APP_VERSION: &str = "2.16.2";

/// The weekly maintenance window an MLflow app is scheduled in when the create names
/// none, as `WeeklyMaintenanceWindowStart` spells one (`len 0..9`, `pattern
/// ^(Mon|Tue|Wed|Thu|Fri|Sat|Sun):([01]\d|2[0-3]):([0-5]\d)$`): SageMaker maintains
/// every app it holds, so the window exists whether or not the caller picked one, and a
/// caller that picked none is told which window the service picked for it.
///
/// Midnight UTC at the start of the week — the quietest hour of a managed service's
/// week, and the one the model's own example (`TUE:03:30`) is a caller's alternative to.
pub const DEFAULT_WEEKLY_MAINTENANCE_WINDOW_START: &str = "Sun:00:00";

/// A fresh server-minted MLflow app id: the resource segment of a `MlflowAppArn`, which
/// the model constrains only up to `mlflow-app/` and leaves to the service after it.
///
/// `app-` and twelve upper-case characters — the FORM the recorded `CreateMlflowApp`
/// response's ARN carries, and the one this service states for its other app resource in
/// that resource's own ARN pattern (`partner-app\/app-[A-Z0-9]{12}`), so both of this
/// service's apps are addressed by an id of one form. The caller never supplies it: an
/// MLflow app is addressed by its ARN and its name is documented as no part of that ARN,
/// so the id is derived from nothing in the request.
///
/// The layout is minted once, by [`mint_app_id`], rather than spelled out again here.
pub fn mint_mlflow_app_id() -> String {
    mint_app_id()
}

/// An MLflow app created by `CreateMlflowApp`, as `DescribeMlflowApp` replays it.
///
/// `created_at` is the instant the clock owes the `Creating` -> `Created` transition;
/// like an endpoint's, it is stored and materialised by whichever reporting call first
/// runs at or after it.
///
/// Every member a request can carry mirrors what the create carried, so a describe
/// replays the request rather than a value invented on the read path.
/// `model_registration_mode` is the one request member with a DOCUMENTED default, so it
/// is stored resolved; the other optional request members stay `None` when the request
/// named none, because the model documents no default for them.
///
/// `mlflow_version` and `weekly_maintenance_window_start` are not optional, because they
/// are not the caller's to leave out: SageMaker runs the app on a concrete MLflow release
/// ([`MLFLOW_APP_VERSION`] — no request member names one at all) and maintains it in a
/// concrete window ([`DEFAULT_WEEKLY_MAINTENANCE_WINDOW_START`] when the create named
/// none), so both are resolved once at create time and reported on every read.
///
/// `created_by` is stored at creation (through [`caller_user_context`], as
/// `CreateModelPackageGroup` does) rather than rebuilt per read, so every later read
/// reports the identity that actually created the app.
#[derive(Debug, Clone)]
pub struct MlflowApp {
    pub arn: String,
    pub name: String,
    pub artifact_store_uri: String,
    pub role_arn: String,
    pub kms_key_id: Option<String>,
    /// The fine-grained access control configuration the create (or a later update)
    /// declared, or `None` for an app that declared none: "If you don't specify this
    /// parameter, the app doesn't use FGAC" (`AccessControlConfiguration$Status`).
    pub access_control_configuration: Option<AccessControlConfiguration>,
    pub model_registration_mode: String,
    /// The MLflow release this app runs, assigned by the service (see
    /// [`MLFLOW_APP_VERSION`]).
    pub mlflow_version: String,
    /// The window the app is maintained in: the one the create named, or
    /// [`DEFAULT_WEEKLY_MAINTENANCE_WINDOW_START`] when it named none.
    pub weekly_maintenance_window_start: String,
    pub account_default_status: Option<String>,
    pub default_domain_id_list: Option<Vec<String>>,
    pub tags: Vec<Tag>,
    pub status: String,
    pub created_by: UserContext,
    pub creation_time: SystemTime,
    pub last_modified_time: SystemTime,
    pub created_at: SystemTime,
    /// Every presigned-URL grant `CreatePresignedMlflowAppUrl` minted for this app whose
    /// session could still be in use, oldest first. Same record as a notebook instance's
    /// and a partner app's ([`PresignedUrlGrant`]), written through the crate's one
    /// presigned-grant record ([`record_presigned_grant`]), because the three carry the
    /// same thing: the token the published URL authenticates the session with.
    pub grants: Vec<PresignedUrlGrant>,
}

impl MlflowApp {
    /// Materialise the `Creating` -> `Created` transition the clock already owes, the
    /// way [`Endpoint::settle_status`] does: it was due at `created_at` whether or not
    /// anybody described the app, and `LastModifiedTime` moves to the instant it was
    /// due rather than to "now", so the value is stable across later reads.
    ///
    /// Answers whether the transition happened on this call.
    pub fn settle_status(&mut self, now: SystemTime) -> bool {
        if self.status == MLFLOW_APP_CREATING && now >= self.created_at {
            self.status = MLFLOW_APP_CREATED.to_string();
            self.last_modified_time = self.created_at;
            return true;
        }
        false
    }
}
