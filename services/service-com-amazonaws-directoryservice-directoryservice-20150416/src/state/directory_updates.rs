// SPDX-License-Identifier: CC0-1.0

//! THE UPDATES MADE TO ONE DIRECTORY'S SETUP: what an update of a directory records, and
//! what `DescribeUpdateDirectory` reports about it.
//!
//! `DescribeUpdateDirectory` "describes the updates of a directory for a particular update
//! type", and its `UpdateActivities` member is "the list of update activities on a
//! directory for the requested update type" — a HISTORY of the updates that were asked
//! for, one entry per update per Region, not a property the directory carries. So an
//! activity is a record of its own, held on the directory it was made to
//! ([`super::Directory::update_activities`]) and taken with it when the directory is
//! deleted.
//!
//! Nothing here is invented at create time: a directory whose setup nobody has updated
//! holds no activity and is reported with an empty list, the same way a directory nobody
//! has configured LDAPS or client authentication for reports an empty settings list.
//! `UpdateDirectorySetup` is the operation that asks for such an update, and this is where
//! what it asks for is recorded: one activity per Region the directory is in, carrying the
//! CHANGE it is applying ([`SetupChange`]) until the clock makes the change due and
//! [`super::Directory::settle_due_setup_updates`] writes it onto the directory itself.

use super::*;

use crate::ops::types::OSUpdateSettings;

/// The modelled `UpdateStatus` an update that is still being applied carries — one of
/// [`crate::ops::types::UPDATE_STATUS_VALUES`]. `UpdateDirectorySetup` answers in it, and
/// the clock is what moves the activity on from it.
pub const UPDATE_STATUS_UPDATING: &str = "Updating";

/// The modelled `UpdateStatus` an update whose change the directory now carries reports:
/// the settled status of an activity, which no further transition is owed from.
pub const UPDATE_STATUS_UPDATED: &str = "Updated";

/// The modelled `UpdateType` of an update of the directory's operating system
/// (`smithy_query(query="shape",shape="UpdateType")` answers `["OS", "NETWORK", "SIZE"]`).
pub const UPDATE_TYPE_OS: &str = "OS";

/// The modelled `UpdateType` of an update of the directory's network configuration.
pub const UPDATE_TYPE_NETWORK: &str = "NETWORK";

/// The modelled `UpdateType` of an update of the directory's size.
pub const UPDATE_TYPE_SIZE: &str = "SIZE";

/// What `UpdateInfoEntry$InitiatedBy` reports for an update a caller asked for: the member
/// "specifies if the update was initiated by the customer or by the service team", and
/// every activity this service records is one a `UpdateDirectorySetup` call asked for.
pub const UPDATE_INITIATED_BY_CUSTOMER: &str = "Customer";

/// The most setup-update activities this emulator keeps for one directory.
///
/// NOT an AWS quota: a resource guard, like [`MAX_SCHEMA_EXTENSIONS_PER_DIRECTORY`]. AWS
/// publishes no limit on how many updates a directory's setup may have been through, and
/// `UpdateDirectorySetup` models no limit-exceeded error of its own, so this is not an
/// emulated quota — it is what keeps a loop of updates from growing the store without end.
/// Past it the update is refused with the generic `ClientException` the model offers. The
/// history is appended to and never pruned, so the rank a page's `NextToken` resumes after
/// stays the rank of the same activity.
pub const MAX_SETUP_UPDATES_PER_DIRECTORY: usize = 100;

/// THE setup change one update applies, by the `UpdateType` it is an update of.
///
/// A variant carries the WHOLE target state of that part of the directory's setup — the
/// members the request named, and the values already in force for the ones it did not — so
/// one value answers both questions an update asks: whether the directory is already in the
/// state that was asked for ([`super::Directory::setup_in_force`] compares it) and what to
/// write onto the directory once the change falls due
/// ([`super::Directory::apply_setup_change`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupChange {
    /// The `OSVersion` the directory is moved to, from `OSUpdateSettings$OSVersion`: "OS
    /// version that the directory needs to be updated to."
    OsVersion(String),
    /// The network configuration the directory is moved to, from `NetworkUpdateSettings`.
    Network {
        /// "The target network type for the directory update", or `None` for a directory
        /// that reports none at all.
        network_type: Option<String>,
        /// "IPv6 addresses of DNS servers or domain controllers in the self-managed
        /// directory", which only an AD Connector forwards to.
        customer_dns_ips_v6: Vec<String>,
    },
    /// The `DirectorySize` the directory is moved to, from
    /// `DirectorySizeUpdateSettings$DirectorySize`: "The target directory size for the
    /// update operation."
    Size(String),
}

