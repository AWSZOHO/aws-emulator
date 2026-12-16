// SPDX-License-Identifier: CC0-1.0

//! The WAVE concern of this service's state: the waves `CreateWave` mints and
//! `ListWaves` reports, and the refusals those operations word.
//!
//! A wave groups the applications a migration moves together. The applications
//! themselves record which wave they belong to (`Application::wave_id`), so the
//! `totalApplications` a wave reports is COUNTED from them rather than kept as a second
//! counter that could disagree with the records.

use super::*;

/// The most waves this store holds at a time — per account AND in total.
///
/// The emulator's own bound on a caller-driven growth site, not a claim about any AWS
/// quota: the same reasoning as [`APPLICATION_QUOTA`]. `CreateWave` checks
/// [`ComAmazonawsMgnApplicationmigrationserviceState::wave_store_is_full`] before it
/// mints anything and refuses past it with the modelled `ServiceQuotaExceededException`,
/// so the record count cannot be grown past the bound by varying the request's
/// `accountID`.
pub const WAVE_QUOTA: usize = 1_000;

/// The `waveID` prefix the model's `^wave-[0-9a-zA-Z]{17}$` pattern requires.
const WAVE_ID_PREFIX: &str = "wave-";

/// How many `[0-9a-zA-Z]` characters follow the prefix of a `WaveID`
/// (model pattern `^wave-[0-9a-zA-Z]{17}$`, length 22..22).
const WAVE_ID_BODY_LEN: usize = 17;

/// The `resourceType` a wave refusal names: the modelled resource shape
/// `com.amazonaws.mgn#WaveResource` without the `Resource` suffix, as the API spells the
/// kind.
const WAVE_RESOURCE_TYPE: &str = "Wave";

/// One stored wave: everything `CreateWave` and `ListWaves` report, so a read never
/// computes a value a write did not store — except `totalApplications`, which is counted
/// from the applications assigned to the wave (see
/// [`ComAmazonawsMgnApplicationmigrationserviceState::wave_shape`]).
#[derive(Debug, Clone, Default)]
pub struct Wave {
    pub wave_id: String,
    pub arn: String,
    pub name: String,
    pub description: Option<String>,
    /// The archival status the service has RECORDED for this wave: `Some(true)` once an
    /// archive recorded one, `Some(false)` once an unarchive did, and `None` while
    /// nothing has — the state a create leaves it in, because creating a wave records no
    /// archival status.
    ///
    /// Read it as a status through [`Wave::is_archived`]: a wave nothing has archived is
    /// not archived. The same record the application half of this state keeps, for the
    /// same reason (see [`Application::archival_status`]).
    pub archival_status: Option<bool>,
    /// The stored half of the wave's `WaveAggregatedStatus`. The three members this
    /// carries are the same ones an application's aggregated status stores, and the
    /// model's `WaveHealthStatus` / `WaveProgressStatus` declare the same values as their
    /// application counterparts, so the record is shared rather than duplicated.
    pub aggregated_status: AggregatedStatus,
    /// When the first source server of the wave started replicating, as the model's
    /// `replicationStartedDateTime` reports it; absent until something starts
    /// replication for one of the wave's source servers.
    pub replication_started_date_time: Option<String>,
    pub creation_date_time: String,
    pub last_modified_date_time: String,
    pub tags: BTreeMap<String, String>,
    /// The account the wave lives in (the request's `accountID`, or the emulator's own
    /// account when the request names none).
    pub account_id: String,
}

impl Wave {
    /// Whether this wave IS archived: the recorded archival status, and not archived
    /// while nothing has recorded one.
    #[must_use]
    pub fn is_archived(&self) -> bool {
        self.archival_status.unwrap_or(false)
    }

    /// The `tags` member: the wave's tag container — see [`tags_map_shape`].
    pub fn tags_shape(&self) -> Option<std::collections::HashMap<String, String>> {
        tags_map_shape(&self.tags)
    }

