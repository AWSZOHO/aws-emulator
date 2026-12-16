// SPDX-License-Identifier: CC0-1.0

//! The SOURCE SERVER POST-MIGRATION CUSTOM ACTION concern of this service's state: the
//! actions `PutSourceServerAction` writes and `ListSourceServerActions` reports.
//!
//! An action belongs to the SOURCE SERVER it runs on — the operations address it by
//! `sourceServerID` and `actionID` and by nothing else — so the actions are held on that
//! server's own record rather than in a second map keyed the same way, exactly as the
//! launch configuration defaults are. Within one server the `actionID` identifies the
//! action, so a write under an id the server already holds replaces that record rather
//! than adding a second one under the same id. A record holds exactly what the write
//! supplied, so a read reports what was stored and computes nothing per read.

use super::*;
use crate::ops::types::{
    PutSourceServerActionOutput, SsmExternalParameter, SsmParameterStoreParameter,
};

/// The most post-migration custom actions ONE source server holds at a time.
///
/// The emulator's own bound on a caller-driven growth site, not a claim about any AWS
/// quota: the same reasoning as [`APPLICATION_QUOTA`]. `PutSourceServerAction` refuses
/// past it with the modelled `ValidationException`
/// ([`source_server_action_quota_exceeded`]) rather than growing the store, and a write
/// under an `actionID` the server already holds is a replacement, so it is never refused
/// by the bound.
pub const SOURCE_SERVER_ACTION_QUOTA: usize = 1_000;

/// One stored post-migration custom action of a source server: everything the model's
/// `SourceServerActionDocument` structure reports.
///
/// Every member a write may omit is stored as the absence it arrived as, so a read
/// reports the action exactly as it was written rather than inventing a value for a
/// member the caller never named.
#[derive(Debug, Clone, Default)]
pub struct SourceServerActionRecord {
    /// The action's id within its source server: the key a later write replaces the
    /// record under and a later read selects it by.
    pub action_id: String,
    pub action_name: String,
    pub document_identifier: String,
    /// The model's `OrderType` (range 1001..10000): the position the action runs in. The
    /// range is a modelled constraint, refused at the request boundary ahead of this
    /// store.
    pub order: i32,
    pub document_version: Option<String>,
    pub active: Option<bool>,
    pub timeout_seconds: Option<i32>,
    pub must_succeed_for_cutover: Option<bool>,
    /// The document's parameters as the write supplied them — absent when it named the
    /// member not at all. Stored sorted, so what a read reports is in one stable order.
    pub parameters: Option<BTreeMap<String, Vec<SsmParameterStoreParameter>>>,
    /// The document's external parameters, likewise.
    pub external_parameters: Option<BTreeMap<String, SsmExternalParameter>>,
    pub description: Option<String>,
    /// One of the model's `ActionCategory` values, or absent when no write named one.
    pub category: Option<String>,
}

impl SourceServerActionRecord {
    /// The `parameters` member: the stored entries, or absent when the write named none.
    pub fn parameters_shape(
        &self,
    ) -> Option<std::collections::HashMap<String, Vec<SsmParameterStoreParameter>>> {
        self.parameters.as_ref().map(|stored| {
            stored
                .iter()
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect()
        })
    }

    /// The `externalParameters` member, likewise.
    pub fn external_parameters_shape(
        &self,
    ) -> Option<std::collections::HashMap<String, SsmExternalParameter>> {
        self.external_parameters.as_ref().map(|stored| {
            stored
                .iter()
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect()
        })
    }

    /// This action as the model's `SourceServerActionDocument` structure — the shape
    /// `PutSourceServerAction` answers with and `ListSourceServerActions` lists.
    pub fn to_shape(&self) -> PutSourceServerActionOutput {
        PutSourceServerActionOutput {
            action_id: Some(self.action_id.clone()),
            action_name: Some(self.action_name.clone()),
            document_identifier: Some(self.document_identifier.clone()),
            order: Some(self.order),
            document_version: self.document_version.clone(),
            active: self.active,
            timeout_seconds: self.timeout_seconds,
            must_succeed_for_cutover: self.must_succeed_for_cutover,
            parameters: self.parameters_shape(),
            external_parameters: self.external_parameters_shape(),
            description: self.description.clone(),
            category: self.category.clone(),
        }
    }
}

/// What a write of a post-migration custom action did, as the store answers it: the
/// record it now holds, or the one condition that kept it from holding one.
///
/// The lookup of the source server and the write happen under ONE borrow of the store
/// (see [`ComAmazonawsMgnApplicationmigrationserviceState::put_source_server_action`]),
/// so a caller never reports a success for a record the store does not hold.
#[derive(Debug, Clone)]
pub enum SourceServerActionWrite {
    /// Written: the record the store now holds under that `actionID`. Boxed, so the one
    /// variant that carries a record does not set the size of every answer.
    Stored(Box<SourceServerActionRecord>),
    /// Refused: the source server already holds [`SOURCE_SERVER_ACTION_QUOTA`] other
    /// actions, so no further one can be added to it.
    SourceServerFull,
    /// Refused: the `sourceServerID` names no source server of this account.
    NoSuchSourceServer,
}