impl SetupChange {
    /// Which modelled `UpdateType` this change is an update of.
    pub fn update_type(&self) -> &'static str {
        match self {
            Self::OsVersion(_) => UPDATE_TYPE_OS,
            Self::Network { .. } => UPDATE_TYPE_NETWORK,
            Self::Size(_) => UPDATE_TYPE_SIZE,
        }
    }

    /// This change as the modelled `UpdateValue`, the shape `UpdateInfoEntry$NewValue` and
    /// `$PreviousValue` report a value in.
    ///
    /// `UpdateValue` is "the value for a given type of `UpdateSettings`" and declares ONE
    /// member, `OSUpdateSettings` — so an update of the network or the size has no modelled
    /// value to report and reports none, rather than one invented into a member that does
    /// not describe it.
    pub fn to_update_value(&self) -> Option<UpdateValue> {
        match self {
            Self::OsVersion(version) => Some(UpdateValue {
                os_update_settings: Some(OSUpdateSettings {
                    os_version: Some(version.clone()),
                }),
            }),
            Self::Network { .. } | Self::Size(_) => None,
        }
    }
}

/// One update of a directory's setup, as the modelled `UpdateInfoEntry` reports it.
///
/// The entry is the ACTIVITY and not the request: it carries the Region the update ran in,
/// the status it reached, who asked for it, and the value the update moved the setting from
/// and to — which is why the previous value is kept beside the new one rather than being
/// recomputed from the directory's current setup.
#[derive(Debug, Clone)]
pub struct UpdateActivityRecord {
    /// Which of the modelled `UpdateType` values this activity is an update of
    /// (`OS`, `NETWORK` or `SIZE`). `DescribeUpdateDirectory` reports the activities of one
    /// type, so this is what its request filters on; the member itself is not part of
    /// `UpdateInfoEntry`.
    pub update_type: String,
    /// The Region this update ran in, as the modelled `UpdateInfoEntry$Region` reports it.
    /// A directory replicated to several Regions is updated in each of them, so a request
    /// may narrow its reads to one.
    pub region: String,
    /// The status this update reached: one of the modelled `UpdateStatus` values
    /// ([`crate::ops::types::UPDATE_STATUS_VALUES`]).
    pub status: String,
    /// When the transition this update owes falls due — the instant the transient
    /// [`UPDATE_STATUS_UPDATING`] settles on [`UPDATE_STATUS_UPDATED`] and the change is
    /// written onto the directory; `None` once there is none left to make. See
    /// [`TRANSITION_SPAN`].
    pub status_due_at: Option<SystemTime>,
    /// The setup change this update is applying: what the directory carries for this
    /// `UpdateType` once the transition above falls due.
    pub change: SetupChange,
    /// Why the update is in that status, when something other than the update itself
    /// decided it; `None` when nothing has to be explained.
    pub status_reason: Option<String>,
    /// Who asked for the update, as the modelled `UpdateInfoEntry$InitiatedBy` reports it.
    pub initiated_by: Option<String>,
    /// The setup value this update moves the directory TO.
    pub new_value: Option<UpdateValue>,
    /// The setup value the directory carried BEFORE this update.
    pub previous_value: Option<UpdateValue>,
    /// When the update was asked for.
    pub start_time: SystemTime,
    /// When its status last changed.
    pub last_updated: SystemTime,
}

impl UpdateActivityRecord {
    /// This activity as the modelled `UpdateInfoEntry`.
    pub fn to_update_info_entry(&self) -> UpdateInfoEntry {
        UpdateInfoEntry {
            region: Some(self.region.clone()),
            status: Some(self.status.clone()),
            status_reason: self.status_reason.clone(),
            initiated_by: self.initiated_by.clone(),
            new_value: self.new_value.clone(),
            previous_value: self.previous_value.clone(),
            start_time: Some(as_timestamp(self.start_time)),
            last_updated_date_time: Some(as_timestamp(self.last_updated)),
        }
    }
}

