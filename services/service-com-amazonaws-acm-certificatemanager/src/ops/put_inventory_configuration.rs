// SPDX-License-Identifier: CC0-1.0

//! @op PutInventoryConfiguration
//! IMPLEMENTED: saves the organization's Certificate inventory configuration into
//! [`crate::state`] — one record per organization
//! ([`crate::state::InventoryConfigurationRecord`]) — and returns it as stored, which is
//! what `GetInventoryConfiguration` reads back.
//!
//! The order this handler answers in is what a caller sees, so it is fixed: every refusal
//! about the REQUEST's own members is answered before any refusal about the organization's
//! stored state (`ConflictException`), and one `ValidationException` states EVERY such
//! clause together, in the order the input shape declares its members. A request whose
//! scope names no ids is refused for that, not for being the organization's first call.
//!
//! What the request decides, and what the clock does with it:
//!
//! * The scopes are saved as named, with an empty id list normalised away ("An empty list
//!   counts as absent", `AccountScope` doc). Each mode decides which of its lists the
//!   scope may carry: `INCLUDE` and `EXCLUDE` require the list they apply to, while
//!   `ALL_REGIONS` ("Regions must be absent") and `ALL_ACCOUNTS` ("AccountIds and
//!   OrganizationalUnitIds must be absent or empty") admit none.
//! * `DataRetentionDays` is NOT kept when omitted: a call without it saves
//!   [`crate::state::DEFAULT_DATA_RETENTION_DAYS`].
//! * `LifecycleManagement` IS kept when omitted. `Status` `DISABLED` turns Certificate
//!   actions off whatever the call names, and turning them on in the same call is refused.
//! * `ExpiryNotification` is kept when omitted, and otherwise saved with the members it
//!   left out on their documented defaults. With `Enabled` true the call "checks only the
//!   ARN" (`InventoryExpiryNotification` doc) and the topic is VERIFIED afterwards, which
//!   is read from Amazon SNS's own store
//!   ([`crate::state::notification_topic_is_held`]) and reported through
//!   `LastDeliveryStatus`; an engine that carries no Amazon SNS store confirms nothing, so
//!   the verification there stays pending rather than reporting an outcome.
//! * Setup continues after the call returns, so the configuration and Certificate actions
//!   are each left in their transient provisioning status and settle
//!   [`crate::state::OWED_TRANSITION_SPAN`] later — stored as a due instant, never slept
//!   on.
//! * `Status` `DISABLED` ends the organization's plan at the end of the billing period
//!   when it has one, leaving collection on and the configuration's `Status` `ENABLED`
//!   until then; without a plan it turns collection off at once.
//!
//! The caller is the account the presented credential speaks for, judged by this service's
//! IAM gate ([`crate::service::authorization`]). WHERE that account stands in an
//! organization is AWS Organizations' own record of it
//! ([`crate::service::inventory_scope`]), which is what the organization-scoped READ of
//! this configuration is served against. No call here is a registered delegated
//! administrator's — nothing in this emulator registers one — so the plan-change refusal
//! that only a delegated administrator can be answered is not reachable.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `PutInventoryConfiguration`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-acm-certificatemanager/smithy-model/com-amazonaws-acm-certificatemanager.json")
//! ```
//!
//! Sets the organization's configuration for Certificate inventory for organizations, and
//! returns it. The certificate inventory is the set of certificates observed in the
//! organization's accounts. The first call with Status ENABLED creates the configuration.
//! The Region of that call becomes the home Region, and later calls must be made there.
//! Setup in the organization's accounts continues after the call returns. To follow it,
//! read ProvisioningStatus with GetInventoryConfiguration. The caller must be the
//! organization's management account or its delegated administrator in AWS Organizations.
//! Otherwise, the operation returns AccessDeniedException. The first call starts the
//! organization's AWS Certificate Manager (ACM) plan (Essentials or Pro), so only the
//! management account can make it. A delegated administrator can make later calls as soon
//! as it is registered. The call does not require that AWS Organizations trusted access is
//! on, that all features are enabled in the organization, or that a delegated administrator
//! is registered. Setup requires them. If a requirement is not met,
//! GetInventoryConfiguration shows ProvisioningStatus FAILED, with a reason code and a
//! message. The operation returns ConflictException for these calls: - A first call with
//! Status DISABLED. - A call from a Region other than the home Region. - A call while a
//! previous change is still being set up, unless it repeats the stored configuration.
//! DataRetentionDays is not kept when you omit it. A call without it sets retention to 90
//! days, even if a different value is stored. LifecycleManagement turns Certificate actions
//! for organizations on or off. Certificate actions are the operations that act on
//! certificates and certificate authorities in the organization's member accounts. Omit
//! LifecycleManagement to keep the stored value. The first call can turn certificate
//! actions on, and no registered delegated administrator is needed. Status DISABLED also
//! turns certificate actions off. Turning them on while Status is DISABLED returns
//! ValidationException. To follow setup in the member accounts, read
//! LifecycleManagement.ProvisioningStatus with GetInventoryConfiguration.
//! ExpiryNotification sets certificate expiry notifications. Omit it to keep the stored
//! setting, or set Enabled to false to turn notifications off. With Enabled true, Channel
//! and TopicArn are required. The topic must be a standard (non-FIFO) Amazon SNS topic in
//! the management account and the home Region. It must also be in the partition of the
//! endpoint you call. Otherwise, the operation returns ValidationException. Each save with
//! Enabled true verifies the topic again after the call returns. To follow it, read
//! LastDeliveryStatus with GetInventoryConfiguration. A call that repeats the stored
//! configuration returns it, even while a previous change is still being set up. To retry a
//! failed setup, repeat the call with Status ENABLED after ProvisioningStatus is FAILED.
//! With ExpiryNotification Enabled true, a repeated call also verifies the topic …
//!
//! ## Input
//!
//! * `AccountScope` (AccountScope) **required** — The accounts to collect from.
//! * `DataRetentionDays` (Integer) — How many days inventory data is kept, 90 to 365. When
//!   omitted, retention is set to 90 days, even if a different value is stored.
//! * `ExpiryNotification` (InventoryExpiryNotification) — Certificate expiry notifications.
//!   Omit it to keep the stored setting. Set Enabled to false to turn notifications off.
//!   Members you leave out of ExpiryNotification take their defaults.
//! * `InventoryTier` (InventoryTier, one of: ESSENTIALS | PRO) — The organization's ACM plan:
//!   Essentials or Pro. This API calls the ACM plan the inventory tier. Omit it to keep the
//!   current plan. With Status ENABLED, this is the plan to subscribe to. While the
//!   organization has no plan, such as on the first call, a call with Status ENABLED must
//!   name one. Otherwise, it returns ValidationException. With Status DISABLED, it is
//!   ignored, and the plan ends at the end of the billing period. Only the organization's
//!   management account can start, change, or end the plan. A delegated administrator call
//!   that would do so returns AccessDeniedException, even when its IAM policy allows the
//!   action. PutInventoryConfiguration never returns the plan. A template or script that …
//! * `LifecycleManagement` (LifecycleManagement) — Turns Certificate actions for
//!   organizations on or off. Certificate actions are the operations that act on certificates
//!   and certificate authorities in the organization's member accounts, such as
//!   RenewMemberCertificate. Omit it to keep the stored value.
//! * `RegionalScope` (RegionalScope) **required** — The Regions to collect from.
//! * `Status` (InventoryStatus, one of: DISABLED | ENABLED) **required** — ENABLED turns
//!   collection on. DISABLED turns collection off and keeps an existing configuration. If the
//!   organization has an ACM plan, DISABLED instead ends the plan at the end of the billing
//!   period. Collection stays on until then, and the configuration's Status stays ENABLED. To
//!   see when the plan ends, read InventoryTierConfiguration.ScheduledChange with
//!   GetInventoryConfiguration. Certificate actions for organizations still turn off
//!   immediately. Without a plan, DISABLED turns collection off immediately. DISABLED cannot
//!   create the organization's first configuration.
//!
//! ## Output
//!
//! * `Configuration` (InventoryConfiguration) **required** — The configuration as stored.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — You do not have access required to perform this
//!   action.
//! * `ConflictException` (HTTP 400) — You are trying to update a resource or configuration
//!   that is already being created or updated. Wait for the previous operation to finish and
//!   try again.
//! * `InternalServerException` (HTTP 500) — The request processing has failed because of an
//!   unknown error, exception, or failure.
//! * `ThrottlingException` (HTTP 400) — The request was denied because it exceeded a quota.
//! * `ValidationException` (HTTP 400) — The supplied input failed to satisfy constraints of
//!   an Amazon Web Services service.

