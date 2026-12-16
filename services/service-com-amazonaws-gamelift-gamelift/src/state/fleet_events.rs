// SPDX-License-Identifier: CC0-1.0

//! The event log a fleet keeps: one entry per change this service makes to that fleet's own
//! life-cycle status, to the life-cycle status of one of its locations, or to a fleet
//! setting whose change the service logs — which is what `DescribeFleetEvents` reports.
//!
//! `DescribeFleetEvents`' own doc names what the log holds: "Retrieves entries from a
//! fleet's event log. Fleet events are initiated by changes in status, such as during fleet
//! creation and termination, changes in capacity, etc. If a fleet has multiple locations,
//! events are also initiated by changes to status and capacity in remote locations." So an
//! entry is appended exactly where this service MOVES a fleet or one of its locations —
//! whether a call does it (`CreateFleet`, `CreateFleetLocations`, `DeleteFleetLocations`,
//! `DeleteFleet`, `UpdateFleetAttributes`) or the clock finishing the work such a call
//! started does ([`super::ComAmazonawsGameliftGameliftState::tick`]). Reading a fleet
//! appends nothing, so two reads of one event log agree.
//!
//! The entries live beside the fleets rather than in the one operation that reports them,
//! because they are written wherever a fleet's status is written: the stored fleet is the
//! one definition of what a fleet event is about.

use std::cmp::Reverse;
use std::time::{Duration, SystemTime};

use super::{mint_uuid, reported_instant, to_date_time, ComAmazonawsGameliftGameliftState};
use crate::ops::types::Event;

/// `EventCode` values this slice writes. Each is the value Amazon GameLift Servers' own
/// fleet event log carries for the change it names: all but
/// [`EVENT_CODE_LOCATION_CREATED`] are declared by the modelled enum (`smithy_query
/// shape=EventCode`), and that one is the recorded wire value for a change the enum declares
/// no code for (see its own doc).
///
/// `FLEET_CREATED` is "a fleet resource was successfully created with a status of `NEW`.
/// Event messaging includes the fleet ID."
pub const EVENT_CODE_FLEET_CREATED: &str = "FLEET_CREATED";

/// "FLEET_STATE_ACTIVE -- The fleet's status changed […] to `ACTIVE`. The fleet is now ready
/// to host game sessions."
pub const EVENT_CODE_FLEET_STATE_ACTIVE: &str = "FLEET_STATE_ACTIVE";

/// "FLEET_DELETED -- A request to delete a fleet was initiated."
pub const EVENT_CODE_FLEET_DELETED: &str = "FLEET_DELETED";

/// "FLEET_NEW_GAME_SESSION_PROTECTION_POLICY_UPDATED -- A change was made to the fleet's
/// game session protection policy setting. Event messaging includes both the old and new
/// policy setting."
pub const EVENT_CODE_FLEET_PROTECTION_POLICY_UPDATED: &str =
    "FLEET_NEW_GAME_SESSION_PROTECTION_POLICY_UPDATED";

/// A location was created for the fleet, which is what `CreateFleet` recording one of the
/// fleet's locations and `CreateFleetLocations` adding one do — the latter's own doc: "you
/// can track the status of each new location by monitoring location creation events using
/// DescribeFleetEvents."
///
/// This is the value Amazon GameLift Servers' own fleet event log carries for that change,
/// as recorded for the `gamelift.fleet-event-log-records-each-added-location` behaviour. The
/// modelled `EventCode` enum (`smithy_query shape=EventCode`) does not list it — it lists the
/// `LOCATION_STATE_*` codes a location's life-cycle STATE changes carry, which the constants
/// below are from — and what the service puts on the wire is what a client reads, so the
/// recorded value is the one written here.
pub const EVENT_CODE_LOCATION_CREATED: &str = "LOCATION_CREATED";

/// A location of the fleet is ready for game hosting — `LocationState`'s doc: the
/// life-cycle state "tracks the progress of launching the first instance in a new location
/// and preparing it for game hosting".
pub const EVENT_CODE_LOCATION_STATE_ACTIVE: &str = "LOCATION_STATE_ACTIVE";

/// A location of the fleet is being taken away: `DeleteFleetLocations`' doc — "Amazon
/// GameLift Servers sets the location status to `DELETING`, and begins to shut down existing
/// server processes and terminate instances in each location being deleted".
pub const EVENT_CODE_LOCATION_STATE_DELETING: &str = "LOCATION_STATE_DELETING";

/// A location of the fleet is gone: the same doc's end state, once "all game server
/// processes and all instances that are still active in the location are shut down".
pub const EVENT_CODE_LOCATION_STATE_DELETED: &str = "LOCATION_STATE_DELETED";