impl super::Directory {
    /// This directory's update activities of `update_type`, oldest first, each with the
    /// RANK it holds among this directory's activities — the rank a page's `NextToken`
    /// resumes after, which is stable because an activity is appended and never removed.
    ///
    /// `region` narrows the reads to the activities of one Region, as
    /// `DescribeUpdateDirectory$RegionName` ("the name of the Region") asks for; a request
    /// that names none reads the activities of every Region the directory is updated in.
    pub fn update_activities_of(
        &self,
        update_type: &str,
        region: Option<&str>,
    ) -> Vec<(usize, &UpdateActivityRecord)> {
        activities_of(&self.update_activities, update_type, region)
    }

    /// Whether a change to this directory's setup is still being applied: whether any
    /// activity it holds rests at the TRANSIENT [`UPDATE_STATUS_UPDATING`] rather than at
    /// the settled [`UPDATE_STATUS_UPDATED`].
    ///
    /// Updating the setup changes the directory itself, and a directory takes one such
    /// change at a time: while this holds, the directory is under an update, which is what
    /// `UpdateDirectorySetup` refuses a second change with
    /// ([`directory_update_in_progress`]). [`Self::settle_due_setup_updates`] is what ends
    /// the update, by making the change the clock already owed.
    pub fn setup_update_in_flight(&self) -> bool {
        self.update_activities
            .iter()
            .any(|activity| activity.status == UPDATE_STATUS_UPDATING)
    }

    /// Why no update of `update_type` can be made to THIS directory, whatever the request
    /// asks for, or `None` when one can.
    ///
    /// An update of a directory's setup changes a part of it the directory has to HAVE: the
    /// operating system of a type whose operating system Directory Service does not name
    /// ([`directory_servers::os_version_of`]) and the size of a directory whose size follows
    /// from the edition it runs ([`Self::reported_size`]) are each a setting the type does
    /// not carry, which is what the modelled `UnsupportedOperationException` ("the operation
    /// is not supported") is answered for. A directory's network is not one of them: every
    /// directory this service runs sits on a network, so a `NETWORK` update is served for
    /// every type. The sentence states which update type was asked for, the directory and
    /// its type, and the rule that refused it. [`refusal`] appends the request id, once.
    pub fn setup_update_unsupported(&self, update_type: &str) -> Option<String> {
        let reason = match update_type {
            UPDATE_TYPE_OS if self.os_version().is_none() => {
                "Directory Service names no operating system for that type"
            }
            UPDATE_TYPE_SIZE if self.edition.is_some() => {
                "its size follows from the edition it runs"
            }
            _ => return None,
        };
        Some(format!(
            "UpdateType {update_type} is not supported for the {directory_type} directory \
             {directory_id}: {reason}",
            directory_type = self.directory_type,
            directory_id = self.directory_id
        ))
    }

    /// The setup this directory CARRIES for `update_type` right now — the value an update of
    /// that type would move it away from, and the one a request asking for it again is
    /// already in the desired state for ("the directory is already updated to desired update
    /// type settings").
    ///
    /// What the directory carries is what its create was given or an earlier update applied,
    /// which for the operating system is the version its TYPE runs ([`Self::os_version`]) and
    /// for the size the one its create was called with ([`Self::reported_size`]). The network
    /// type is the setting itself ([`Self::network_type`]) rather than
    /// [`Self::reported_network_type`]: where no create and no update has named one, what
    /// that reports is the default read from the capabilities of the subnets the
    /// directory's servers sit in — a fact of the placement, not a setting the directory was
    /// ever updated to, so an update that names one is a change and not a repetition.
    pub fn setup_in_force(&self, update_type: &str) -> Option<SetupChange> {
        match update_type {
            UPDATE_TYPE_OS => self.os_version().map(SetupChange::OsVersion),
            UPDATE_TYPE_NETWORK => Some(SetupChange::Network {
                network_type: self.network_type.clone(),
                customer_dns_ips_v6: self.customer_dns_ips_v6.clone(),
            }),
            UPDATE_TYPE_SIZE => self.reported_size().map(SetupChange::Size),
            _ => None,
        }
    }

