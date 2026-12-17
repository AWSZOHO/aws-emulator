// SPDX-License-Identifier: CC0-1.0

//! The organization's Certificate inventory configuration: the ONE record
//! `PutInventoryConfiguration` writes and `GetInventoryConfiguration` reports.
//!
//! The configuration is a singleton per organization — no operation names one by id —
//! so it is one optional record on the service's state
//! ([`ComAmazonawsAcmCertificatemanagerState::inventory_configuration`]) rather than a
//! map. What a caller ASKS FOR is held apart from what the service is still DOING about
//! it: [`InventorySettings`] is the saved configuration, and the provisioning statuses
//! beside it are the progress of setting it up in the organization's accounts.
//!
//! Every progression here is a transition the CLOCK owes, stored as a due instant and
//! applied by [`InventoryConfigurationRecord::materialize_due`] — the same discipline
//! the certificate records follow, so nothing sleeps and a caller that reads straight
//! after a save still sees the transient `ENABLING` / `PENDING` states.

use super::*;

use crate::ops::types::{
    AccountScope, InventoryConfiguration, InventoryExpiryNotification,
    InventoryNotificationDeliveryStatus, InventoryTierConfiguration, InventoryTierScheduledChange,
    LifecycleManagementConfiguration, RegionalScope,
};

/// `InventoryStatus$ENABLED`: collection is on.
pub const INVENTORY_STATUS_ENABLED: &str = "ENABLED";
/// `InventoryStatus$DISABLED`: collection is off.
pub const INVENTORY_STATUS_DISABLED: &str = "DISABLED";

/// `AccountScopeMode` / `RegionalScopeMode` `INCLUDE`: the listed ids are collected.
pub const SCOPE_MODE_INCLUDE: &str = "INCLUDE";
/// `AccountScopeMode` / `RegionalScopeMode` `EXCLUDE`: everything but the listed ids.
pub const SCOPE_MODE_EXCLUDE: &str = "EXCLUDE";
/// `AccountScopeMode$ALL_ACCOUNTS`: every account in the organization is collected.
pub const ACCOUNT_SCOPE_MODE_ALL_ACCOUNTS: &str = "ALL_ACCOUNTS";
/// `RegionalScopeMode$ALL_REGIONS`: every Region is collected.
pub const REGIONAL_SCOPE_MODE_ALL_REGIONS: &str = "ALL_REGIONS";

/// `ProvisioningStatus` while setup of the current configuration is running.
pub const PROVISIONING_STATUS_ENABLING: &str = "ENABLING";
/// `ProvisioningStatus` once setup has finished.
pub const PROVISIONING_STATUS_ENABLED: &str = "ENABLED";
/// `ProvisioningStatus` while teardown is running.
pub const PROVISIONING_STATUS_DISABLING: &str = "DISABLING";
/// `ProvisioningStatus` once teardown has finished.
pub const PROVISIONING_STATUS_DISABLED: &str = "DISABLED";

/// `InventoryTier$ESSENTIALS`, the lower of the organization's two ACM plans.
pub const INVENTORY_TIER_ESSENTIALS: &str = "ESSENTIALS";
/// `InventoryTier$PRO`, the higher of them.
pub const INVENTORY_TIER_PRO: &str = "PRO";

/// `InventoryTierStatus$PENDING`: a requested plan that is not in effect yet.
pub const INVENTORY_TIER_STATUS_PENDING: &str = "PENDING";
/// `InventoryTierStatus$ACTIVE`: the plan in effect.
pub const INVENTORY_TIER_STATUS_ACTIVE: &str = "ACTIVE";

/// `InventoryNotificationDeliveryStatusCode$PENDING_VERIFICATION`: the topic a save
/// named has not been verified yet.
pub const DELIVERY_STATUS_PENDING_VERIFICATION: &str = "PENDING_VERIFICATION";
/// `InventoryNotificationDeliveryStatusCode$VERIFIED`: "Nothing is delivered until
/// LastDeliveryStatus is VERIFIED" (`InventoryExpiryNotification` doc).
pub const DELIVERY_STATUS_VERIFIED: &str = "VERIFIED";
/// `InventoryNotificationDeliveryStatusCode$VERIFICATION_FAILED`: the named topic could
/// not be verified.
pub const DELIVERY_STATUS_VERIFICATION_FAILED: &str = "VERIFICATION_FAILED";