#[allow(unused_imports)]
use super::types::*;

use crate::state::{
    InventorySettings, StoredAccountScope, StoredExpiryNotification, StoredRegionalScope,
};

use ::std::time::SystemTime;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `PutInventoryConfigurationError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-acm-certificatemanager.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `PutInventoryConfigurationError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.acm#PutInventoryConfiguration")]
#[derive(Debug)]
pub enum PutInventoryConfigurationErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::put_inventory_configuration::PutInventoryConfigurationError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type PutInventoryConfigurationError = crate::scaffolded::Scaffolded<PutInventoryConfigurationErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<PutInventoryConfigurationErrorModeled> for PutInventoryConfigurationError {
    fn from(modeled: PutInventoryConfigurationErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `PutInventoryConfiguration` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct PutInventoryConfiguration<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> PutInventoryConfiguration<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for PutInventoryConfiguration<Eng>
{
    type Input = PutInventoryConfigurationInput;
    type Output = PutInventoryConfigurationOutput;
    type Error = PutInventoryConfigurationError;

    const NAME: &'static str = "PutInventoryConfiguration";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::PUT_INVENTORY_CONFIGURATION_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::PUT_INVENTORY_CONFIGURATION_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // Authorization comes FIRST: AWS decides it at the IAM layer, ahead of the
        // service acting, so a caller whose identity-based policies do not allow the
        // action is refused and nothing is written. The configuration names no resource
        // of its own, so it is judged against the resource IAM writes for such a request.
        crate::service::authorization::authorize(
            &*self.engine,
            ctx,
            Self::NAME,
            crate::service::authorization::ANY_RESOURCE,
        )
        .map_err(PutInventoryConfigurationErrorModeled::AccessDeniedException)?;

        // Unreachable in the assembled emulator (the engine is the shared store).
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(PutInventoryConfigurationErrorModeled::InternalServerException(
                InternalServerException {
                    message: Some(STORE_UNAVAILABLE.to_string()),
                },
            )
            .into());
        };

        let region = crate::state::request_region(ctx.parts());
        let now = SystemTime::now();
        let mut store = state.lock();

        // The crate-wide convention: apply whatever the clock already owes before this
        // call reads or writes the store.
        store.materialize_due(now);

        // What is stored, read off before anything is decided from it.
        let stored = store.inventory_configuration.as_ref();
        let home_region = stored.map_or_else(|| region.clone(), |held| held.home_region.clone());
        let stored_settings = stored.map(|held| held.settings.clone());
        let tier_in_effect = stored.and_then(|held| held.tier_in_effect().map(str::to_string));
        let plan_change_scheduled = stored.is_some_and(|held| {
            held.tier
                .as_ref()
                .is_some_and(|plan| plan.scheduled_change.is_some())
        });
        let settling = stored.is_some_and(crate::state::InventoryConfigurationRecord::is_settling);

        let settings =
            effective_settings(&input, stored_settings.as_ref(), tier_in_effect.as_deref());

        // EVERY fault in the request's own members, stated together and before any
        // judgement about what the organization has stored: a request that both names a
        // scope without ids and turns Certificate actions on with collection off is
        // refused for both, not for whichever was looked at first.
        let clauses = validation_clauses(&input, &settings, &home_region, tier_in_effect.as_deref());
        if !clauses.is_empty() {
            return Err(validation(clauses.join(CLAUSE_SEPARATOR)));
        }

        // "DISABLED cannot create the organization's first configuration"
        // (`InventoryStatus$DISABLED` doc).
        if stored_settings.is_none() && input.status == crate::state::INVENTORY_STATUS_DISABLED {
            return Err(conflict(FIRST_CALL_MUST_ENABLE.to_string()));
        }
        // "The Region of that call becomes the home Region, and later calls must be made
        // there" (`PutInventoryConfiguration` doc).
        if stored_settings.is_some() && region != home_region {
            return Err(conflict(format!(
                "The organization's Certificate inventory configuration is managed in \
                 {home_region}. Make this call in that Region."
            )));
        }
        // "A call that names the ending plan returns ConflictException. … A scheduled
        // downgrade cannot be taken back either. While one is scheduled, a call that names
        // the plan in effect returns ConflictException" (`PutInventoryConfiguration` doc):
        // a scheduled plan change cannot be taken back, so a call naming the plan it is
        // moving away from is refused rather than cancelling it.
        let names_plan_in_effect = input.status == crate::state::INVENTORY_STATUS_ENABLED
            && input.inventory_tier.as_deref() == tier_in_effect.as_deref();
        if plan_change_scheduled && names_plan_in_effect {
            return Err(conflict(SCHEDULED_PLAN_CHANGE_STANDS.to_string()));
        }

        // "A call that repeats the stored configuration returns it, even while a previous
        // change is still being set up." A repeat asks for no change at all — neither to
        // the saved settings nor to the plan — so nothing but the topic verification the
        // save itself owes is written.
        //
        // The plan is judged apart from the settings because a `DISABLED` call that ENDS
        // the plan leaves the saved settings alone ("Collection stays on until then, and
        // the configuration's Status stays ENABLED"): it changes the plan and nothing
        // else, so it is only a repeat once that end is already scheduled ("Repeating the
        // DISABLED call before then does not change the plan again").
        let plan_unchanged = if input.status == crate::state::INVENTORY_STATUS_DISABLED {
            tier_in_effect.is_none() || plan_change_scheduled
        } else {
            input.inventory_tier.is_none() || names_plan_in_effect
        };
        let repeats_stored = stored_settings.as_ref() == Some(&settings) && plan_unchanged;
        if !repeats_stored && settling {
            return Err(conflict(CHANGE_IN_PROGRESS.to_string()));
        }

        // Whether the named topic is one Amazon SNS holds, read from that service's own
        // store. Taken while this service's store is held, which is the lock order every
        // reader of another service's state in this crate takes. `None` is an engine that
        // carries no Amazon SNS store: nothing can confirm the topic, so the verification
        // stays pending rather than claiming an outcome nothing reached.
        let verifying_topic =
            settings.expiry_notification.enabled && settings.expiry_notification.topic_arn.is_some();
        let outcome = settings
            .expiry_notification
            .topic_arn
            .as_deref()
            .filter(|_| settings.expiry_notification.enabled)
            .and_then(|arn| {
                crate::state::notification_topic_is_held(&*self.engine, arn).map(|held| {
                    if held {
                        (crate::state::DELIVERY_STATUS_VERIFIED, None)
                    } else {
                        (
                            crate::state::DELIVERY_STATUS_VERIFICATION_FAILED,
                            Some(topic_not_found_message(arn)),
                        )
                    }
                })
            });

        if stored_settings.is_none() {
            store.inventory_configuration = Some(
                crate::state::InventoryConfigurationRecord::created(settings, region, now),
            );
        } else if !repeats_stored {
            if let Some(record) = store.inventory_configuration.as_mut() {
                record.save(settings, now);
            }
        }

        // Set just above when it was absent, so this resolves for every request that
        // reaches here.
        let Some(record) = store.inventory_configuration.as_mut() else {
            return Err(PutInventoryConfigurationErrorModeled::InternalServerException(
                InternalServerException {
                    message: Some(STORE_UNAVAILABLE.to_string()),
                },
            )
            .into());
        };

        if !repeats_stored {
            apply_plan(record, &input, tier_in_effect.as_deref(), now);
        }
        if verifying_topic {
            record.start_topic_verification(outcome, now);
        } else {
            record.clear_topic_verification();
        }

        Ok(PutInventoryConfigurationOutput {
            configuration: record.configuration(),
        })
    }
}