    /// Record the update of this directory's setup that `change` asks for: one activity per
    /// Region the directory is in, each answering in the transient
    /// [`UPDATE_STATUS_UPDATING`] with the change owed one [`TRANSITION_SPAN`] later.
    ///
    /// "The list of update activities on a directory for the requested update type" is a
    /// HISTORY, one entry per update per Region — a directory replicated to several Regions
    /// is updated in each of them — so the entries are appended and nothing already recorded
    /// is rewritten. The value the update moves the setting FROM is kept on the entry rather
    /// than recomputed later, because by then the directory carries the new one.
    pub fn record_setup_update(&mut self, change: SetupChange, now: SystemTime) {
        let update_type = change.update_type();
        let previous_value = self
            .setup_in_force(update_type)
            .as_ref()
            .and_then(SetupChange::to_update_value);
        let mut regions: Vec<String> = vec![self.primary_region.clone()];
        regions.extend(self.additional_regions.keys().cloned());
        for region in regions {
            self.update_activities.push(UpdateActivityRecord {
                update_type: update_type.to_string(),
                region,
                status: UPDATE_STATUS_UPDATING.to_string(),
                status_due_at: Some(now + TRANSITION_SPAN),
                // Nothing other than the update itself decided the status it is in, so
                // there is nothing to explain about it.
                status_reason: None,
                initiated_by: Some(UPDATE_INITIATED_BY_CUSTOMER.to_string()),
                new_value: change.to_update_value(),
                previous_value: previous_value.clone(),
                change: change.clone(),
                start_time: now,
                last_updated: now,
            });
        }
    }

    /// Materialise every setup update of this directory the clock has already made due at
    /// `now`: each activity's transient [`UPDATE_STATUS_UPDATING`] settles on
    /// [`UPDATE_STATUS_UPDATED`], as reached at the instant it fell DUE, and the change it
    /// was applying is written onto the directory.
    ///
    /// The change is applied HERE rather than by the call that asked for it, so a caller
    /// reading the directory straight after the update still sees the setup it had and the
    /// activity still being applied — and a directory nobody read for the whole of its
    /// update reports exactly what it would have had every step been polled. The Regions of
    /// one update settle together and carry the same change, so applying it once per settled
    /// activity leaves the same directory.
    pub fn settle_due_setup_updates(&mut self, now: SystemTime) {
        let mut settled: Vec<SetupChange> = Vec::new();
        for activity in &mut self.update_activities {
            let Some(due) = activity.status_due_at else {
                continue;
            };
            if now < due {
                continue;
            }
            if activity.status == UPDATE_STATUS_UPDATING {
                activity.status = UPDATE_STATUS_UPDATED.to_string();
                activity.last_updated = due;
                settled.push(activity.change.clone());
            }
            activity.status_due_at = None;
        }
        for change in settled {
            self.apply_setup_change(change);
        }
    }

    /// Write `change` onto this directory: the one place an update of its setup becomes the
    /// setup it carries, so what `DescribeDirectories` reports for it and what its update
    /// history settled on cannot disagree.
    fn apply_setup_change(&mut self, change: SetupChange) {
        match change {
            SetupChange::OsVersion(version) => self.os_version = Some(version),
            SetupChange::Network {
                network_type,
                customer_dns_ips_v6,
            } => {
                self.network_type = network_type;
                self.customer_dns_ips_v6 = customer_dns_ips_v6;
            }
            SetupChange::Size(size) => self.size = Some(size),
        }
    }
}

