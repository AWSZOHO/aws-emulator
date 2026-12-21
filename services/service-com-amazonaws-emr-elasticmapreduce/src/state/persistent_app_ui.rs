// SPDX-License-Identifier: CC0-1.0

//! The persistent application user interface a `CreatePersistentAppUI` minted: the record
//! this service holds it as, and the clock that attaches it to its target resource.
//!
//! One concern of this service's state, beside [`super::on_cluster_app_ui`] — the interfaces
//! a LIVE cluster publishes from its own primary node. A persistent interface is the other
//! kind: it is published off the cluster, so the record here outlives the cluster whose
//! application history it serves and is never dropped with it. Every read of such a UI
//! (`DescribePersistentAppUI`, `GetPersistentAppUIPresignedURL`) is a projection of this
//! record.

use super::*;

/// How long after `CreatePersistentAppUI` the attach of the minted user interface to its
/// target resource comes due, after which the interface serves and a presigned URL for it
/// is ready.
///
/// CHOSEN, not documented: the real service takes as long as publishing the target's
/// application history takes. It is one span of the length this emulator gives a move a
/// client WAITS for ([`super::CLUSTER_PHASE_SPAN`]) rather than the much shorter one it
/// gives a move between two states a client only passes through
/// ([`super::TRANSITION_SPAN`]): a client that creates an interface reads it back and only
/// then starts polling for the move, so the starting status has to still be there on that
/// first read — one network round trip later — or the move it is waiting for has already
/// happened and there is nothing left for it to observe. Stored as a due instant — nothing
/// sleeps.
pub const PERSISTENT_APP_UI_ATTACH_SPAN: Duration = CLUSTER_PHASE_SPAN;

/// The widest value an id of any class Amazon EMR MINTS is drawn from, in Unicode characters.
///
/// RECORDED, and narrower than the `@length` maximum the members carrying such an id declare:
/// this plane reads the `PersistentAppUIId` a read names as the cluster-prefixed id it derives
/// from ([`persistent_app_ui_id_as_the_id_it_derives_from`]) and so holds it to the width that
/// form has — a read carrying an id of 130 characters reaches the lookup and is answered for
/// the user interface, while 131 and every wider value is refused as an id that is not valid.
/// The cluster an interface is CREATED for is named by the id inside its target ARN, drawn from
/// that same form, so it is held to the same width ([`is_ui_target_cluster_id`]) — and so is
/// every other identifier member of this service's inputs
/// ([`crate::service::identifier_class`]), which reads this one statement of the width.
pub const LONGEST_MINTED_ID: usize = 130;

/// Whether `cluster_id` is a cluster id this plane can attach a user interface to: it is drawn
/// from the characters every minted id is ([`is_minted_id_shaped`]) and is no wider than the
/// widest id Amazon EMR mints ([`LONGEST_MINTED_ID`]).
///
/// A value outside that class names no cluster this service could ever have minted an id for,
/// so an ARN carrying one names no resource at all — which is why the refusal is about the
/// ARN rather than about the cluster it would have named.
pub fn is_ui_target_cluster_id(cluster_id: &str) -> bool {
    is_minted_id_shaped(cluster_id) && cluster_id.chars().count() <= LONGEST_MINTED_ID
}

/// How the persistent application-UI plane refuses a value outside the value set one of its
/// enum-valued members declares: the MEMBER alone, named as the model spells it, and that it
/// is not valid.
///
/// Recorded behavior for the text, on the profiler a persistent interface is created for and
/// on the interface type a presigned-URL read opens
/// ([`PRESIGNED_URL_NO_SUCH_UI_MESSAGE`] is this template for that member): the sentence is
/// fixed text naming the member, with neither the rejected value nor the admissible set in it,
/// so one template serves every member of the plane.
pub fn member_not_valid_message(member: &str) -> String {
    format!("{member} is not valid.")
}