    /// This wave as the model's `Wave` structure — the output shape `CreateWave` returns
    /// and `ListWaves` lists.
    ///
    /// `total_applications` is passed in because it is not this record's to know: the
    /// assignment lives on the applications, so the store counts them (see
    /// [`ComAmazonawsMgnApplicationmigrationserviceState::wave_shape`]).
    pub fn to_shape(&self, total_applications: usize) -> CreateWaveOutput {
        CreateWaveOutput {
            wave_id: Some(self.wave_id.clone()),
            arn: Some(self.arn.clone()),
            name: Some(self.name.clone()),
            description: self.description.clone(),
            is_archived: Some(self.is_archived()),
            wave_aggregated_status: Some(WaveAggregatedStatus {
                last_update_date_time: Some(self.aggregated_status.last_update_date_time.clone()),
                replication_started_date_time: self.replication_started_date_time.clone(),
                health_status: self.aggregated_status.health_status_shape(),
                progress_status: self.aggregated_status.progress_status.clone(),
                total_applications: total_applications as i64,
            }),
            creation_date_time: Some(self.creation_date_time.clone()),
            last_modified_date_time: Some(self.last_modified_date_time.clone()),
            tags: self.tags_shape(),
        }
    }

    /// This wave as the answer to the call that CREATED it.
    ///
    /// The record as the create wrote it, which is [`Wave::to_shape`] except for
    /// `isArchived`: a create records no archival status, and the member is a modelled
    /// `Boolean` with no default, so the create's answer carries no archival status at
    /// all rather than reporting one it did not record. Every READ of the wave reports
    /// its status, which is not archived until an archive records otherwise — the same
    /// rule the application half of this state keeps.
    pub fn to_created_shape(&self, total_applications: usize) -> CreateWaveOutput {
        CreateWaveOutput {
            is_archived: self.archival_status,
            ..self.to_shape(total_applications)
        }
    }
}

impl ComAmazonawsMgnApplicationmigrationserviceState {
    /// Every wave of `account_id`, in creation order.
    pub fn waves_of(&self, account_id: &str) -> Vec<&Wave> {
        self.wave_order
            .iter()
            .filter_map(|id| self.waves.get(id))
            .filter(|wave| wave.account_id == account_id)
            .collect()
    }

    /// The wave `wave_id` names within `account_id`, or `None` — a wave of another
    /// account is not visible to this one.
    pub fn wave_of(&self, account_id: &str, wave_id: &str) -> Option<&Wave> {
        self.waves
            .get(wave_id)
            .filter(|wave| wave.account_id == account_id)
    }

    /// The wave of `account_id` carrying `name`, or `None`.
    ///
    /// Within one account a wave name identifies the wave a caller asked for, so this is
    /// the ONE reading of that identity: `CreateWave` refuses a create under a name it
    /// finds here, and `UpdateWave` refuses a rename onto one.
    pub fn wave_named(&self, account_id: &str, name: &str) -> Option<&Wave> {
        self.waves_of(account_id)
            .into_iter()
            .find(|wave| wave.name == name)
    }

    /// [`Self::wave_of`], for a write: the record of this account, so what a write stores
    /// is what every later reader of the same store reports. A wave of another account
    /// stays invisible here too.
    pub fn wave_of_mut(&mut self, account_id: &str, wave_id: &str) -> Option<&mut Wave> {
        self.waves
            .get_mut(wave_id)
            .filter(|wave| wave.account_id == account_id)
    }

    /// How many of the account's applications are assigned to the wave `wave_id`: the
    /// `totalApplications` its aggregated status reports.
    pub fn applications_in_wave(&self, account_id: &str, wave_id: &str) -> usize {
        self.applications_assigned_to_wave(account_id, wave_id).count()
    }

