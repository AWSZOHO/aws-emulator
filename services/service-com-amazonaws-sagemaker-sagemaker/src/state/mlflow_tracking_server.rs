// SPDX-License-Identifier: CC0-1.0

//! The MLflow tracking-server slice of this service's state: the
//! [`MlflowTrackingServer`] record, the defaults the service supplies for it, its
//! statuses and its clock-owed span.

use super::*;

/// The ARN resource kind an MLflow tracking server carries, i.e. the `<kind>` in
/// [`resource_arn`]. Fixed by `TrackingServerArn`'s modelled pattern
/// (`^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:mlflow-tracking-server/`), and
/// named once here so the create and the describe mint and match the same ARN.
pub const TRACKING_SERVER_KIND: &str = "mlflow-tracking-server";

/// See [`MODEL_QUOTA`]. Bounds the MLflow tracking-server store the same way, and is
/// what `CreateMlflowTrackingServer` answers `ResourceLimitExceeded` past.
pub const MLFLOW_TRACKING_SERVER_QUOTA: usize = 1_000;

/// How long after `CreateMlflowTrackingServer` the clock owes the `Creating` ->
/// `Created` transition on a tracking server. Same shape as
/// [`ENDPOINT_IN_SERVICE_AFTER`]: a caller that describes the server straight after
/// creating it still observes `Creating`, one that waits observes `Created`. Real
/// SageMaker takes minutes; the span is compressed, never zero.
pub const TRACKING_SERVER_CREATED_AFTER: Duration = Duration::from_millis(300);

/// How long after `UpdateMlflowTrackingServer` the clock owes the `Updating` ->
/// `Updated` transition. The same compressed, never-zero span the create takes
/// ([`TRACKING_SERVER_CREATED_AFTER`]), for the same reason: a caller that describes the
/// server straight after asking for the change still observes it mid-change, one that
/// waits observes the change settled.
pub const TRACKING_SERVER_UPDATED_AFTER: Duration = TRACKING_SERVER_CREATED_AFTER;

/// `TrackingServerStatus`'s members this emulator moves a tracking server through. The
/// modelled enum also carries the stop, start and maintenance states, which no
/// implemented operation reaches. Named here rather than shared with
/// [`STATUS_CREATING`]: that one is an `EndpointStatus` member, a different modelled
/// enum that happens to spell one state the same way.
pub const TRACKING_SERVER_CREATING: &str = "Creating";
/// See [`TRACKING_SERVER_CREATING`].
pub const TRACKING_SERVER_CREATED: &str = "Created";
/// See [`TRACKING_SERVER_CREATING`]. The transient status
/// `UpdateMlflowTrackingServer` leaves a server in while the change it asked for is in
/// flight.
pub const TRACKING_SERVER_UPDATING: &str = "Updating";
/// See [`TRACKING_SERVER_UPDATING`]. The settled status the clock owes a server the
/// update moved.
pub const TRACKING_SERVER_UPDATED: &str = "Updated";

/// `IsTrackingServerActive`'s two members: a tracking server is reported `Active` once
/// it has settled in a status in which it serves, and `Inactive` while a change of its
/// own is still in flight.
pub const TRACKING_SERVER_ACTIVE: &str = "Active";
/// See [`TRACKING_SERVER_ACTIVE`].
pub const TRACKING_SERVER_INACTIVE: &str = "Inactive";

/// The size a tracking server gets when `CreateMlflowTrackingServer` names none:
/// `TrackingServerSize`'s model doc says "The default MLflow Tracking Server
/// configuration size is \"Small\"".
pub const DEFAULT_TRACKING_SERVER_SIZE: &str = "Small";

/// An MLflow tracking server created by `CreateMlflowTrackingServer`, as
/// `DescribeMlflowTrackingServer` replays it.
///
/// `created_due_at` is the instant the clock owes the `Creating` -> `Created`
/// transition; it is stored, never slept on, and materialised by whichever reporting
/// call first runs at or after it.
///
/// `mlflow_version` and `weekly_maintenance_window_start` stay `None` when the create
/// named neither: the model documents no default for either, so the server reports no
/// value rather than one the request never asked for. `tags` is stored so a later
/// `ListTags` reports what the create carried; `DescribeMlflowTrackingServer` models no
/// tag member, so `ListTags` is the one reader that surfaces it.
///
/// `grants` holds every presigned-URL grant `CreatePresignedMlflowTrackingServerUrl`
/// minted for this server, in the crate's one presigned-grant record
/// ([`PresignedUrlGrant`]), so what a fetch of such a URL authenticates is state this
/// store holds rather than the shape of the URL.
#[derive(Debug, Clone)]
pub struct MlflowTrackingServer {
    pub name: String,
    pub arn: String,
    pub artifact_store_uri: String,
    /// Where this server's MLflow UI is served, as `DescribeMlflowTrackingServer` reports it
    /// in `TrackingServerUrl`: the address the create resolved for the server
    /// ([`served_ui_url`]), minted ONCE on the write path so every later reader replays the
    /// same endpoint and `CreatePresignedMlflowTrackingServerUrl` publishes that same address
    /// with a grant on it.
    pub url: String,
    pub size: String,
    pub mlflow_version: Option<String>,
    pub role_arn: String,
    pub automatic_model_registration: bool,
    pub weekly_maintenance_window_start: Option<String>,
    pub s3_bucket_owner_account_id: String,
    pub s3_bucket_owner_verification: bool,
    pub status: String,
    pub tags: Vec<Tag>,
    pub creation_time: SystemTime,
    pub last_modified_time: SystemTime,
    pub created_due_at: SystemTime,
    /// The instant the clock owes the `Updating` -> `Updated` transition an update asked
    /// for, `None` when no change is in flight. Carried beside `created_due_at` rather
    /// than replacing it, so a server still coming up keeps the instant its creation was
    /// owed at.
    pub updated_due_at: Option<SystemTime>,
    pub grants: Vec<PresignedUrlGrant>,
}