/// `InventoryNotificationChannel$SNS`, the one channel the model declares.
pub const NOTIFICATION_CHANNEL_SNS: &str = "SNS";

/// `InventoryNotificationFrequency$ONCE`, the frequency a save that names none takes:
/// "Defaults to ONCE" (`InventoryExpiryNotification$Frequency` doc).
pub const DEFAULT_NOTIFICATION_FREQUENCY: &str = "ONCE";

/// The retention a save that names no `DataRetentionDays` takes: "A call without it sets
/// retention to 90 days, even if a different value is stored"
/// (`PutInventoryConfiguration` doc).
pub const DEFAULT_DATA_RETENTION_DAYS: i32 = 90;

/// The `LeadTimeDays` ACM accepts: "Days before NotAfter that notifications start: 7,
/// 30, 60, or 90" (`InventoryExpiryNotification$LeadTimeDays` doc). The model bounds the
/// member at 7..=90, which admits every value between them, so the SET is enforced here.
pub const NOTIFICATION_LEAD_TIME_DAYS: &[i32] = &[7, 30, 60, 90];

/// The lead time a save that names none takes: "Defaults to 7"
/// (`InventoryExpiryNotification$LeadTimeDays` doc).
pub const DEFAULT_NOTIFICATION_LEAD_TIME_DAYS: i32 = 7;

/// The `ResourceNotFoundException` message `GetInventoryConfiguration` answers before the
/// organization has a configuration at all: "Before the first PutInventoryConfiguration
/// call, the operation returns ResourceNotFoundException"
/// (`GetInventoryConfiguration` doc). One complete sentence, the template every other
/// lookup in this service renders ([`certificate_not_found_message`]).
pub const INVENTORY_CONFIGURATION_NOT_FOUND_MESSAGE: &str =
    "Could not find a Certificate inventory configuration for this organization.";

/// The accounts a configuration collects from, as it is SAVED: the mode, and the ids it
/// names with the empty list normalised away — "An empty list counts as absent"
/// (`AccountScope` doc), so a scope that named an empty list and one that named no list
/// are the same saved scope.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoredAccountScope {
    pub mode: String,
    pub organizational_unit_ids: Vec<String>,
    pub account_ids: Vec<String>,
}

/// Whether a scope mode is one the listed members decide (`INCLUDE` / `EXCLUDE`), where
/// the list the mode applies to is required, rather than one that reaches everything.
pub fn scope_mode_needs_members(mode: &str) -> bool {
    mode == SCOPE_MODE_INCLUDE || mode == SCOPE_MODE_EXCLUDE
}

/// The Regions a configuration collects from, as it is SAVED.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoredRegionalScope {
    pub mode: String,
    pub regions: Vec<String>,
}

/// The certificate expiry notification setting as it is SAVED: "The setting is returned
/// as saved" (`InventoryExpiryNotification` doc), with the members a save left out
/// resolved to their documented defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredExpiryNotification {
    pub enabled: bool,
    pub channel: Option<String>,
    pub topic_arn: Option<String>,
    pub lead_time_days: i32,
    pub frequency: String,
}

impl Default for StoredExpiryNotification {
    /// Notifications off, and every other member on its documented default: the setting
    /// an organization that has never named one is running on.
    fn default() -> Self {
        Self {
            enabled: false,
            channel: None,
            topic_arn: None,
            lead_time_days: DEFAULT_NOTIFICATION_LEAD_TIME_DAYS,
            frequency: DEFAULT_NOTIFICATION_FREQUENCY.to_string(),
        }
    }
}