    /// How many of the account's applications assigned to the wave `wave_id` are ACTIVE —
    /// not archived.
    ///
    /// An archived application is out of the migration plan, so it is no longer part of
    /// what the wave is still doing; the applications counted here are the ones that are.
    pub fn active_applications_in_wave(&self, account_id: &str, wave_id: &str) -> usize {
        self.applications_assigned_to_wave(account_id, wave_id)
            .filter(|app| !app.is_archived())
            .count()
    }

    /// Every application of `account_id` whose one wave is `wave_id` — the ONE reading of
    /// what "the wave's applications" means, which both counts above are taken from.
    fn applications_assigned_to_wave<'state>(
        &'state self,
        account_id: &'state str,
        wave_id: &'state str,
    ) -> impl Iterator<Item = &'state Application> {
        self.applications.values().filter(move |app| {
            app.account_id == account_id && app.wave_id.as_deref().is_some_and(|id| id == wave_id)
        })
    }

    /// Record `archived` as the archival status of one of `account_id`'s waves, answering
    /// its record as the model's `Wave` shape.
    ///
    /// Archival is a single-valued property of the wave record, so this is the ONE place it
    /// moves: a wave whose status already is what the call asks for is not touched at all,
    /// so neither its status nor its `lastModifiedDateTime` moves, and a record whose status
    /// this changed carries `at` as the instant it was last modified. `None` (nothing
    /// written) when the id names no wave of this account.
    pub fn set_wave_archived(
        &mut self,
        account_id: &str,
        wave_id: &str,
        archived: bool,
        at: &str,
    ) -> Option<CreateWaveOutput> {
        let wave = self.wave_of_mut(account_id, wave_id)?;
        if wave.is_archived() != archived {
            wave.archival_status = Some(archived);
            wave.last_modified_date_time = at.to_string();
        }
        // Re-read through the shared renderer, so the record this answers carries the
        // `totalApplications` every other reader of the wave reports.
        let wave = self.wave_of(account_id, wave_id)?;
        Some(self.wave_shape(wave))
    }

    /// Apply the members a wave UPDATE carries to one of `account_id`'s waves, answering
    /// its record as the model's `Wave` shape and WHETHER a member was applied.
    ///
    /// The ONE place a wave's caller-supplied members move, so what a read of the store
    /// reports is what the update wrote, and so the one decision "did this write
    /// anything" is made once: an absent member leaves the stored value alone rather than
    /// clearing it, and a request carrying none leaves the record — its
    /// `lastModifiedDateTime` included — exactly as it was, while a record this applied a
    /// member to carries `at` as the instant it was last modified. `None` (nothing
    /// written) when the id names no wave of this account.
    pub fn update_wave_members(
        &mut self,
        account_id: &str,
        wave_id: &str,
        name: Option<&str>,
        description: Option<&str>,
        at: &str,
    ) -> Option<(CreateWaveOutput, bool)> {
        let wave = self.wave_of_mut(account_id, wave_id)?;
        let mut modified = false;
        if let Some(name) = name {
            wave.name = name.to_string();
            modified = true;
        }
        if let Some(description) = description {
            wave.description = Some(description.to_string());
            modified = true;
        }
        if modified {
            wave.last_modified_date_time = at.to_string();
        }
        // Re-read through the shared renderer, so the record this answers carries the
        // `totalApplications` every other reader of the wave reports. The re-read cannot
        // fail: it is the record the write above resolved, under the same borrow of the
        // store, so nothing can have removed it in between.
        let wave = self.wave_of(account_id, wave_id)?;
        Some((self.wave_shape(wave), modified))
    }

    /// `wave` as the model's `Wave` structure, with `totalApplications` counted from the
    /// applications assigned to it — the ONE place a wave is rendered for the wire, so
    /// every operation that reports one reports the same members.
    pub fn wave_shape(&self, wave: &Wave) -> CreateWaveOutput {
        wave.to_shape(self.applications_in_wave(&wave.account_id, &wave.wave_id))
    }

    /// `wave` as the answer to the call that CREATED it — [`Self::wave_shape`] for the
    /// one answer that reports the record as the create wrote it, archival status
    /// included (see [`Wave::to_created_shape`]).
    pub fn wave_created_shape(&self, wave: &Wave) -> CreateWaveOutput {
        wave.to_created_shape(self.applications_in_wave(&wave.account_id, &wave.wave_id))
    }

    /// A fresh `waveID` no stored wave holds.
    pub fn mint_wave_id(&self) -> String {
        loop {
            let candidate = mint_id(WAVE_ID_PREFIX, WAVE_ID_BODY_LEN);
            if !self.waves.contains_key(&candidate) {
                return candidate;
            }
        }
    }

    /// Whether the wave store is full: either the account already holds [`WAVE_QUOTA`]
    /// waves, or the whole store does. Checked before a create mints anything, so
    /// neither the per-account count nor the total can be grown past the bound by
    /// varying the request's `accountID`.
    pub fn wave_store_is_full(&self, account_id: &str) -> bool {
        self.waves.len() >= WAVE_QUOTA || self.waves_of(account_id).len() >= WAVE_QUOTA
    }

    /// Store a newly created wave, remembering its place in creation order.
    ///
    /// Answers whether it was stored, exactly as [`Self::insert_application`] does: a
    /// store already at [`WAVE_QUOTA`] refuses rather than growing past the bound, and
    /// re-storing an id the map already holds keeps its place in the creation order
    /// rather than duplicating it.
    pub fn insert_wave(&mut self, wave: Wave) -> bool {
        let known = self.waves.contains_key(&wave.wave_id);
        if !known && self.waves.len() >= WAVE_QUOTA {
            return false;
        }
        if !known {
            self.wave_order.push(wave.wave_id.clone());
        }
        self.waves.insert(wave.wave_id.clone(), wave);
        true
    }

    /// Drop one of `account_id`'s waves from the store and from the creation order,
    /// answering the removed record.
    ///
    /// The account key is REQUIRED, exactly as it is on every accessor above and on
    /// [`ComAmazonawsMgnApplicationmigrationserviceState::remove_application`]: the
    /// `waves` map is keyed by id alone, so a removal that took only the
    /// request-controlled `waveID` could destroy another account's record. `None`
    /// (nothing removed) when the id names no wave of this account.
    ///
    /// Membership is the application record's one wave, so this clears it from every
    /// application assigned to the removed wave: no stored record may name a wave the
    /// store no longer holds. An application whose membership this cleared records `at`
    /// as the instant it was last modified, exactly as a disassociation does.
    pub fn remove_wave(&mut self, account_id: &str, wave_id: &str, at: &str) -> Option<Wave> {
        self.wave_of(account_id, wave_id)?;
        let members: Vec<String> = self
            .applications_assigned_to_wave(account_id, wave_id)
            .map(|application| application.application_id.clone())
            .collect();
        self.set_wave_membership(&members, None, at);
        self.wave_order.retain(|id| id != wave_id);
        self.waves.remove(wave_id)
    }

    /// Record every application the request names as belonging to the wave, answering how
    /// many memberships that CHANGED.
    ///
    /// Membership is the application record's one wave (see [`Application::wave_id`]), and
    /// an application belongs to ONE wave: one already in ANOTHER wave conflicts with the
    /// request ([`application_already_in_another_wave`]) rather than moving, and one
    /// already in THIS wave is left exactly as it is — which is what makes a repeat of the
    /// same request change nothing. `at` is the instant a membership that did change
    /// records as the application's `lastModifiedDateTime`.
    pub fn associate_applications_with_wave(
        &mut self,
        account_id: &str,
        wave_id: &str,
        application_ids: &[String],
        at: &str,
    ) -> Result<usize, WaveMembershipRefusal> {
        let targets = self.membership_targets(
            account_id,
            wave_id,
            application_ids,
            WaveMembershipChange::Join,
        )?;
        Ok(self.set_wave_membership(&targets, Some(wave_id), at))
    }

    /// Take every application the request names out of the wave, answering how many
    /// memberships that CHANGED.
    ///
    /// Only an application this wave actually holds can leave it: one in ANOTHER wave, and
    /// one in no wave at all, is not a membership there is anything to clear, so the
    /// request conflicts with the application's current state
    /// ([`application_not_in_wave`]) instead of answering a success for a membership that
    /// never existed.
    pub fn disassociate_applications_from_wave(
        &mut self,
        account_id: &str,
        wave_id: &str,
        application_ids: &[String],
        at: &str,
    ) -> Result<usize, WaveMembershipRefusal> {
        let targets = self.membership_targets(
            account_id,
            wave_id,
            application_ids,
            WaveMembershipChange::Leave,
        )?;
        Ok(self.set_wave_membership(&targets, None, at))
    }

    /// The applications a membership change may touch: every one the request named,
    /// resolved in `account_id` and deduplicated, with the wave resolved first.
    ///
    /// Nothing is written from here, so a request naming one id the account holds no
    /// record of is refused with NOTHING changed rather than half applied. The three
    /// questions are asked in passes over the WHOLE list, so what a request is told about
    /// does not depend on which id came first: every id must name a record this account
    /// holds (`ResourceNotFoundException`), then no record it names may be ARCHIVED — an
    /// archived record is not modifiable, the same rule `UpdateApplication` refuses an
    /// edit to an archived application by — and then each application must already be in
    /// the membership the change needs, as [`WaveMembershipChange::refusal_for`] states it
    /// for each direction.
    fn membership_targets(
        &self,
        account_id: &str,
        wave_id: &str,
        application_ids: &[String],
        change: WaveMembershipChange,
    ) -> Result<Vec<String>, WaveMembershipRefusal> {
        let wave = self
            .wave_of(account_id, wave_id)
            .ok_or_else(|| WaveMembershipRefusal::NotFound(wave_not_found(wave_id)))?;
        if wave.is_archived() {
            return Err(WaveMembershipRefusal::Conflict(wave_archived(wave_id)));
        }
        let mut targets: Vec<String> = Vec::with_capacity(application_ids.len());
        let mut named: Vec<&Application> = Vec::with_capacity(application_ids.len());
        for application_id in application_ids {
            let application = self
                .application_of(account_id, application_id)
                .ok_or_else(|| {
                    WaveMembershipRefusal::NotFound(application_not_found(application_id))
                })?;
            // The same id twice in one list names one application, so it is placed once.
            if !targets.iter().any(|known| known == application_id) {
                targets.push(application_id.clone());
                named.push(application);
            }
        }
        for application in &named {
            if application.is_archived() {
                return Err(WaveMembershipRefusal::Conflict(application_archived(
                    &application.application_id,
                )));
            }
        }
        for application in &named {
            if let Some(conflict) = change.refusal_for(
                wave_id,
                &application.application_id,
                application.wave_id.as_deref(),
            ) {
                return Err(WaveMembershipRefusal::Conflict(conflict));
            }
        }
        Ok(targets)
    }

    /// Put every application in `application_ids` in `wave_id` (or, with `None`, in no
    /// wave), answering how many of them that changed. Each changed application records
    /// `at` as its `lastModifiedDateTime`; an application already where this puts it is
    /// not touched at all, so neither its membership nor its timestamp moves.
    ///
    /// The ids come from [`Self::membership_targets`], which resolved each of them in the
    /// account the request acts on, so this looks them up by id alone.
    fn set_wave_membership(
        &mut self,
        application_ids: &[String],
        wave_id: Option<&str>,
        at: &str,
    ) -> usize {
        let mut changed = 0usize;
        for application_id in application_ids {
            let Some(application) = self.applications.get_mut(application_id) else {
                continue;
            };
            if application.wave_id.as_deref() == wave_id {
                continue;
            }
            application.wave_id = wave_id.map(str::to_string);
            application.last_modified_date_time = at.to_string();
            changed += 1;
        }
        changed
    }
}