/// What the organization's plan becomes once this call is applied.
///
/// "With Status DISABLED, InventoryTier is ignored", and the plan instead ends at the end
/// of the billing period; with Status ENABLED the named plan is the plan to subscribe to,
/// a higher one taking effect at once and a lower one at the end of the billing period
/// (`PutInventoryConfiguration` doc).
fn apply_plan(
    record: &mut crate::state::InventoryConfigurationRecord,
    input: &PutInventoryConfigurationInput,
    tier_in_effect: Option<&str>,
    now: SystemTime,
) {
    if input.status == crate::state::INVENTORY_STATUS_DISABLED {
        // Without a plan there is nothing to end: collection went off at once instead.
        if tier_in_effect.is_some() {
            record.schedule_plan_change(None, crate::state::end_of_billing_period(now));
        }
        return;
    }
    let Some(named) = input.inventory_tier.as_deref() else {
        // "Omit it to keep the current plan", including any scheduled change to it.
        return;
    };
    match tier_in_effect {
        // The organization is subscribing to its first plan.
        None => record.start_plan(named, now),
        Some(current) if named == current => {}
        Some(current) if crate::state::tier_is_higher(named, current) => {
            record.start_plan(named, now);
        }
        // A lower plan takes effect at the end of the billing period, and replaces any
        // change already scheduled.
        Some(_) => record.schedule_plan_change(
            Some(named.to_string()),
            crate::state::end_of_billing_period(now),
        ),
    }
}