/// The entries of `activities` that an update of `update_type` recorded — narrowed to one
/// Region when `region` names one — each with the rank it holds in `activities`.
///
/// Held apart from [`super::Directory::update_activities_of`] so the selection can be
/// exercised on its own, over a history a directory does not have to be built to hold.
fn activities_of<'a>(
    activities: &'a [UpdateActivityRecord],
    update_type: &str,
    region: Option<&str>,
) -> Vec<(usize, &'a UpdateActivityRecord)> {
    activities
        .iter()
        .enumerate()
        .filter(|(_, activity)| activity.update_type == update_type)
        .filter(|(_, activity)| region.is_none_or(|wanted| activity.region == wanted))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One recorded activity, with only the two members the selection reads carrying
    /// anything distinguishing.
    fn activity(update_type: &str, region: &str) -> UpdateActivityRecord {
        UpdateActivityRecord {
            update_type: update_type.to_string(),
            region: region.to_string(),
            status: UPDATE_STATUS_UPDATED.to_string(),
            status_due_at: None,
            change: SetupChange::OsVersion(MICROSOFT_AD_OS_VERSION.to_string()),
            status_reason: None,
            initiated_by: None,
            new_value: None,
            previous_value: None,
            start_time: SystemTime::UNIX_EPOCH,
            last_updated: SystemTime::UNIX_EPOCH,
        }
    }

    /// RULE: a read of a directory's update activities reports the ones of the update type
    /// it asks about — narrowed to one Region when it names one — in the order they were
    /// recorded, each carrying the rank it holds in the whole history, so a page resumes
    /// where the last one ended whatever the filter was.
    #[test]
    fn the_activities_selected_are_the_ones_of_that_type_and_region() {
        let history = vec![
            activity("OS", "us-east-1"),
            activity("SIZE", "us-east-1"),
            activity("OS", "eu-west-1"),
            activity("NETWORK", "eu-west-1"),
            activity("OS", "us-east-1"),
        ];
        // (case, update type, region, the ranks the selection reports)
        let rows = [
            ("every Region", "OS", None, vec![0usize, 2, 4]),
            ("one Region", "OS", Some("us-east-1"), vec![0, 4]),
            ("the other Region", "OS", Some("eu-west-1"), vec![2]),
            ("another update type", "SIZE", None, vec![1]),
            ("a type recorded once", "NETWORK", Some("eu-west-1"), vec![3]),
            ("a type in no Region of its own", "NETWORK", Some("us-east-1"), vec![]),
            ("a type nothing recorded", "SIZE", Some("eu-west-1"), vec![]),
        ];
        for (case, update_type, region, expected) in rows {
            let selected: Vec<usize> = activities_of(&history, update_type, region)
                .into_iter()
                .map(|(rank, _)| rank)
                .collect();
            assert_eq!(
                selected, expected,
                "case {case:?}: expected the ranks {expected:?}, got {selected:?}"
            );
        }
        // A history holding nothing reports nothing, whatever is asked for.
        let selected = activities_of(&[], "OS", None);
        assert!(
            selected.is_empty(),
            "case \"an empty history\": expected no activity, got {} of them",
            selected.len()
        );
    }

    /// RULE: a setup change names the modelled `UpdateType` it is an update of, and reports
    /// a modelled `UpdateValue` only where `UpdateValue` has a member that describes it —
    /// its one member is `OSUpdateSettings`, so an update of the network or the size reports
    /// no value rather than one invented into a member that does not describe it.
    #[test]
    fn only_an_operating_system_change_has_a_modelled_value_to_report() {
        let rows = [
            (
                "an operating-system change",
                SetupChange::OsVersion(MICROSOFT_AD_OS_VERSION.to_string()),
                UPDATE_TYPE_OS,
            ),
            (
                "a network change",
                SetupChange::Network {
                    network_type: Some(NETWORK_TYPE_IPV6.to_string()),
                    customer_dns_ips_v6: vec!["2001:db8::1".to_string()],
                },
                UPDATE_TYPE_NETWORK,
            ),
            (
                "a network change naming no type",
                SetupChange::Network {
                    network_type: None,
                    customer_dns_ips_v6: Vec::new(),
                },
                UPDATE_TYPE_NETWORK,
            ),
            (
                "a size change",
                SetupChange::Size(DIRECTORY_SIZE_LARGE.to_string()),
                UPDATE_TYPE_SIZE,
            ),
        ];
        for (case, change, update_type) in rows {
            assert_eq!(
                change.update_type(),
                update_type,
                "case {case:?}: expected the change to be an update of {update_type}, got {:?}",
                change.update_type()
            );
            let reported = change.to_update_value();
            match &change {
                SetupChange::OsVersion(version) => assert_eq!(
                    reported
                        .as_ref()
                        .and_then(|value| value.os_update_settings.as_ref())
                        .and_then(|settings| settings.os_version.as_deref()),
                    Some(version.as_str()),
                    "case {case:?}: expected the version the change moves the directory to, \
                     got {reported:?}"
                ),
                SetupChange::Network { .. } | SetupChange::Size(_) => assert!(
                    reported.is_none(),
                    "case {case:?}: expected no modelled value, got {reported:?}"
                ),
            }
        }
    }
}