/// Which direction a membership change asks for, and therefore which membership the
/// application must already be in for the request to be servable.
///
/// An application belongs to ONE wave, so each direction has exactly one state it
/// conflicts with: joining conflicts with a membership of ANOTHER wave, and leaving
/// conflicts with anything other than a membership of the wave the request names. The two
/// operations share one resolution pass ([
/// `ComAmazonawsMgnApplicationmigrationserviceState::membership_targets`]), so the
/// direction is what the pass is given rather than a second pass per operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaveMembershipChange {
    /// `AssociateApplications`: the application is to belong to the wave named.
    Join,
    /// `DisassociateApplications`: the application is to stop belonging to it.
    Leave,
}

impl WaveMembershipChange {
    /// The modelled conflict for asking this change of an application whose wave is
    /// `held`, or `None` when the change is servable (including when it has nothing left
    /// to do, which is what makes a repeat of the request change nothing).
    fn refusal_for(
        self,
        wave_id: &str,
        application_id: &str,
        held: Option<&str>,
    ) -> Option<ConflictException> {
        match self {
            // Already in this wave: nothing to do, which is a success. In another wave:
            // the single-wave-per-application invariant is what the request breaks.
            Self::Join if held.is_some_and(|held| held != wave_id) => {
                Some(application_already_in_another_wave(application_id))
            }
            Self::Leave if held != Some(wave_id) => {
                Some(application_not_in_wave(application_id, wave_id))
            }
            _ => None,
        }
    }
}