/// The configuration this call SAVES: the scopes it names, the retention it names or the
/// default, and the members it may leave to the stored configuration.
fn effective_settings(
    input: &PutInventoryConfigurationInput,
    stored: Option<&InventorySettings>,
    tier_in_effect: Option<&str>,
) -> InventorySettings {
    // "If the organization has an ACM plan, DISABLED instead ends the plan at the end of
    // the billing period. Collection stays on until then, and the configuration's Status
    // stays ENABLED" (`InventoryStatus$DISABLED` doc).
    let ends_plan_instead = input.status == crate::state::INVENTORY_STATUS_DISABLED
        && tier_in_effect.is_some();
    let status = if ends_plan_instead {
        crate::state::INVENTORY_STATUS_ENABLED
    } else {
        input.status.as_str()
    };
    // "Status DISABLED also turns certificate actions off", whatever the call names for
    // them; otherwise the call's own value, and the stored one when it names none.
    let lifecycle_status = if input.status == crate::state::INVENTORY_STATUS_DISABLED {
        crate::state::INVENTORY_STATUS_DISABLED.to_string()
    } else if let Some(requested) = input.lifecycle_management.as_ref() {
        requested.status.clone()
    } else {
        stored.map_or_else(
            || crate::state::INVENTORY_STATUS_DISABLED.to_string(),
            |held| held.lifecycle_status.clone(),
        )
    };
    InventorySettings {
        regional_scope: StoredRegionalScope {
            mode: input.regional_scope.mode.clone(),
            regions: input.regional_scope.regions.clone().unwrap_or_default(),
        },
        account_scope: StoredAccountScope {
            mode: input.account_scope.mode.clone(),
            organizational_unit_ids: input
                .account_scope
                .organizational_unit_ids
                .clone()
                .unwrap_or_default(),
            account_ids: input.account_scope.account_ids.clone().unwrap_or_default(),
        },
        // "DataRetentionDays is not kept when you omit it."
        data_retention_days: input
            .data_retention_days
            .unwrap_or(crate::state::DEFAULT_DATA_RETENTION_DAYS),
        status: status.to_string(),
        lifecycle_status,
        expiry_notification: match input.expiry_notification.as_ref() {
            // "Members you leave out of ExpiryNotification take their defaults."
            Some(requested) => StoredExpiryNotification {
                enabled: requested.enabled.unwrap_or(false),
                channel: requested.channel.clone(),
                topic_arn: requested.topic_arn.clone(),
                lead_time_days: requested
                    .lead_time_days
                    .unwrap_or(crate::state::DEFAULT_NOTIFICATION_LEAD_TIME_DAYS),
                frequency: requested
                    .frequency
                    .clone()
                    .unwrap_or_else(|| crate::state::DEFAULT_NOTIFICATION_FREQUENCY.to_string()),
            },
            // "Omit it to keep the stored setting."
            None => stored.map_or_else(StoredExpiryNotification::default, |held| {
                held.expiry_notification.clone()
            }),
        },
    }
}