/// Everything a `PutInventoryConfiguration` call SAVES, and the only part of the record a
/// repeat is judged against: "A call that repeats the stored configuration returns it,
/// even while a previous change is still being set up" (`PutInventoryConfiguration`
/// doc).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventorySettings {
    pub regional_scope: StoredRegionalScope,
    pub account_scope: StoredAccountScope,
    pub data_retention_days: i32,
    /// Whether collection is on, which is NOT always the `Status` the call named: a
    /// `DISABLED` call made while the organization has a plan ends the plan instead and
    /// leaves collection — and this member — `ENABLED`.
    pub status: String,
    /// Whether Certificate actions for organizations are on.
    pub lifecycle_status: String,
    pub expiry_notification: StoredExpiryNotification,
}

/// A provisioning transition the clock owes: the status setup reaches, and when.
#[derive(Debug, Clone)]
pub struct OwedProvisioning {
    pub due_at: SystemTime,
    pub reached: String,
}

/// The verification of a notification topic a save started, as the clock owes it: the
/// outcome the lookup already decided, and when it is reported.
#[derive(Debug, Clone)]
pub struct OwedTopicVerification {
    pub due_at: SystemTime,
    pub reached: String,
    pub message: Option<String>,
}

/// The latest verification or delivery outcome for the configured topic.
#[derive(Debug, Clone)]
pub struct StoredDeliveryStatus {
    pub status: String,
    pub updated_at: SystemTime,
    pub message: Option<String>,
}

/// A change to the ACM plan that is not in effect yet: "A scheduled change to the ACM
/// plan: a move to a lower plan, or the end of the plan"
/// (`InventoryTierScheduledChange` doc). `tier` is `None` when the plan ends with no
/// plan to follow.
#[derive(Debug, Clone)]
pub struct ScheduledTierChange {
    pub tier: Option<String>,
    pub effective_at: SystemTime,
}

/// The organization's ACM plan.
#[derive(Debug, Clone)]
pub struct StoredTier {
    pub tier: String,
    pub status: String,
    /// When a requested plan takes effect, while it is `PENDING`.
    pub pending_active: Option<SystemTime>,
    pub scheduled_change: Option<ScheduledTierChange>,
}

/// The organization's Certificate inventory configuration, as stored.
#[derive(Debug, Clone)]
pub struct InventoryConfigurationRecord {
    /// What the last save asked for.
    pub settings: InventorySettings,
    /// "The Region of the first PutInventoryConfiguration call"
    /// (`InventoryConfiguration$HomeRegion` doc) — written once and never rewritten.
    pub home_region: String,
    pub provisioning_status: String,
    pub pending_provisioning: Option<OwedProvisioning>,
    pub lifecycle_provisioning_status: String,
    pub pending_lifecycle_provisioning: Option<OwedProvisioning>,
    pub last_delivery_status: Option<StoredDeliveryStatus>,
    pub pending_topic_verification: Option<OwedTopicVerification>,
    /// The organization's plan, or `None` while it has none.
    pub tier: Option<StoredTier>,
}

impl InventoryConfigurationRecord {
    /// The record the FIRST save creates: the settings it asked for, the Region it was
    /// made in as the home Region, and the setup those settings owe already running.
    pub fn created(settings: InventorySettings, home_region: String, now: SystemTime) -> Self {
        let mut record = Self {
            settings,
            home_region,
            provisioning_status: PROVISIONING_STATUS_DISABLED.to_string(),
            pending_provisioning: None,
            lifecycle_provisioning_status: PROVISIONING_STATUS_DISABLED.to_string(),
            pending_lifecycle_provisioning: None,
            last_delivery_status: None,
            pending_topic_verification: None,
            tier: None,
        };
        record.start_provisioning(now);
        record
    }

    /// Save `settings` over what is stored and start the setup they owe.
    pub fn save(&mut self, settings: InventorySettings, now: SystemTime) {
        self.settings = settings;
        self.start_provisioning(now);
    }

