// SPDX-License-Identifier: CC0-1.0

//! WHY a Voice Connector GROUP id resolves to no stored group, and the record the store keeps
//! so it can answer that.
//!
//! A group id in a request's URI label can miss for two reasons, and this service's refusals
//! tell them apart: the account HELD a group under the id until a delete removed it, or it
//! never held one under it at all. The groups that exist are the records in
//! [`ComAmazonawsChimesdkvoiceChimesdktelephonyserviceState::voice_connector_groups`]; what
//! says one once did is the id an accepted delete recorded here. Nothing else reads that
//! record, so a removed group is still absent from every read, listing and reference check —
//! it only decides which sentence a refusal of that id states.

use super::*;

/// The most ids of REMOVED groups one account remembers.
///
/// A ceiling of this emulator's own rather than one AWS states, and well above the
/// [`MAX_VOICE_CONNECTOR_GROUPS`] a store holds at once: an id is recorded once per accepted
/// delete and ids are never minted twice, so without a ceiling a caller looping create and
/// delete would grow this record without a bound while the live map stayed inside its own.
/// Past the ceiling an id gives way, and an id whose entry has gone reports the same miss as
/// an id this account never held a group under ([`VoiceConnectorGroupAbsence::NeverHeld`]).
pub const MAX_DELETED_VOICE_CONNECTOR_GROUP_IDS: usize = 5_000;

/// WHY a group id in a request's URI label resolves to no stored group.
///
/// The two conditions a lookup miss can stand for. The store answers which
/// ([`ComAmazonawsChimesdkvoiceChimesdktelephonyserviceState::voice_connector_group_absence`]),
/// so it is a fact about persisted state and not about the shape of the request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceConnectorGroupAbsence {
    /// No `CreateVoiceConnectorGroup` of this account ever minted a group under the id.
    NeverHeld,
    /// A group existed under the id and an accepted `DeleteVoiceConnectorGroup` removed it.
    Deleted,
}

impl ComAmazonawsChimesdkvoiceChimesdktelephonyserviceState {
    /// Take the group `voice_connector_group_id` names AWAY from that id, and record that the
    /// account held one there.
    ///
    /// The ONE place a group is removed, so the record of the ids this account has held a
    /// group under cannot fall out of step with the groups it holds, and so the ceiling above
    /// cannot be bypassed by a handler inserting into the record itself. Past that ceiling the
    /// LEXICOGRAPHICALLY FIRST id gives way, because that is the order this record is kept in
    /// and an id carries no instant to order by; the id being recorded is always recorded.
    pub fn remove_voice_connector_group(&mut self, voice_connector_group_id: &str) {
        self.voice_connector_groups.remove(voice_connector_group_id);
        while !self
            .deleted_voice_connector_group_ids
            .contains(voice_connector_group_id)
            && self.deleted_voice_connector_group_ids.len()
                >= MAX_DELETED_VOICE_CONNECTOR_GROUP_IDS
        {
            if self.deleted_voice_connector_group_ids.pop_first().is_none() {
                break;
            }
        }
        self.deleted_voice_connector_group_ids
            .insert(voice_connector_group_id.to_string());
    }

    /// How an id that resolves to no stored group came to be absent.
    ///
    /// The ONE place that question is answered, so two operations refusing the same id cannot
    /// disagree about which miss it is. A caller asks it only after a lookup in
    /// `voice_connector_groups` found nothing: an id a group currently exists under is no miss
    /// at all.
    pub fn voice_connector_group_absence(
        &self,
        voice_connector_group_id: &str,
    ) -> VoiceConnectorGroupAbsence {
        if self
            .deleted_voice_connector_group_ids
            .contains(voice_connector_group_id)
        {
            VoiceConnectorGroupAbsence::Deleted
        } else {
            VoiceConnectorGroupAbsence::NeverHeld
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An id of the form this store mints, derived from `seq` so every one differs.
    fn id(seq: u64) -> String {
        format!("group-{seq:08}")
    }

    /// RULE: a removed id is remembered, so a later miss on it reports the group this account
    /// held, while an id no delete recorded reports a group it never held.
    #[test]
    fn a_removed_group_id_is_remembered_and_an_unknown_one_is_not() {
        let mut state = ComAmazonawsChimesdkvoiceChimesdktelephonyserviceState::default();
        state.remove_voice_connector_group(&id(1));

        for (case, probe, expected) in [
            ("the removed id", id(1), VoiceConnectorGroupAbsence::Deleted),
            (
                "an id nothing ever held",
                id(2),
                VoiceConnectorGroupAbsence::NeverHeld,
            ),
        ] {
            let actual = state.voice_connector_group_absence(&probe);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?} for {probe:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the record is BOUNDED — recording ids past the ceiling keeps the one being
    /// recorded and gives up one already held, so the record never grows past
    /// [`MAX_DELETED_VOICE_CONNECTOR_GROUP_IDS`] however many deletes a caller makes.
    #[test]
    fn the_record_of_removed_ids_is_bounded() {
        let mut state = ComAmazonawsChimesdkvoiceChimesdktelephonyserviceState::default();
        let past_the_ceiling = MAX_DELETED_VOICE_CONNECTOR_GROUP_IDS + 25;
        for seq in 0..past_the_ceiling as u64 {
            state.remove_voice_connector_group(&id(seq));
            assert!(
                state.deleted_voice_connector_group_ids.len()
                    <= MAX_DELETED_VOICE_CONNECTOR_GROUP_IDS,
                "case {:?}: expected at most {MAX_DELETED_VOICE_CONNECTOR_GROUP_IDS} ids \
                 remembered, got {}",
                format!("after removing {} group(s)", seq + 1),
                state.deleted_voice_connector_group_ids.len()
            );
        }

        let newest = id(past_the_ceiling as u64 - 1);
        assert_eq!(
            state.voice_connector_group_absence(&newest),
            VoiceConnectorGroupAbsence::Deleted,
            "case {:?}: expected the id just removed to be remembered",
            "the newest removed id"
        );
        let oldest = id(0);
        assert_eq!(
            state.voice_connector_group_absence(&oldest),
            VoiceConnectorGroupAbsence::NeverHeld,
            "case {:?}: expected the first id removed to have given way past the ceiling",
            "the oldest removed id"
        );

        // Re-recording an id the record already holds keeps it one entry, so a caller cannot
        // evict with repeats.
        let held = state.deleted_voice_connector_group_ids.len();
        state.remove_voice_connector_group(&newest);
        assert_eq!(
            state.deleted_voice_connector_group_ids.len(),
            held,
            "case {:?}: expected recording a remembered id to add nothing, got {} after {held}",
            "an id removed twice",
            state.deleted_voice_connector_group_ids.len()
        );
    }
}