/// Every fault in the request's own members, in the order the input shape declares them,
/// each stated as one clause. Empty for a request that carries none.
///
/// A `ValidationException` states all of them together — a request wrong in two ways is
/// refused for both — which is what [`CLAUSE_SEPARATOR`] joins.
///
/// Two of the clauses are judged against the SAVED configuration rather than the request
/// alone: where the notification topic has to be (its home Region), and the plan an
/// organization that has none must name. Both are still faults of the REQUEST, so they are
/// stated here with the rest.
fn validation_clauses(
    input: &PutInventoryConfigurationInput,
    settings: &InventorySettings,
    home_region: &str,
    tier_in_effect: Option<&str>,
) -> Vec<String> {
    let mut clauses = Vec::new();
    clauses.extend(regional_scope_refusal(&input.regional_scope));
    clauses.extend(account_scope_refusal(&input.account_scope));
    // "Turning them on while Status is DISABLED returns ValidationException."
    let turns_actions_on = input
        .lifecycle_management
        .as_ref()
        .is_some_and(|requested| requested.status == crate::state::INVENTORY_STATUS_ENABLED);
    if turns_actions_on && input.status == crate::state::INVENTORY_STATUS_DISABLED {
        clauses.push(LIFECYCLE_ON_WITH_INVENTORY_OFF.to_string());
    }
    clauses.extend(
        input
            .expiry_notification
            .as_ref()
            .map(notification_refusals)
            .unwrap_or_default(),
    );
    if settings.expiry_notification.enabled {
        clauses.extend(topic_placement_refusal(
            &settings.expiry_notification,
            home_region,
        ));
    }
    // "While the organization has no plan, such as on the first call, a call with Status
    // ENABLED must name one. Otherwise, it returns ValidationException."
    if input.status == crate::state::INVENTORY_STATUS_ENABLED
        && tier_in_effect.is_none()
        && input.inventory_tier.is_none()
    {
        clauses.push(TIER_REQUIRED.to_string());
    }
    clauses
}