    /// Start the setup the saved settings owe in the organization's accounts: collection
    /// and Certificate actions each progress on their own, so each carries its own owed
    /// transition.
    ///
    /// "Setup in the organization's accounts continues after the call returns"
    /// (`PutInventoryConfiguration` doc), so the status a save leaves is the TRANSIENT
    /// one and the settled status falls due [`OWED_TRANSITION_SPAN`] later.
    fn start_provisioning(&mut self, now: SystemTime) {
        let (collection, lifecycle) = (
            self.settings.status.clone(),
            self.settings.lifecycle_status.clone(),
        );
        self.provisioning_status = transient_for(&collection).to_string();
        self.pending_provisioning = Some(OwedProvisioning {
            due_at: now + OWED_TRANSITION_SPAN,
            reached: settled_for(&collection).to_string(),
        });
        self.lifecycle_provisioning_status = transient_for(&lifecycle).to_string();
        self.pending_lifecycle_provisioning = Some(OwedProvisioning {
            due_at: now + OWED_TRANSITION_SPAN,
            reached: settled_for(&lifecycle).to_string(),
        });
    }

    /// Record that the topic the save named is being verified: "Each save with Enabled
    /// true verifies the topic again after the call returns"
    /// (`InventoryExpiryNotification` doc), so the configuration reports
    /// `PENDING_VERIFICATION` and the outcome `reached` at the due instant.
    ///
    /// `reached` is `None` when nothing can confirm the topic at all, and then the
    /// verification simply stays pending: an outcome nothing reached is never reported.
    pub fn start_topic_verification(
        &mut self,
        reached: Option<(&str, Option<String>)>,
        now: SystemTime,
    ) {
        self.last_delivery_status = Some(StoredDeliveryStatus {
            status: DELIVERY_STATUS_PENDING_VERIFICATION.to_string(),
            updated_at: now,
            message: None,
        });
        self.pending_topic_verification =
            reached.map(|(reached, message)| OwedTopicVerification {
                due_at: now + OWED_TRANSITION_SPAN,
                reached: reached.to_string(),
                message,
            });
    }

    /// Forget any verification outcome: a save that turns notifications off has no topic
    /// to report one for.
    pub fn clear_topic_verification(&mut self) {
        self.last_delivery_status = None;
        self.pending_topic_verification = None;
    }

    /// Start the organization's plan on `tier`, which is not in effect until it falls
    /// due: "PENDING while a requested plan is not yet in effect, usually for a few
    /// seconds after PutInventoryConfiguration"
    /// (`InventoryTierConfiguration$Status` doc).
    pub fn start_plan(&mut self, tier: &str, now: SystemTime) {
        self.tier = Some(StoredTier {
            tier: tier.to_string(),
            status: INVENTORY_TIER_STATUS_PENDING.to_string(),
            pending_active: Some(now + OWED_TRANSITION_SPAN),
            scheduled_change: None,
        });
    }

    /// Schedule the plan to change to `tier` (or to END, when `tier` is `None`) at
    /// `effective_at`, leaving the plan in effect until then.
    pub fn schedule_plan_change(&mut self, tier: Option<String>, effective_at: SystemTime) {
        if let Some(plan) = self.tier.as_mut() {
            plan.scheduled_change = Some(ScheduledTierChange { tier, effective_at });
        }
    }

    /// The plan in effect, or `None` while the organization has none.
    pub fn tier_in_effect(&self) -> Option<&str> {
        self.tier.as_ref().map(|plan| plan.tier.as_str())
    }

    /// Whether a change to this configuration is still being set up, which is what makes
    /// another change a conflict.
    pub fn is_settling(&self) -> bool {
        self.pending_provisioning.is_some()
            || self.pending_lifecycle_provisioning.is_some()
            || self
                .tier
                .as_ref()
                .is_some_and(|plan| plan.pending_active.is_some())
    }