/// The sentence Application Migration Service words an association that would put an
/// application in a second wave with: WHOLLY fixed text, carrying no part of the request —
/// the application it is about is named by the `errors` entry beside it.
const APPLICATION_ALREADY_IN_ANOTHER_WAVE_MESSAGE: &str =
    "Application is already associated with another wave.";

/// What the `errors` entry of that refusal states the failure IS: the service's own
/// identifier for the condition, which it reports in place of prose.
const APPLICATION_ALREADY_IN_ANOTHER_WAVE_DETAIL: &str =
    "ErrorMessages.APPLICATION_ALREADY_ASSOCIATED_WITH_WAVE";

/// The modelled refusal for associating an application that already belongs to ANOTHER
/// wave: an application belongs to one wave, so the request conflicts with the membership
/// the application already has.
///
/// The per-resource half of the refusal travels in `errors`, which names the application
/// at fault and its kind; the top-level message is the fixed sentence for the condition.
pub fn application_already_in_another_wave(application_id: &str) -> ConflictException {
    ConflictException {
        message: Some(APPLICATION_ALREADY_IN_ANOTHER_WAVE_MESSAGE.to_string()),
        code: None,
        resource_id: None,
        resource_type: None,
        errors: Some(vec![ErrorDetails {
            message: Some(APPLICATION_ALREADY_IN_ANOTHER_WAVE_DETAIL.to_string()),
            // Stated and empty: the detail carries no code of its own.
            code: Some(String::new()),
            resource_id: Some(application_id.to_string()),
            resource_type: Some(APPLICATION_RESOURCE_TYPE.to_string()),
        }]),
    }
}