/// "The Regions to include or exclude. Required when Mode is INCLUDE or EXCLUDE, and not
/// allowed when Mode is ALL_REGIONS" (`RegionalScope$Regions` doc). An empty list counts
/// as absent, as it does in the account scope.
fn regional_scope_refusal(scope: &RegionalScope) -> Option<String> {
    let named = scope
        .regions
        .as_ref()
        .is_some_and(|regions| !regions.is_empty());
    if crate::state::scope_mode_needs_members(&scope.mode) && !named {
        return Some(REGIONS_REQUIRED.to_string());
    }
    if scope.mode == crate::state::REGIONAL_SCOPE_MODE_ALL_REGIONS && named {
        return Some(REGIONS_NOT_ALLOWED.to_string());
    }
    None
}

/// "When Mode is INCLUDE or EXCLUDE, AccountIds or OrganizationalUnitIds must list at
/// least one ID. An empty list counts as absent" (`AccountScope` doc), and with
/// `ALL_ACCOUNTS` — "Collect from every account in the organization. AccountIds and
/// OrganizationalUnitIds must be absent or empty" (`AccountScopeMode$ALL_ACCOUNTS` doc) —
/// neither list may name an id, which is the same rule `ALL_REGIONS` states for `Regions`.
fn account_scope_refusal(scope: &AccountScope) -> Option<String> {
    let named = [
        scope.organizational_unit_ids.as_ref(),
        scope.account_ids.as_ref(),
    ]
    .into_iter()
    .flatten()
    .any(|ids| !ids.is_empty());
    if crate::state::scope_mode_needs_members(&scope.mode) {
        return (!named).then(|| ACCOUNT_IDS_REQUIRED.to_string());
    }
    if scope.mode == crate::state::ACCOUNT_SCOPE_MODE_ALL_ACCOUNTS && named {
        return Some(ACCOUNT_IDS_NOT_ALLOWED.to_string());
    }
    None
}