impl MlflowTrackingServer {
    /// Materialise whichever transition the clock already owes, the way
    /// [`Endpoint::settle_status`] does for an endpoint: it was due at its stored instant
    /// whether or not anybody described the server, so the observer makes no difference to
    /// the result, and `LastModifiedTime` moves to the instant the transition was due
    /// rather than to "now".
    ///
    /// Answers whether the transition happened on this call, so the caller can record it.
    pub fn settle_status(&mut self, now: SystemTime) -> bool {
        if self.status == TRACKING_SERVER_CREATING && now >= self.created_due_at {
            self.status = TRACKING_SERVER_CREATED.to_string();
            self.last_modified_time = self.created_due_at;
            return true;
        }
        if self.status == TRACKING_SERVER_UPDATING {
            if let Some(due_at) = self.updated_due_at {
                if now >= due_at {
                    self.status = TRACKING_SERVER_UPDATED.to_string();
                    self.last_modified_time = due_at;
                    self.updated_due_at = None;
                    return true;
                }
            }
        }
        false
    }

    /// Whether the server has settled in the status the service last moved it to, i.e.
    /// whether SageMaker is done with it for now — judged on the status the record
    /// CARRIES, so the caller materialises what the clock owes first.
    ///
    /// The one predicate [`Self::accepts_update`] and [`Self::is_active`] are each stated
    /// in terms of, so neither of those two is defined as the other: they answer different
    /// questions about the same record, and a status that settles the server without
    /// serving it (or the other way round) is added to whichever of them it belongs to.
    fn settled(&self) -> bool {
        matches!(
            self.status.as_str(),
            TRACKING_SERVER_CREATED | TRACKING_SERVER_UPDATED
        )
    }

    /// Whether a change can be started on the server as its record stands: a second change
    /// cannot be started over one the service has not finished making
    /// ([`Self::settled`]), so a server whose own creation or last update is still in
    /// flight takes none.
    pub fn accepts_update(&self) -> bool {
        self.settled()
    }

    /// Put the server into the transient `Updating` status an accepted update leaves it
    /// in, with the clock owing it `Updated` [`TRACKING_SERVER_UPDATED_AFTER`] later —
    /// stored as an instant and never slept on ([`Self::settle_status`]). The span is
    /// never zero, so a caller acting straight after the update still observes the server
    /// mid-change.
    pub fn begin_update(&mut self, now: SystemTime) {
        self.status = TRACKING_SERVER_UPDATING.to_string();
        self.last_modified_time = now;
        self.updated_due_at = Some(now + TRACKING_SERVER_UPDATED_AFTER);
    }

    /// `IsActive` for the status the server is in, as one of
    /// `IsTrackingServerActive`'s two modelled members: a server serves once the service
    /// has settled it ([`Self::settled`]), and not while a change of its own is still in
    /// flight.
    pub fn is_active(&self) -> &'static str {
        if self.settled() {
            TRACKING_SERVER_ACTIVE
        } else {
            TRACKING_SERVER_INACTIVE
        }
    }
}

/// The fixed text of [`missing_tracking_server_message`], as recorded SageMaker responses
/// word a tracking server the account does not hold: the subject is the resource kind
/// spelled in title case, the sentence addresses it BY ARN, and it closes with the colon
/// and one space the ARN follows — no quotes around the ARN and no trailing period.
const TRACKING_SERVER_NOT_FOUND_PREFIX: &str =
    "Tracking Server with the following ARN does not exist: ";

/// How this service states that the account holds no MLflow tracking server under the
/// name a request named: [`TRACKING_SERVER_NOT_FOUND_PREFIX`] followed by the name
/// RESOLVED TO ITS ARN.
///
/// One function for every operation addressed by `TrackingServerName`, so the read and
/// the presign cannot drift on how a missing server is worded. The sentence's only
/// variable part is the ARN the request's name and Region resolve to.
pub fn missing_tracking_server_message(region: &str, name: &str) -> String {
    let arn = resource_arn(region, TRACKING_SERVER_KIND, name);
    format!("{TRACKING_SERVER_NOT_FOUND_PREFIX}{arn}")
}

/// How this service states that a tracking server cannot take the change asked of it
/// because the service is already moving it: the entity, then the ARN the request resolves
/// to in square brackets, then the status that stands in the way.
///
/// Worded like [`domain_not_updatable`], the crate's sentence for the same refusal of the
/// same change to another resource, so this service has ONE way of saying it; kept here
/// beside [`missing_tracking_server_message`] so every wording this resource is refused
/// with lives in its own state slice and cannot drift between the operations that use it.
pub fn tracking_server_not_updatable(arn: &str, status: &str) -> String {
    format!("Tracking Server [{arn}] cannot be updated while it is in {status} status.")
}

impl ComAmazonawsSagemakerSagemakerState {
    /// Whether another MLflow tracking server fits, i.e. the store is below
    /// [`MLFLOW_TRACKING_SERVER_QUOTA`]. A second inherent `impl` block, beside this
    /// slice's own types rather than in the one above.
    pub fn mlflow_tracking_servers_below_quota(&self) -> bool {
        self.mlflow_tracking_servers.len() < MLFLOW_TRACKING_SERVER_QUOTA
    }
}