/// One persistent application user interface, as this service holds it.
///
/// The wire `PersistentAppUI` is a PROJECTION of this record
/// ([`PersistentAppUIRecord::to_wire`]) and so is every answer
/// `GetPersistentAppUIPresignedURL` gives, so two reads of one UI report the same
/// thing and a read reports what the create stored.
#[derive(Debug, Clone)]
pub struct PersistentAppUIRecord {
    pub id: String,
    /// "The unique Amazon Resource Name (ARN) of the target resource."
    /// (`CreatePersistentAppUI$TargetResourceArn` doc.)
    pub target_resource_arn: String,
    /// The EMR on EC2 cluster the target ARN names, when it names one.
    pub cluster_id: Option<String>,
    /// Whether that cluster is runtime role enabled, as
    /// [`ComAmazonawsEmrElasticmapreduceState::is_runtime_role_enabled_cluster`]
    /// computed it when the UI was created.
    pub runtime_role_enabled_cluster: bool,
    /// "The type list for the persistent application user interface object."
    /// (`PersistentAppUI$PersistentAppUITypeList` doc.)
    pub ui_types: Vec<String>,
    /// The Region the creating request was addressed to, which the UI's URL sits in.
    pub region: String,
    /// A [`persistent_app_ui_status`] value.
    pub status: String,
    pub author_id: String,
    pub creation_time: SystemTime,
    pub last_modified_time: SystemTime,
    pub last_state_change_reason: Option<String>,
    pub tags: Vec<Tag>,
    /// When the clock makes the move out of `STARTING` due, cleared once it is applied.
    pub attached_due_at: Option<SystemTime>,
}

impl PersistentAppUIRecord {
    /// Apply the transition the clock has already made due: once `now` has reached the
    /// stored due instant the UI is attached to its target resource, and the instant it
    /// became due is what it reports as last modified — so the answer does not depend
    /// on when it was read.
    pub fn advance_to(&mut self, now: SystemTime) {
        let Some(due) = self.attached_due_at else {
            return;
        };
        if now < due {
            return;
        }
        self.attached_due_at = None;
        self.status = persistent_app_ui_status::ATTACHED.to_string();
        self.last_modified_time = due;
        self.last_state_change_reason = Some(format!(
            "The persistent application user interface is attached to {}.",
            self.target_resource_arn
        ));
    }

    /// Whether this UI is attached to its target resource, which is what makes a
    /// presigned URL for it ready.
    pub fn is_attached(&self) -> bool {
        self.status == persistent_app_ui_status::ATTACHED
    }

    /// Whether this UI publishes the `PersistentAppUIType` `ui_type`.
    pub fn serves(&self, ui_type: &str) -> bool {
        self.ui_types.iter().any(|served| served == ui_type)
    }

    /// The wire `PersistentAppUI` for this record — what `DescribePersistentAppUI`
    /// answers with.
    pub fn to_wire(&self) -> PersistentAppUI {
        PersistentAppUI {
            persistent_app_ui_id: Some(self.id.clone()),
            persistent_app_ui_type_list: optional_list(&self.ui_types),
            persistent_app_ui_status: Some(self.status.clone()),
            author_id: Some(self.author_id.clone()),
            creation_time: Some(timestamp(self.creation_time)),
            last_modified_time: Some(timestamp(self.last_modified_time)),
            last_state_change_reason: self.last_state_change_reason.clone(),
            tags: optional_list(&self.tags),
        }
    }

    /// The URL of this UI's `ui_type` user interface, for the application
    /// `application_id` when the caller named one, carrying the session token
    /// `session_token` the answering call minted for it.
    ///
    /// Everything but the token is derived from the UI itself — its own id, with the UI
    /// type as the path — so two calls for one UI address the same interface. The URL is
    /// PRESIGNED by the one builder below, which signs it against this emulator for a
    /// bounded validity; the TOKEN is minted per call rather than stored, so no two calls
    /// hand back the same credential and a URL that has been shared or cached cannot
    /// outlive the token in it. `None` when the request cannot be signed.
    pub fn presigned_url(
        &self,
        ctx: &smithy_server_runtime::OperationContext<'_>,
        ui_type: &str,
        application_id: Option<&str>,
        session_token: &str,
    ) -> Option<String> {
        // "The application ID associated with the presigned URL."
        // (`GetPersistentAppUIPresignedURL$ApplicationId` doc): it selects WHICH
        // application's interface the URL opens, so it is part of the path — which is
        // the composition [`app_ui_presigned_url`] makes for every application-UI
        // address this service answers, on-cluster interfaces included.
        app_ui_presigned_url(ctx, &self.id, ui_type, application_id, session_token)
    }
}