/// What the expiry notification the request names must satisfy on its own, in the order
/// the shape declares its members: with `Enabled` true the channel and the topic are
/// required, and the lead time must be one of the values ACM accepts whatever the modelled
/// range admits.
fn notification_refusals(notification: &InventoryExpiryNotification) -> Vec<String> {
    let mut clauses = Vec::new();
    if notification.enabled == Some(true) {
        if notification.channel.is_none() {
            clauses.push(CHANNEL_REQUIRED.to_string());
        }
        if notification.topic_arn.is_none() {
            clauses.push(TOPIC_ARN_REQUIRED.to_string());
        }
    }
    if let Some(days) = notification.lead_time_days {
        if !crate::state::NOTIFICATION_LEAD_TIME_DAYS.contains(&days) {
            clauses.push(LEAD_TIME_DAYS_SET.to_string());
        }
    }
    clauses
}

/// Where the notification topic has to be: "a standard (non-FIFO) Amazon SNS topic in the
/// management account and the home Region … in the partition of the endpoint you call"
/// (`PutInventoryConfiguration` doc). The ARN's own form is already refused by the
/// member's `@pattern` before this handler runs, so what is judged here is the topic it
/// names rather than the text.
fn topic_placement_refusal(
    notification: &StoredExpiryNotification,
    home_region: &str,
) -> Option<String> {
    let value = notification.topic_arn.as_deref()?;
    // The ONE ARN parse this tree keeps, which also decides the vendor: a value naming
    // another service's resource names no topic to publish to. The member's own
    // `@pattern` admits only an Amazon SNS ARN, so this is the total-parse fallback
    // rather than a second spelling of that bound.
    let Some(topic) = ::service_common::arn::parse_of(value, SNS_VENDOR) else {
        return Some(TOPIC_MUST_BE_SNS.to_string());
    };
    if topic.partition != EMULATED_PARTITION {
        return Some(TOPIC_PARTITION.to_string());
    }
    if topic.account != ::engine::emulator_account_id() {
        return Some(format!(
            "/ExpiryNotification/TopicArn: TopicArn must name a topic in the management account {}",
            ::engine::emulator_account_id()
        ));
    }
    if topic.region != home_region {
        return Some(format!(
            "/ExpiryNotification/TopicArn: TopicArn must name a topic in the home Region \
             {home_region}"
        ));
    }
    // A FIFO topic's name ends in `.fifo`, which is the one thing the member's pattern
    // admits that this operation does not.
    if topic.resource.ends_with(FIFO_TOPIC_SUFFIX) {
        return Some(TOPIC_MUST_BE_STANDARD.to_string());
    }
    None
}

/// The `VERIFICATION_FAILED` message: the topic the save named is not one the account
/// holds, so nothing can be delivered to it.
fn topic_not_found_message(topic_arn: &str) -> String {
    format!("Could not find Amazon SNS topic {topic_arn}.")
}

/// A refusal about the request's own members, as this operation's modelled
/// `ValidationException`.
fn validation(message: String) -> PutInventoryConfigurationError {
    PutInventoryConfigurationErrorModeled::ValidationException(ValidationException {
        message: Some(message),
    })
    .into()
}

/// A refusal about the organization's stored configuration, as this operation's modelled
/// `ConflictException`.
fn conflict(message: String) -> PutInventoryConfigurationError {
    PutInventoryConfigurationErrorModeled::ConflictException(ConflictException {
        message: Some(message),
    })
    .into()
}

/// What separates the clauses a `ValidationException` states together.
const CLAUSE_SEPARATOR: &str = "; ";

/// The ARN vendor every Amazon SNS topic carries, as this operation's `TopicArn` pattern
/// fixes it (`^arn:aws(-[a-z]+)*:sns:…`).
const SNS_VENDOR: &str = "sns";

/// How a refusal names a value that is no Amazon SNS topic ARN.
const TOPIC_MUST_BE_SNS: &str =
    "/ExpiryNotification/TopicArn: TopicArn must name an Amazon SNS topic";