/// The modelled refusal for disassociating an application the named wave does not hold —
/// one in another wave, or one in no wave at all: there is no membership to clear, so the
/// request conflicts with the application's current state rather than answering a success
/// for a membership that never existed.
///
/// The sentence names both ids the request paired, taken from the request itself, and the
/// refusal carries no `errors`: the condition is about the pair, not about one resource.
pub fn application_not_in_wave(application_id: &str, wave_id: &str) -> ConflictException {
    ConflictException {
        message: Some(format!(
            "Application {application_id} is not associated with wave {wave_id}."
        )),
        code: None,
        resource_id: None,
        resource_type: None,
        errors: None,
    }
}

/// Why a change to a wave's membership was refused: the modelled failure the operation
/// that asked for it answers, already worded.
///
/// The two membership operations model DIFFERENT error sets, so each lifts this into its
/// own error channel; what the refusal IS — which resource was missing, which one the
/// request conflicted with — is decided once, here, for both.
#[derive(Debug)]
pub enum WaveMembershipRefusal {
    /// The wave, or one of the applications, is not a record this account holds:
    /// `ResourceNotFoundException` (HTTP 404).
    NotFound(ResourceNotFoundException),
    /// The request conflicts with the current state of a resource it named:
    /// `ConflictException` (HTTP 409).
    Conflict(ConflictException),
}