impl ComAmazonawsMgnApplicationmigrationserviceState {
    /// Every post-migration custom action of the source server `source_server_id` names
    /// within `account_id`, or `None` when the id names no source server of this account
    /// — the refusal a read of them owes.
    ///
    /// The actions come back in the order they run: ascending `order`, and for two
    /// actions sharing one position by `actionID`, so the sequence a reader sees is
    /// stable across reads and a page token anchored on an `actionID` resumes where the
    /// previous page stopped. A READ, so it stores nothing of its own.
    pub fn source_server_actions_of(
        &self,
        account_id: &str,
        source_server_id: &str,
    ) -> Option<Vec<&SourceServerActionRecord>> {
        let server = self.source_server_of(account_id, source_server_id)?;
        let mut actions: Vec<&SourceServerActionRecord> =
            server.post_migration_actions.values().collect();
        actions.sort_by(|left, right| {
            (left.order, left.action_id.as_str()).cmp(&(right.order, right.action_id.as_str()))
        });
        Some(actions)
    }

    /// Write one post-migration custom action onto the source server `source_server_id`
    /// names within `account_id`, answering what the store now holds for it.
    ///
    /// The server lookup, the bound and the write happen in this ONE method, so what the
    /// write left is what every later reader of the same store reports, and the count of
    /// actions on one server cannot be grown past [`SOURCE_SERVER_ACTION_QUOTA`] by two
    /// writes that both passed the check. A write under an `actionID` the server already
    /// holds REPLACES that record whole: within one source server the id identifies the
    /// action, so the action a caller asked for is the one the store now holds.
    pub fn put_source_server_action(
        &mut self,
        account_id: &str,
        source_server_id: &str,
        action: SourceServerActionRecord,
    ) -> SourceServerActionWrite {
        let Some(server) = self.source_server_of_mut(account_id, source_server_id) else {
            return SourceServerActionWrite::NoSuchSourceServer;
        };
        let replacing = server.post_migration_actions.contains_key(&action.action_id);
        if !replacing && server.post_migration_actions.len() >= SOURCE_SERVER_ACTION_QUOTA {
            return SourceServerActionWrite::SourceServerFull;
        }
        server
            .post_migration_actions
            .insert(action.action_id.clone(), action.clone());
        SourceServerActionWrite::Stored(Box::new(action))
    }
}

/// What a removal of a post-migration custom action did, as the store answers it.
///
/// The lookup of the source server and the removal happen under ONE borrow of the store
/// (see
/// [`ComAmazonawsMgnApplicationmigrationserviceState::remove_source_server_action`]), so
/// a caller reports a removal only for a record the store no longer holds.
#[derive(Debug, Clone)]
pub enum SourceServerActionRemoval {
    /// The server held an action under that `actionID` and holds it no longer: the record
    /// that was dropped. Boxed, so the one variant that carries a record does not set the
    /// size of every answer.
    Removed(Box<SourceServerActionRecord>),
    /// The server is this account's, and held no action under that `actionID` — so there
    /// was nothing to drop and the store is unchanged.
    NotHeld,
    /// The `sourceServerID` names no source server of this account.
    NoSuchSourceServer,
}

impl ComAmazonawsMgnApplicationmigrationserviceState {
    /// Drop the post-migration custom action `action_id` names from the source server
    /// `source_server_id` names within `account_id`, answering what the removal did.
    ///
    /// The server lookup and the removal happen in this ONE method, under one borrow, so
    /// what the removal left is what every later reader of the same store reports. A
    /// source server of ANOTHER account resolves to nothing here, exactly as it does on a
    /// write: an id that is not this account's is not this account's to change.
    pub fn remove_source_server_action(
        &mut self,
        account_id: &str,
        source_server_id: &str,
        action_id: &str,
    ) -> SourceServerActionRemoval {
        let Some(server) = self.source_server_of_mut(account_id, source_server_id) else {
            return SourceServerActionRemoval::NoSuchSourceServer;
        };
        match server.post_migration_actions.remove(action_id) {
            Some(removed) => SourceServerActionRemoval::Removed(Box::new(removed)),
            None => SourceServerActionRemoval::NotHeld,
        }
    }
}

/// The modelled refusal for a write that would leave one source server holding more than
/// [`SOURCE_SERVER_ACTION_QUOTA`] post-migration custom actions.
///
/// The emulator's own bound rather than a value the caller submitted, so no field is at
/// fault and the classified reason is [`VALIDATION_OTHER`] — the same wording
/// [`account_quota_exceeded`] gives the other bound of this store.
pub fn source_server_action_quota_exceeded() -> ValidationException {
    ValidationException {
        message: Some(format!(
            "This emulator holds at most {SOURCE_SERVER_ACTION_QUOTA} post migration \
             custom actions per source server."
        )),
        code: None,
        reason: Some(VALIDATION_OTHER.to_string()),
        field_list: None,
    }
}