/// The partition every ARN this emulator mints carries (`::engine::emulator_arn`), which
/// is therefore the partition of the endpoint a caller of this emulator calls.
const EMULATED_PARTITION: &str = "aws";

/// What a FIFO topic's name ends in, and a standard topic's never does.
const FIFO_TOPIC_SUFFIX: &str = ".fifo";

/// How a refusal names a required member of the regional scope.
const REGIONS_REQUIRED: &str =
    "/RegionalScope/Regions: Regions is required when Mode is INCLUDE or EXCLUDE";

/// How a refusal names a member the regional scope's mode does not admit.
const REGIONS_NOT_ALLOWED: &str =
    "/RegionalScope/Regions: Regions is not allowed when Mode is ALL_REGIONS";

/// How a refusal names the ids an account scope in `INCLUDE` or `EXCLUDE` must list.
const ACCOUNT_IDS_REQUIRED: &str =
    "/AccountScope: OrganizationalUnitIds or AccountIds is required when Mode is INCLUDE or EXCLUDE";

/// How a refusal names the ids an `ALL_ACCOUNTS` scope may not carry.
const ACCOUNT_IDS_NOT_ALLOWED: &str = "/AccountScope: OrganizationalUnitIds and AccountIds are \
                                      not allowed when Mode is ALL_ACCOUNTS";

/// How a refusal names Certificate actions being turned on by a call that turns
/// collection off.
const LIFECYCLE_ON_WITH_INVENTORY_OFF: &str =
    "/LifecycleManagement/Status: Lifecycle management can be ENABLED only while Status is ENABLED";

/// How a refusal names the channel a notification being turned on must carry.
const CHANNEL_REQUIRED: &str =
    "/ExpiryNotification/Channel: Channel is required when Enabled is true";

/// How a refusal names the topic a notification being turned on must carry.
const TOPIC_ARN_REQUIRED: &str =
    "/ExpiryNotification/TopicArn: TopicArn is required when Enabled is true";

/// How a refusal names the lead times ACM accepts.
const LEAD_TIME_DAYS_SET: &str =
    "/ExpiryNotification/LeadTimeDays: LeadTimeDays must be 7, 30, 60, or 90";

/// How a refusal names a topic outside the partition the caller reached.
const TOPIC_PARTITION: &str = "/ExpiryNotification/TopicArn: TopicArn must name a topic in the \
                               partition of the endpoint you call";

/// How a refusal names a FIFO topic.
const TOPIC_MUST_BE_STANDARD: &str = "/ExpiryNotification/TopicArn: TopicArn must name a standard \
                                      (non-FIFO) Amazon SNS topic";

/// How a refusal names the plan a first subscription must name.
const TIER_REQUIRED: &str =
    "/InventoryTier: InventoryTier is required when Status is ENABLED and the organization has no \
     ACM plan";

/// How the conflict refusing a first call with `Status` `DISABLED` is worded.
const FIRST_CALL_MUST_ENABLE: &str =
    "The organization has no Certificate inventory configuration. The first \
     PutInventoryConfiguration call must have Status ENABLED.";

/// How the conflict refusing a change made while the previous one is still being set up is
/// worded — the sentence this operation's `ConflictException` itself documents.
const CHANGE_IN_PROGRESS: &str =
    "You are trying to update a resource or configuration that is already being created or \
     updated. Wait for the previous operation to finish and try again.";

/// How the conflict refusing a call that would take a scheduled plan change back is
/// worded: "A call that names the ending plan returns ConflictException. … While one is
/// scheduled, a call that names the plan in effect returns ConflictException"
/// (`PutInventoryConfiguration` doc). The model documents no message text for
/// `ConflictException` beyond the shape's own sentence, which states a change still being
/// set up and not this condition, so this one states the documented rule instead.
const SCHEDULED_PLAN_CHANGE_STANDS: &str =
    "A change to the organization's ACM plan is already scheduled and cannot be taken back.";

/// The server fault for an engine carrying no store for this service.
const STORE_UNAVAILABLE: &str = "The Certificate inventory configuration store is unavailable.";