/// The ARN of a wave: `arn:aws:mgn:<region>:<account>:wave/<waveID>`.
pub fn wave_arn(region: &str, wave_id: &str) -> String {
    ::engine::emulator_arn(ARN_NAMESPACE, region, &format!("wave/{wave_id}"))
}

/// The modelled refusal for a `name` another of the account's waves already carries:
/// within one account a wave name identifies the wave a caller asked for, so a second
/// one under the same name conflicts with it — the narrowing `CreateApplication` states
/// for an application name, which the model cannot express for either.
pub fn wave_name_in_use(name: &str, wave_id: &str) -> ConflictException {
    ConflictException {
        message: Some(format!("Wave {wave_id} already uses the name {name}.")),
        code: None,
        resource_id: Some(wave_id.to_string()),
        resource_type: Some(WAVE_RESOURCE_TYPE.to_string()),
        errors: None,
    }
}

/// The modelled refusal for a `waveID` the account holds no record of.
pub fn wave_not_found(wave_id: &str) -> ResourceNotFoundException {
    resource_not_found(WAVE_RESOURCE_TYPE, wave_id)
}

/// The modelled refusal for an action on an archived wave: the request conflicts with the
/// resource's current state, exactly as it does for an archived application, and is worded
/// the same way about the wave — the wave it is about is named by the `resourceId` member
/// beside it.
pub fn wave_archived(wave_id: &str) -> ConflictException {
    ConflictException {
        message: Some(ARCHIVED_WAVE_MESSAGE.to_string()),
        code: None,
        resource_id: Some(wave_id.to_string()),
        resource_type: Some(WAVE_RESOURCE_TYPE.to_string()),
        errors: None,
    }
}

/// The sentence [`wave_archived`] carries, as Application Migration Service words a
/// request that asks an archived wave to change.
const ARCHIVED_WAVE_MESSAGE: &str = "Cannot perform actions on an archived wave";

/// The modelled refusal for archiving a wave that still holds an ACTIVE application: the
/// request conflicts with the wave's current state, because a wave is archived only once
/// nothing it holds is still being migrated.
///
/// The fixed text is the whole sentence; its one variable part is the wave the request
/// named, which the sentence quotes and the `resourceId` member beside it repeats.
pub fn wave_has_active_applications(wave_id: &str) -> ConflictException {
    ConflictException {
        message: Some(format!(
            "Cannot archive wave {wave_id}. A wave cannot be archived if it has active \
             applications."
        )),
        code: None,
        resource_id: Some(wave_id.to_string()),
        resource_type: Some(WAVE_RESOURCE_TYPE.to_string()),
        errors: None,
    }
}

/// The modelled refusal for an account already holding [`WAVE_QUOTA`] waves.
pub fn wave_quota_exceeded(account_id: &str) -> ServiceQuotaExceededException {
    ServiceQuotaExceededException {
        message: Some(format!(
            "Account {account_id} already holds the maximum of {WAVE_QUOTA} waves."
        )),
        code: None,
        resource_id: None,
        resource_type: Some(WAVE_RESOURCE_TYPE.to_string()),
        service_code: Some(ARN_NAMESPACE.to_string()),
        quota_code: None,
        quota_value: i32::try_from(WAVE_QUOTA).ok(),
    }
}
