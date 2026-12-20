// SPDX-License-Identifier: CC0-1.0

//! The MLflow app slice of this service's state: the [`MlflowApp`] record, the id its ARN
//! is addressed by, and the values the SERVICE itself assigns an app (the MLflow release
//! it runs and the maintenance window it schedules).

use super::*;
use crate::ops::types::ResourceNotFound;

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

/// `MlflowAppStatus`'s members an app moves through once a caller CHANGES it
/// (`smithy_query` shape=MlflowAppStatus: Creating | Created | CreateFailed | Updating |
/// Updated | UpdateFailed | Deleting | DeleteFailed | Deleted), beside the two the create
/// reaches ([`MLFLOW_APP_CREATING`], [`MLFLOW_APP_CREATED`]). Named here so no handler
/// compares a bare string literal.
///
/// The transient status `UpdateMlflowApp` leaves an app in while the change it asked for is
/// in flight.
pub const MLFLOW_APP_UPDATING: &str = "Updating";
/// See [`MLFLOW_APP_UPDATING`]: the settled status the clock owes an app an update moved.
pub const MLFLOW_APP_UPDATED: &str = "Updated";
/// See [`MLFLOW_APP_UPDATING`]: the transient status `DeleteMlflowApp` leaves an app in
/// while SageMaker is taking it down.
pub const MLFLOW_APP_DELETING: &str = "Deleting";
/// See [`MLFLOW_APP_UPDATING`]: the terminal status the clock owes a deleted app, which is
/// what a client waiting for the teardown before releasing the app's artifact store and
/// role reads.
pub const MLFLOW_APP_DELETED: &str = "Deleted";

/// How long after `UpdateMlflowApp` the clock owes the `Updating` -> `Updated` transition.
///
/// The same compressed, never-zero span the create takes ([`MLFLOW_APP_CREATED_AFTER`]), for
/// the same reason: a caller that describes the app straight after asking for the change
/// still observes it mid-change, one that waits observes the change settled. The due instant
/// is stored rather than slept on.
pub const MLFLOW_APP_UPDATED_AFTER: Duration = MLFLOW_APP_CREATED_AFTER;

/// How long after `DeleteMlflowApp` the clock owes the `Deleting` -> `Deleted` transition.
/// Same terms as [`MLFLOW_APP_UPDATED_AFTER`].
pub const MLFLOW_APP_DELETED_AFTER: Duration = MLFLOW_APP_CREATED_AFTER;

/// How this service states that the account holds no MLflow app under the ARN a request
/// named — never created, or addressed in another Region or account.
///
/// Recorded wire behaviour: the sentence is WHOLLY fixed for this error class and
/// interpolates nothing from the request — no ARN, no name, no id — because the caller
/// already addressed the app it asked about, so every ARN that resolves to no app is
/// refused with the identical body.
pub const MLFLOW_APP_DOES_NOT_EXIST: &str = "MLflow app entity does not exist.";

/// The modelled `ResourceNotFound` every operation addressed by `MlflowAppArn` answers when
/// the store holds no app under that ARN, carrying [`MLFLOW_APP_DOES_NOT_EXIST`].
///
/// One constructor for the read, the update and the delete, so the three cannot drift on how
/// a missing app is reported.
#[must_use]
pub fn mlflow_app_not_found() -> ResourceNotFound {
    ResourceNotFound {
        message: Some(MLFLOW_APP_DOES_NOT_EXIST.to_string()),
    }
}