    /// Apply every transition the clock has already made due: the setup statuses, the
    /// topic verification outcome, the plan taking effect, and a scheduled plan change —
    /// including the END of the plan, which is when collection stops for a `DISABLED`
    /// call made while the organization had one.
    pub fn materialize_due(&mut self, now: SystemTime) {
        if let Some(owed) = self.pending_provisioning.take() {
            if now >= owed.due_at {
                self.provisioning_status = owed.reached;
            } else {
                self.pending_provisioning = Some(owed);
            }
        }
        if let Some(owed) = self.pending_lifecycle_provisioning.take() {
            if now >= owed.due_at {
                self.lifecycle_provisioning_status = owed.reached;
            } else {
                self.pending_lifecycle_provisioning = Some(owed);
            }
        }
        if let Some(owed) = self.pending_topic_verification.take() {
            if now >= owed.due_at {
                self.last_delivery_status = Some(StoredDeliveryStatus {
                    status: owed.reached,
                    updated_at: owed.due_at,
                    message: owed.message,
                });
            } else {
                self.pending_topic_verification = Some(owed);
            }
        }
        self.materialize_plan_due(now);
    }

    /// The plan's own owed transitions: a requested plan taking effect, and a scheduled
    /// change — a move to the lower plan, or the end of the plan, which also ends
    /// collection ("Collection stays on until then", `InventoryStatus$DISABLED` doc).
    fn materialize_plan_due(&mut self, now: SystemTime) {
        let Some(plan) = self.tier.as_mut() else {
            return;
        };
        if plan.pending_active.is_some_and(|due| now >= due) {
            plan.pending_active = None;
            plan.status = INVENTORY_TIER_STATUS_ACTIVE.to_string();
        }
        let Some(change) = plan
            .scheduled_change
            .as_ref()
            .filter(|change| now >= change.effective_at)
            .cloned()
        else {
            return;
        };
        match change.tier {
            Some(lower) => {
                plan.tier = lower;
                plan.status = INVENTORY_TIER_STATUS_ACTIVE.to_string();
                plan.pending_active = None;
                plan.scheduled_change = None;
            }
            // The plan ended, and with it the collection it was keeping on.
            None => {
                self.tier = None;
                self.settings.status = INVENTORY_STATUS_DISABLED.to_string();
                self.provisioning_status = PROVISIONING_STATUS_DISABLED.to_string();
                self.pending_provisioning = None;
                self.clear_topic_verification();
            }
        }
    }

    /// This record as the `InventoryConfiguration` every response carries.
    pub fn configuration(&self) -> InventoryConfiguration {
        InventoryConfiguration {
            regional_scope: RegionalScope {
                mode: self.settings.regional_scope.mode.clone(),
                regions: some_unless_empty(&self.settings.regional_scope.regions),
            },
            account_scope: AccountScope {
                mode: self.settings.account_scope.mode.clone(),
                organizational_unit_ids: some_unless_empty(
                    &self.settings.account_scope.organizational_unit_ids,
                ),
                account_ids: some_unless_empty(&self.settings.account_scope.account_ids),
            },
            data_retention_days: self.settings.data_retention_days,
            status: self.settings.status.clone(),
            provisioning_status: self.provisioning_status.clone(),
            provisioning_status_reason: None,
            home_region: self.home_region.clone(),
            lifecycle_management: LifecycleManagementConfiguration {
                status: self.settings.lifecycle_status.clone(),
                provisioning_status: self.lifecycle_provisioning_status.clone(),
                provisioning_status_reason: None,
            },
            expiry_notification: InventoryExpiryNotification {
                enabled: Some(self.settings.expiry_notification.enabled),
                channel: self.settings.expiry_notification.channel.clone(),
                topic_arn: self.settings.expiry_notification.topic_arn.clone(),
                lead_time_days: Some(self.settings.expiry_notification.lead_time_days),
                frequency: Some(self.settings.expiry_notification.frequency.clone()),
            },
            last_delivery_status: self.reported_delivery_status(),
            inventory_tier_configuration: self.tier.as_ref().map(|plan| {
                InventoryTierConfiguration {
                    tier: plan.tier.clone(),
                    status: plan.status.clone(),
                    scheduled_change: plan.scheduled_change.as_ref().map(|change| {
                        InventoryTierScheduledChange {
                            tier: change.tier.clone(),
                            effective_at: to_date_time(change.effective_at),
                        }
                    }),
                }
            }),
        }
    }

