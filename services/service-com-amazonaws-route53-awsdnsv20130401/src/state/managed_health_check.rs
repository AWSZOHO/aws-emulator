// SPDX-License-Identifier: CC0-1.0

//! The health check another emulated service creates for a resource of its own, and whose
//! status THAT service reports.
//!
//! `HealthCheck$LinkedService` is "if the health check was created by another service, the
//! service that created the health check", so a health check is not always the account's
//! own: a service that keeps its resources' availability itself creates one per resource and
//! points the record sets it publishes at it, which is how a resource it reports unhealthy
//! leaves the DNS answer ([`crate::state::health_check::StoredHealthCheck::reported_healthy`]
//! reads the reported status, and `ResourceRecordSet$HealthCheckId` is honoured "only when
//! the status of a health check is healthy").
//!
//! Nothing here PROBES: the managing service is the only thing that assesses such a check —
//! it holds the status it was told about — so the check carries no periodic evaluation of
//! this service's own and publishes no probe observations.
//!
//! LOCK ORDER: only this store's lock is taken, and only for the one read or write, so the
//! managing service holds no lock of its own while it runs.

use std::collections::BTreeMap;

use crate::ops::types::{HealthCheckConfig, LinkedService};
use crate::state::health_check::StoredHealthCheck;
use crate::state::{now_millis, FIRST_HEALTH_CHECK_VERSION, MAX_HEALTH_CHECKS};

/// The `HealthCheckConfig$Type` of a health check nothing probes.
///
/// `CALCULATED` is the one type the model gives that reaches no endpoint, reads no alarm and
/// follows no routing control — "adds up the number of health checks that Route 53 health
/// checkers consider to be healthy" — so it is the type a check whose status arrives from
/// elsewhere carries, rather than an endpoint type naming an endpoint nothing would probe.
const MANAGED_HEALTH_CHECK_TYPE: &str = "CALCULATED";

/// Create a health check that `service_principal` manages for the resource `description`
/// names, starting out at `healthy`, and answer the id this store minted for it.
///
/// `None` when nothing was created: an engine carrying no store of this service, or an
/// account already holding as many health checks as it may
/// ([`MAX_HEALTH_CHECKS`], the bound every creator of a health check holds to).
pub fn create_managed_health_check<Eng: Send + Sync + 'static>(
    engine: &Eng,
    caller_reference: &str,
    service_principal: &str,
    description: &str,
    healthy: bool,
) -> Option<String> {
    let state = crate::state::service_state(engine)?;
    let mut store = state.lock();
    if store.health_checks.len() >= MAX_HEALTH_CHECKS {
        return None;
    }
    let id = store.mint_health_check_id();
    store.health_checks.insert(
        id.clone(),
        StoredHealthCheck {
            id: id.clone(),
            caller_reference: caller_reference.to_string(),
            config: HealthCheckConfig {
                r#type: MANAGED_HEALTH_CHECK_TYPE.to_string(),
                ..HealthCheckConfig::default()
            },
            version: FIRST_HEALTH_CHECK_VERSION,
            created_at_millis: now_millis(),
            tags: BTreeMap::new(),
            // Route 53 assesses nothing here: the managing service reports the status.
            evaluation: None,
            last_probe: None,
            linked_service: Some(LinkedService {
                service_principal: Some(service_principal.to_string()),
                description: Some(description.to_string()),
            }),
            service_reported_healthy: Some(healthy),
            // The configuration names no CloudWatch alarm, so there is no copy of one to
            // carry.
            monitored_alarm: None,
        },
    );
    Some(id)
}

/// Report `healthy` as the status of the health check `id`, and answer whether it was
/// recorded.
///
/// For the MANAGING service alone: `false` when no health check is stored under that id or
/// another service manages it, in which case nothing is written — one service can never
/// report another's health check, and a check Route 53 assesses itself is never overridden.
pub fn report_managed_health_check<Eng: Send + Sync + 'static>(
    engine: &Eng,
    id: &str,
    service_principal: &str,
    healthy: bool,
) -> bool {
    let Some(state) = crate::state::service_state(engine) else {
        return false;
    };
    let mut store = state.lock();
    let Some(health_check) = store.health_checks.get_mut(id) else {
        return false;
    };
    if !managed_by(health_check, service_principal) {
        return false;
    }
    health_check.service_reported_healthy = Some(healthy);
    true
}

/// Delete the health check `id` that `service_principal` manages, so it goes away with the
/// resource it was created for, and answer whether one was removed.
///
/// For the MANAGING service alone, under the rule
/// [`report_managed_health_check`] states.
pub fn delete_managed_health_check<Eng: Send + Sync + 'static>(
    engine: &Eng,
    id: &str,
    service_principal: &str,
) -> bool {
    let Some(state) = crate::state::service_state(engine) else {
        return false;
    };
    let mut store = state.lock();
    if !store
        .health_checks
        .get(id)
        .is_some_and(|health_check| managed_by(health_check, service_principal))
    {
        return false;
    }
    store.health_checks.remove(id).is_some()
}

/// Whether `service_principal` is the service that created and manages `health_check`.
fn managed_by(health_check: &StoredHealthCheck, service_principal: &str) -> bool {
    health_check
        .linked_service
        .as_ref()
        .and_then(|linked| linked.service_principal.as_deref())
        .is_some_and(|principal| principal == service_principal)
}