/// How many entries one fleet's log holds here.
///
/// A fleet's log grows with every status change its fleet and locations make, so it is
/// bounded the way the rest of this store is bounded: the newest entries are the ones a
/// caller debugging a fleet reads, so once the log is full the oldest entry of that fleet
/// makes room for the newest. Amazon GameLift Servers ages entries out of a fleet's event
/// log too; it documents no count, so this one is CHOSEN — large enough that the whole life
/// cycle of a fleet with the most locations one call may add (`LocationConfigurationList`,
/// len 1..100) is still readable, and small enough that no sequence of calls can grow this
/// store without bound.
pub const MAX_FLEET_EVENTS_PER_FLEET: usize = 1000;

/// One entry of one fleet's event log, as the modelled `Event` is reported from.
#[derive(Debug, Clone)]
pub struct FleetEventRecord {
    /// "A unique identifier for a fleet event."
    pub event_id: String,
    /// The fleet whose log this entry belongs to, which is what selects it for a read.
    pub fleet_id: String,
    /// "A unique identifier for an event resource, such as a fleet ID."
    pub resource_id: String,
    /// Which `EventCode` the entry carries.
    pub event_code: String,
    /// "Additional information related to the event."
    pub message: String,
    /// "Time stamp indicating when this event occurred": the instant the change the entry
    /// records was MADE, which for a change the clock owed is the instant it came due
    /// rather than the instant somebody happened to read it.
    pub event_time: SystemTime,
}

impl FleetEventRecord {
    /// This entry as the modelled `Event`.
    pub fn event(&self) -> Event {
        Event {
            event_id: Some(self.event_id.clone()),
            resource_id: Some(self.resource_id.clone()),
            event_code: Some(self.event_code.clone()),
            message: Some(self.message.clone()),
            event_time: Some(to_date_time(self.event_time)),
            // "Location of stored logs with additional detail that is related to the
            // event": only the fleet-creation stages that read a build's files on an
            // instance publish one, and this emulator runs no such stage, so there is no
            // stored log to hand out a URL for.
            pre_signed_log_url: None,
            // "The number of times that this event occurred." One entry records one
            // occurrence of the change it names.
            count: Some(1),
        }
    }
}

/// What a `FLEET_CREATED` entry says: the doc has "event messaging include[] the fleet ID",
/// and the status the fleet was created with is what the code records about it.
///
/// The sentence itself is the service's own fixed text — `Fleet <id> has been created with
/// state <status>.` — with the fleet's identifier and the status it was created with read off
/// the stored fleet.
pub fn fleet_created_message(fleet_id: &str, status: &str) -> String {
    format!("Fleet {fleet_id} has been created with state {status}.")
}

/// What a `FLEET_STATE_ACTIVE` entry says — that code's own doc sentence ("The fleet's
/// status changed […] to ACTIVE. The fleet is now ready to host game sessions"), naming the
/// fleet it is about and the status it left.
pub fn fleet_active_message(fleet_id: &str, from_status: &str) -> String {
    format!(
        "Fleet {fleet_id} status changed from {from_status} to ACTIVE. The fleet is now ready \
         to host game sessions."
    )
}

/// What a `FLEET_DELETED` entry says — that code's own doc sentence ("A request to delete a
/// fleet was initiated"), naming the fleet it is about.
pub fn fleet_deleted_message(fleet_id: &str) -> String {
    format!("A request to delete fleet {fleet_id} was initiated.")
}

/// What a `FLEET_NEW_GAME_SESSION_PROTECTION_POLICY_UPDATED` entry says: its doc requires
/// that "event messaging includes both the old and new policy setting".
pub fn fleet_protection_policy_message(fleet_id: &str, from: &str, to: &str) -> String {
    format!(
        "Fleet {fleet_id} new game session protection policy changed from {from} to {to}."
    )
}

/// What a `LOCATION_CREATED` entry says: the service's own fixed text — `Location <name> has
/// been created with status as NEW` — naming the location the request asked for and the
/// life-cycle status a location is created in.
///
/// The status is part of the fixed text because it is the status every created location
/// starts in: `CreateFleetOutput$LocationStates` — "For new fleets, the status of all
/// locations is set to NEW." The entry is about the LOCATION, so it names no fleet, and the
/// sentence carries no closing period.
pub fn location_created_message(location: &str) -> String {
    format!("Location {location} has been created with status as NEW")
}

/// What a `LOCATION_STATE_ACTIVE` entry says: the location's first instance has been
/// launched and "prepared for game hosting" (`LocationState`'s own doc).
pub fn location_active_message(fleet_id: &str, location: &str) -> String {
    format!(
        "Location {location} of fleet {fleet_id} is ACTIVE and ready to host game sessions."
    )
}