    /// `LastDeliveryStatus` as a read reports it: "Absent while inventory Status is
    /// DISABLED or notifications are off"
    /// (`InventoryConfiguration$LastDeliveryStatus` doc).
    fn reported_delivery_status(&self) -> Option<InventoryNotificationDeliveryStatus> {
        if self.settings.status != INVENTORY_STATUS_ENABLED
            || !self.settings.expiry_notification.enabled
        {
            return None;
        }
        self.last_delivery_status
            .as_ref()
            .map(|delivery| InventoryNotificationDeliveryStatus {
                status: delivery.status.clone(),
                updated_at: Some(to_date_time(delivery.updated_at)),
                message: delivery.message.clone(),
            })
    }
}

/// A list member as a response carries it: the list it holds, or absent when it holds
/// nothing — the same normalisation [`StoredAccountScope`] saves a scope under.
fn some_unless_empty(values: &[String]) -> Option<Vec<String>> {
    (!values.is_empty()).then(|| values.to_vec())
}

/// The provisioning status a save leaves while its setup runs.
fn transient_for(status: &str) -> &'static str {
    if status == INVENTORY_STATUS_ENABLED {
        PROVISIONING_STATUS_ENABLING
    } else {
        PROVISIONING_STATUS_DISABLING
    }
}

/// The provisioning status that setup settles at.
fn settled_for(status: &str) -> &'static str {
    if status == INVENTORY_STATUS_ENABLED {
        PROVISIONING_STATUS_ENABLED
    } else {
        PROVISIONING_STATUS_DISABLED
    }
}

/// Whether `candidate` is a HIGHER plan than `current`: ACM's two plans are ordered,
/// Essentials below Pro, and which way a plan change goes is what decides whether it
/// takes effect at once or is scheduled ("The first plan and a higher plan take effect
/// immediately. A lower plan takes effect at the end of the billing period",
/// `PutInventoryConfiguration` doc).
pub fn tier_is_higher(candidate: &str, current: &str) -> bool {
    candidate == INVENTORY_TIER_PRO && current == INVENTORY_TIER_ESSENTIALS
}

/// When a scheduled plan change takes effect: "the end of the billing period", which is
/// the end of the current calendar month — the period AWS bills an account over — read
/// off the clock in UTC.
pub fn end_of_billing_period(now: SystemTime) -> SystemTime {
    let since_epoch = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    let seconds = i64::try_from(since_epoch.as_secs()).unwrap_or(i64::MAX);
    let Ok(at) = ::time::OffsetDateTime::from_unix_timestamp(seconds) else {
        return now;
    };
    let month = at.month().next();
    let year = if month == ::time::Month::January {
        at.year() + 1
    } else {
        at.year()
    };
    let Ok(date) = ::time::Date::from_calendar_date(year, month, 1) else {
        return now;
    };
    let starts = date.midnight().assume_utc().unix_timestamp();
    match u64::try_from(starts) {
        Ok(starts) => SystemTime::UNIX_EPOCH + Duration::from_secs(starts),
        Err(_) => now,
    }
}

/// Whether the account holds the Amazon SNS topic `topic_arn` names, and `None` when
/// nothing here can say.
///
/// Whether a topic EXISTS is Amazon SNS's own fact, so it is read from that service's
/// store through the shared engine rather than assumed here — which is what makes the
/// verification outcome this service reports
/// (`InventoryConfiguration$LastDeliveryStatus`) a reading of real state. An engine that
/// carries no Amazon SNS store at all can confirm nothing, which is `None`: the caller
/// leaves the verification pending rather than reporting an outcome nothing reached.
pub fn notification_topic_is_held<Eng: Send + Sync + 'static>(
    engine: &Eng,
    topic_arn: &str,
) -> Option<bool> {
    let state =
        ::service_com_amazonaws_sns_amazonsimplenotificationservice::state::service_state(engine)?;
    let held = state.lock().topics.contains_key(topic_arn);
    Some(held)
}