/// How this service states that an MLflow app cannot take the change asked of it from the
/// state it is in: the fixed text, the verb of the call, and the state the app is in — in
/// UPPER CASE, inside round brackets, as recorded SageMaker responses spell it.
///
/// Recorded wire behaviour for the delete of an app that is already down
/// (`Can't delete Mlflow App in the state (DELETED).`), so the only variable parts are the
/// call's own verb and the state read off the record. One function for every operation that
/// CHANGES an app, so the update and the delete word the same fact the same way.
#[must_use]
pub fn mlflow_app_state_refusal(action: &str, status: &str) -> String {
    format!(
        "Can't {action} Mlflow App in the state ({}).",
        status.to_uppercase()
    )
}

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
    /// Where this app's MLflow tracking UI is served, as `DescribeMlflowApp` reports it:
    /// the address the create resolved for the app ([`served_ui_url`]), minted ONCE on the
    /// write path so every later reader replays the same endpoint and
    /// `CreatePresignedMlflowAppUrl` publishes that same address with a grant on it.
    pub url: String,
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
    /// Who last changed the app: the creating identity until a call changes it, when
    /// `UpdateMlflowApp` records the identity behind that call — the same reading
    /// [`Trial`] applies to its own `LastModifiedBy`.
    pub last_modified_by: UserContext,
    pub creation_time: SystemTime,
    pub last_modified_time: SystemTime,
    pub created_at: SystemTime,
    /// The instant the clock owes the `Updating` -> `Updated` transition an update asked
    /// for, and `None` when no change is in flight. Carried beside `created_at` rather
    /// than replacing it, so an app still coming up keeps the instant its creation was
    /// owed at.
    pub updated_at: Option<SystemTime>,
    /// The instant the clock owes the `Deleting` -> `Deleted` transition a delete asked
    /// for, and `None` while no delete is in flight.
    pub deleted_at: Option<SystemTime>,
    /// Every presigned-URL grant `CreatePresignedMlflowAppUrl` minted for this app whose
    /// session could still be in use, oldest first. Same record as a notebook instance's
    /// and a partner app's ([`PresignedUrlGrant`]), written through the crate's one
    /// presigned-grant record ([`record_presigned_grant`]), because the three carry the
    /// same thing: the token the published URL authenticates the session with.
    pub grants: Vec<PresignedUrlGrant>,
}

impl MlflowApp {
    /// Materialise whichever status transition the clock already owes, the way
    /// [`Endpoint::settle_status`] does: each was due at its stored instant whether or
    /// not anybody described the app, and `LastModifiedTime` moves to the instant the
    /// transition was due rather than to "now", so the value is stable across later reads.
    ///
    /// Three transitions, each on its own stored instant: `Creating` -> `Created` from the
    /// create, `Updating` -> `Updated` from an update, and `Deleting` -> `Deleted` from a
    /// delete.
    ///
    /// Answers whether the transition happened on this call.
    pub fn settle_status(&mut self, now: SystemTime) -> bool {
        if self.status == MLFLOW_APP_CREATING && now >= self.created_at {
            self.status = MLFLOW_APP_CREATED.to_string();
            self.last_modified_time = self.created_at;
            return true;
        }
        if self.status == MLFLOW_APP_UPDATING {
            if let Some(due) = self.updated_at.filter(|due| now >= *due) {
                self.status = MLFLOW_APP_UPDATED.to_string();
                self.last_modified_time = due;
                self.updated_at = None;
                return true;
            }
        }
        if self.status == MLFLOW_APP_DELETING {
            if let Some(due) = self.deleted_at.filter(|due| now >= *due) {
                self.status = MLFLOW_APP_DELETED.to_string();
                self.last_modified_time = due;
                self.deleted_at = None;
                return true;
            }
        }
        false
    }

    /// Whether a change can be started on the app as its record stands: a second change
    /// cannot be started over one the service has not finished making, so an app whose own
    /// creation or last update is still in flight takes none, and neither does one being
    /// taken down. The caller materialises what the clock owes first, so this is judged on
    /// the status a read would report at that instant.
    ///
    /// The one predicate every operation that CHANGES an app is stated in terms of — the
    /// update and the delete — so the two cannot drift on which states they are taken from.
    #[must_use]
    pub fn accepts_change(&self) -> bool {
        matches!(
            self.status.as_str(),
            MLFLOW_APP_CREATED | MLFLOW_APP_UPDATED
        )
    }

    /// Put the app into the transient `Updating` status an accepted update leaves it in,
    /// with the clock owing it `Updated` [`MLFLOW_APP_UPDATED_AFTER`] later — stored as an
    /// instant and never slept on ([`Self::settle_status`]). The span is never zero, so a
    /// caller acting straight after the update still observes the app mid-change.
    pub fn begin_update(&mut self, now: SystemTime, by: UserContext) {
        self.status = MLFLOW_APP_UPDATING.to_string();
        self.last_modified_by = by;
        self.last_modified_time = now;
        self.updated_at = Some(now + MLFLOW_APP_UPDATED_AFTER);
    }

    /// Put the app into the transient `Deleting` status an accepted delete leaves it in,
    /// with the clock owing it `Deleted` [`MLFLOW_APP_DELETED_AFTER`] later, on the same
    /// terms as [`Self::begin_update`].
    ///
    /// No change the clock still owed survives the teardown: an app being taken down is not
    /// going to reach `Created` or `Updated` afterwards.
    pub fn begin_delete(&mut self, now: SystemTime, by: UserContext) {
        self.status = MLFLOW_APP_DELETING.to_string();
        self.last_modified_by = by;
        self.last_modified_time = now;
        self.updated_at = None;
        self.deleted_at = Some(now + MLFLOW_APP_DELETED_AFTER);
    }
}