/// What a `LOCATION_STATE_DELETING` entry says: `DeleteFleetLocations` "begins to shut down
/// existing server processes and terminate instances in each location being deleted".
pub fn location_deleting_message(fleet_id: &str, location: &str) -> String {
    format!(
        "Location {location} of fleet {fleet_id} is being deleted. The server processes and \
         instances there are being shut down."
    )
}

/// What a `LOCATION_STATE_DELETED` entry says: the shutdown that the deletion started has
/// finished, so the fleet no longer deploys to the location.
pub fn location_deleted_message(fleet_id: &str, location: &str) -> String {
    format!("Location {location} was deleted from fleet {fleet_id}.")
}

/// The smallest gap this service keeps between two entries of ONE fleet's log.
///
/// One millisecond, the precision every `Timestamp` member of this service documents (see
/// [`super::to_date_time`]), so two entries of one log never REPORT the same instant: the
/// changes a log records happened one after another, and a client that orders them on
/// `EventTime` has to be able to tell them apart.
const FLEET_EVENT_GAP: Duration = Duration::from_millis(1);

impl ComAmazonawsGameliftGameliftState {
    /// Append one entry to `fleet_id`'s event log, recording a change made at `at`.
    ///
    /// Every entry is minted here, so each carries an id unique in this store, each is
    /// stamped at an instant no other entry of that fleet's log carries, and the log of one
    /// fleet stays within [`MAX_FLEET_EVENTS_PER_FLEET`] entries.
    pub fn record_fleet_event(
        &mut self,
        fleet_id: &str,
        event_code: &str,
        message: String,
        at: SystemTime,
    ) {
        let event_id = mint_uuid(&mut self.minted_ids, "fleet-event");
        let event_time = self.next_fleet_event_time(fleet_id, at);
        self.fleet_events.push(FleetEventRecord {
            event_id,
            fleet_id: fleet_id.to_string(),
            resource_id: fleet_id.to_string(),
            event_code: event_code.to_string(),
            message,
            event_time,
        });
        let held = self
            .fleet_events
            .iter()
            .filter(|entry| entry.fleet_id == fleet_id)
            .count();
        let mut over = held.saturating_sub(MAX_FLEET_EVENTS_PER_FLEET);
        if over == 0 {
            return;
        }
        // The entries of one fleet are held in the order they were appended, so dropping
        // from the front drops its oldest.
        self.fleet_events.retain(|entry| {
            if over > 0 && entry.fleet_id == fleet_id {
                over -= 1;
                return false;
            }
            true
        });
    }

    /// The instant one more entry of `fleet_id`'s log is stamped at, for a change made at
    /// `at`.
    ///
    /// Taken at the precision this service REPORTS an instant at, and never at or before the
    /// instant of the entry already stamped latest in that fleet's log: two changes made
    /// within one millisecond of each other are still two changes, and the log reports them
    /// in the order they were made (see [`FLEET_EVENT_GAP`]).
    fn next_fleet_event_time(&self, fleet_id: &str, at: SystemTime) -> SystemTime {
        let at = reported_instant(at);
        match self
            .fleet_events
            .iter()
            .filter(|entry| entry.fleet_id == fleet_id)
            .map(|entry| entry.event_time)
            .max()
        {
            Some(latest) if latest >= at => latest + FLEET_EVENT_GAP,
            _ => at,
        }
    }

    /// The entries of `fleet_id`'s event log, NEWEST first.
    ///
    /// The log is read to find out what has happened to a fleet LATELY — it is the
    /// troubleshooting surface for fleet and location bring-up — so the entry a caller reads
    /// first is the most recent one, and a page of it is the most recent entries.
    ///
    /// Sorted on the instant each change was MADE, so an entry for a change the clock owed —
    /// appended when a later call noticed it came due — still reads in the order the changes
    /// happened rather than in the order something noticed them. No two entries of one log
    /// share an instant ([`FLEET_EVENT_GAP`]), so the order is total.
    pub fn fleet_events_newest_first(&self, fleet_id: &str) -> Vec<&FleetEventRecord> {
        let mut entries: Vec<&FleetEventRecord> = self
            .fleet_events
            .iter()
            .filter(|entry| entry.fleet_id == fleet_id)
            .rev()
            .collect();
        entries.sort_by_key(|entry| Reverse(entry.event_time));
        entries
    }

    /// Drop `fleet_id`'s event log, which a fleet leaving this store takes with it: its
    /// events are "entries from a FLEET's event log", so nothing is readable of a fleet the
    /// store no longer holds.
    pub fn forget_fleet_events(&mut self, fleet_id: &str) {
        self.fleet_events.retain(|entry| entry.fleet_id != fleet_id);
    }
}
