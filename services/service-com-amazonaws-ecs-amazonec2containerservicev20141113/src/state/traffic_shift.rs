// SPDX-License-Identifier: CC0-1.0

//! The TRAFFIC SHIFT an Amazon ECS deployment performs between the two target groups a
//! `loadBalancers` entry names: which group the revision being deployed fills, when the test
//! and the production listener rules are pointed at it, and when the revision it replaces is
//! scaled down.
//!
//! # The rule this module implements
//!
//! `DeploymentConfiguration$strategy` names the rollouts that shift traffic: "BLUE_GREEN - The
//! blue/green deployment strategy", `LINEAR` and `CANARY` beside it, as against the `ROLLING`
//! one that replaces a service's tasks in place. A rollout of one of those three is carried out
//! against the TWO target groups the blue/green settings of a load-balancer entry name
//! (`AdvancedConfiguration`: "Specify the alternate target group, listener rules, and IAM role
//! required for traffic shifting during blue/green deployments"), and
//! `ServiceDeployment$lifecycleStage` states what it does with them, stage by stage:
//!
//! * `SCALE_UP` — "the green service revision scales up to 100% and launches new tasks. The
//!   green service revision is not serving any traffic at this point", so the tasks of the
//!   revision being deployed are registered in the group production is NOT on — the alternate
//!   group, whichever of the two that is for this rollout;
//! * `TEST_TRAFFIC_SHIFT` — "the blue service revision handles 100% of the production traffic.
//!   The green service revision is migrating from 0% to 100% of test traffic", so the TEST
//!   listener rule is pointed at that group while the production rule stays where it is;
//! * `PRODUCTION_TRAFFIC_SHIFT` — "the green service revision is migrating from 0% to 100% of
//!   production traffic. For linear and canary deployments, this stage is invoked at every
//!   traffic shift step", so the PRODUCTION listener rule's forward weights step onto that
//!   group, in the steps the strategy's own configuration states;
//! * `CLEAN_UP` — "the blue service revision has completely scaled down to 0 running tasks.
//!   The green service revision is now the production service revision after this stage", so
//!   the tasks of the revision being replaced keep running until this stage and the group the
//!   green revision fills is the production group from it on.
//!
//! Which group is "blue" is therefore not a property of the configuration: it is wherever the
//! production traffic stands. The first rollout of a service shifts nothing — there is no
//! revision to shift from — so its tasks fill the group the production rule already forwards
//! to, and every rollout after it fills the other one and hands production over at its
//! production shift. Two successive rollouts of one service therefore alternate between the
//! entry's `targetGroupArn` and its `alternateTargetGroupArn`, which is what makes the second
//! of them a shift at all.
//!
//! # Where each half of it lives
//!
//! The groups and the rules are the state of the SERVICE ([`ServiceTrafficShift`], held on
//! [`ServiceRecord::traffic_shift`]), because they outlive the rollout that set them: which
//! group serves production is what the NEXT rollout shifts away from. The stages are the state
//! of the ROLLOUT ([`ShiftStage`], held on [`ServiceDeploymentRecord::pending_stages`]),
//! because they are what that one rollout travels through and what its lifecycle hooks pause.
//!
//! Each stage is reached one [`TRANSITION_SPAN`] after the one before it — stored as a due
//! instant and compared, never slept on — except that the rollout does not leave `SCALE_UP`
//! until the green task set is up and the load balancer has returned a healthy status for it,
//! which is what "scales up to 100% and launches new tasks" means and what makes the pause a
//! `POST_SCALE_UP` hook holds a pause with a bakeable green revision behind it.
//!
//! The listener rules belong to Elastic Load Balancing, so the shift of one is QUEUED here by
//! the pass that reached the stage and performed through that service's own writer seam
//! ([`::service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::shift_service_managed_traffic`])
//! with no guard of this store held — the one-directional, guard-free discipline every other
//! cross-store access of this service follows (see [`super::load_balancer_targets`]).

use super::*;

/// The `DeploymentStrategy` that deploys the new revision beside the old one and shifts the
/// traffic over in ONE step: "BLUE_GREEN - The blue/green deployment strategy".
pub const DEPLOYMENT_STRATEGY_BLUE_GREEN: &str = "BLUE_GREEN";

/// The one that shifts it in EQUAL steps, each of `LinearConfiguration$stepPercent`.
pub const DEPLOYMENT_STRATEGY_LINEAR: &str = "LINEAR";

/// The one that shifts `CanaryConfiguration$canaryPercent` of it first and the rest after.
pub const DEPLOYMENT_STRATEGY_CANARY: &str = "CANARY";

/// The `ServiceDeploymentLifecycleStage`s a traffic-shifting rollout travels through that no
/// lifecycle hook can be configured for, so they are named here rather than in
/// [`LIFECYCLE_HOOK_STAGE_ORDER`]: the scale-up of the green revision, the bake both revisions
/// run through after the production shift, and the scale-down of the blue one.
pub const LIFECYCLE_STAGE_SCALE_UP: &str = "SCALE_UP";
pub const LIFECYCLE_STAGE_BAKE_TIME: &str = "BAKE_TIME";
pub const LIFECYCLE_STAGE_CLEAN_UP: &str = "CLEAN_UP";

/// The whole of the production traffic, as a listener rule's forward weights state a share of
/// it: the weights of a forward's groups "are relative to one another"
/// (`TargetGroupTuple$Weight`), so a shift states the two shares out of this total and a group
/// at the whole of it receives every request.
pub const WHOLE_TRAFFIC_SHARE: i32 = 100;

/// Whether a rollout under `configuration` SHIFTS traffic between two target groups, rather
/// than replacing the service's tasks in place.
///
/// The three strategies that do are the ones `DeploymentStrategy` names beside
/// [`DEPLOYMENT_STRATEGY_ROLLING`]; a configuration that names no strategy at all has already
/// been defaulted to the rolling one ([`deployment_configuration`]), and is read as that one
/// here so the answer does not depend on which call stored the configuration.
pub fn shifts_traffic(configuration: &DeploymentConfiguration) -> bool {
    matches!(
        configuration.strategy.as_deref(),
        Some(DEPLOYMENT_STRATEGY_BLUE_GREEN)
            | Some(DEPLOYMENT_STRATEGY_LINEAR)
            | Some(DEPLOYMENT_STRATEGY_CANARY)
    )
}

/// The share of the production traffic the green revision holds after EACH step of a rollout
/// under `configuration`, in the order the steps are taken — the last of them always the whole
/// of it, because a rollout that ends leaves the production traffic on the revision it
/// deployed.
///
/// * `BLUE_GREEN` shifts in one step: the production traffic moves when the shift is made.
/// * `LINEAR` shifts `LinearConfiguration$stepPercent`, "the percentage of traffic to shift in
///   each step", at each step — so the shares are the multiples of that percentage up to the
///   whole.
/// * `CANARY` shifts `CanaryConfiguration$canaryPercent` first and the rest at the second
///   step, which is what makes it a canary: a small share is served by the new revision while
///   its bake time elapses.
///
/// A configuration that states no percentage for the strategy it names states no step short of
/// the whole, so the rollout shifts in one.
pub fn traffic_shift_steps(configuration: &DeploymentConfiguration) -> Vec<i32> {
    // A share SHORT of the whole, as a weight out of [`WHOLE_TRAFFIC_SHARE`]: a percentage the
    // configuration states below one whole share is still a step the strategy asked for, so it
    // takes the smallest share a weight can state rather than being dropped — a rollout that
    // answered SUCCESSFUL having made none of the steps its strategy states would be reporting a
    // shift nothing performed.
    let share = |percent: Option<f64>| -> Option<i32> {
        let percent = percent?;
        (percent > 0.0 && percent < f64::from(WHOLE_TRAFFIC_SHARE))
            .then(|| (percent.round() as i32).clamp(1, WHOLE_TRAFFIC_SHARE - 1))
    };
    match configuration.strategy.as_deref() {
        Some(DEPLOYMENT_STRATEGY_LINEAR) => {
            let Some(step) = configuration
                .linear_configuration
                .as_ref()
                .and_then(|linear| share(linear.step_percent))
            else {
                return vec![WHOLE_TRAFFIC_SHARE];
            };
            let mut shares = Vec::new();
            let mut held = 0;
            while held < WHOLE_TRAFFIC_SHARE {
                held = (held + step).min(WHOLE_TRAFFIC_SHARE);
                shares.push(held);
            }
            shares
        }
        Some(DEPLOYMENT_STRATEGY_CANARY) => configuration
            .canary_configuration
            .as_ref()
            .and_then(|canary| share(canary.canary_percent))
            .map_or_else(
                || vec![WHOLE_TRAFFIC_SHARE],
                |first| vec![first, WHOLE_TRAFFIC_SHARE],
            ),
        _ => vec![WHOLE_TRAFFIC_SHARE],
    }
}

/// ONE stage of a traffic-shifting rollout: the `ServiceDeploymentLifecycleStage` it is, what
/// the rollout DOES on reaching it, and the PAUSE hook its configuration put there.
#[derive(Debug, Clone)]
pub struct ShiftStage {
    /// The stage, as `ServiceDeploymentLifecycleStage` names it.
    pub stage: String,
    /// The share of the PRODUCTION traffic the green revision holds once this stage's shift
    /// has been made, and `None` for a stage that shifts no production traffic.
    pub production_share: Option<i32>,
    /// Whether the green revision serves the TEST traffic from this stage on.
    pub shifts_test_traffic: bool,
    /// Whether the revision being replaced is scaled down at this stage.
    pub cleans_up: bool,
    /// The PAUSE hook this rollout's configuration put at this stage, and `None` where it put
    /// none ([`lifecycle_hook_stops`]).
    pub hook: Option<LifecycleHookStop>,
}

/// The stages a traffic-shifting rollout under `configuration` travels through, in order.
///
/// The order is `ServiceDeployment$lifecycleStage`'s own, with the pre-shift pause and the
/// shift of each step repeated once per step: "For linear and canary deployments, this stage
/// is invoked before every traffic shift step" (`PRE_PRODUCTION_TRAFFIC_SHIFT`) and "this
/// stage is invoked at every traffic shift step" (`PRODUCTION_TRAFFIC_SHIFT`), so a rollout
/// that shifts in three steps pauses at a hook configured for either of them three times.
pub fn traffic_shift_stage_plan(configuration: &DeploymentConfiguration) -> Vec<ShiftStage> {
    let stops = lifecycle_hook_stops(configuration);
    let stage = |name: &str, production_share: Option<i32>, test: bool, clean: bool| ShiftStage {
        stage: name.to_string(),
        production_share,
        shifts_test_traffic: test,
        cleans_up: clean,
        hook: stops.iter().find(|stop| stop.stage == name).cloned(),
    };
    let mut plan = vec![
        stage(LIFECYCLE_HOOK_STAGE_ORDER[0], None, false, false),
        stage(LIFECYCLE_HOOK_STAGE_ORDER[1], None, false, false),
        stage(LIFECYCLE_STAGE_SCALE_UP, None, false, false),
        stage(LIFECYCLE_HOOK_STAGE_ORDER[2], None, false, false),
        stage(LIFECYCLE_STAGE_TEST_TRAFFIC_SHIFT, None, true, false),
        stage(LIFECYCLE_HOOK_STAGE_ORDER[4], None, false, false),
    ];
    for share in traffic_shift_steps(configuration) {
        plan.push(stage(LIFECYCLE_HOOK_STAGE_ORDER[5], None, false, false));
        plan.push(stage(LIFECYCLE_HOOK_STAGE_ORDER[6], Some(share), false, false));
    }
    plan.push(stage(LIFECYCLE_HOOK_STAGE_ORDER[7], None, false, false));
    plan.push(stage(LIFECYCLE_STAGE_BAKE_TIME, None, false, false));
    plan.push(stage(LIFECYCLE_STAGE_CLEAN_UP, None, false, true));
    plan
}

/// ONE `loadBalancers` entry's two target groups, as the rollout under way shifts between
/// them, and the listener rules that shift carries out.
#[derive(Debug, Clone)]
pub struct ShiftBinding {
    /// `LoadBalancer$targetGroupArn`, which identifies the ENTRY: the two groups swap roles
    /// from one rollout to the next, so this is what both of them are keyed by.
    pub primary_target_group_arn: String,
    /// The group the revision being REPLACED fills, which is the one production stood on when
    /// this rollout started.
    pub blue_target_group_arn: String,
    /// The group the revision being DEPLOYED fills — the other one.
    pub green_target_group_arn: String,
    /// `AdvancedConfiguration$productionListenerRule`, the rule (or listener) "for routing
    /// production traffic", and `None` for an entry that names none.
    pub production_listener_rule: Option<String>,
    /// `AdvancedConfiguration$testListenerRule`, the rule (or listener) for routing test
    /// traffic, and `None` for an entry that names none.
    pub test_listener_rule: Option<String>,
}

/// The traffic shift ONE service is in the middle of, or has last carried out.
///
/// Kept after the rollout that performed it ends, because it is what tells the tasks of the
/// two revisions apart for as long as both exist and what the NEXT rollout shifts away from
/// (see this module's header).
#[derive(Debug, Clone)]
pub struct ServiceTrafficShift {
    /// The `Deployment$id` of the rollout whose tasks fill the green groups, which is what
    /// every task of this service is read against
    /// ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::placement_target_group`]).
    pub deployment_id: String,
    /// One entry per `loadBalancers` entry carrying blue/green settings.
    pub bindings: Vec<ShiftBinding>,
    /// Whether the green revision serves the TEST traffic yet.
    pub test_shifted: bool,
    /// The share of the PRODUCTION traffic the green revision holds, which starts at none.
    pub production_share: i32,
    /// Whether the rollout has reached [`LIFECYCLE_STAGE_CLEAN_UP`], and so whether the
    /// revision being replaced may be scaled down.
    pub cleaned_up: bool,
}

impl ServiceTrafficShift {
    /// The two groups of the `loadBalancers` entry whose `targetGroupArn` is `primary`, and
    /// `None` for an entry this shift does not cover (one carrying no blue/green settings).
    pub fn binding(&self, primary: &str) -> Option<&ShiftBinding> {
        self.bindings
            .iter()
            .find(|binding| binding.primary_target_group_arn == primary)
    }

    /// The listener-rule shifts this shift's CURRENT shares come to: for each entry, the
    /// production rule distributing the production traffic between the two groups and the test
    /// rule sending all of the test traffic to the group the green revision fills.
    ///
    /// The shares are stated as two weights out of [`WHOLE_TRAFFIC_SHARE`], which is what a
    /// forward's own weights are relative to; an entry that names no rule for a path shifts
    /// nothing on it, since there is no rule for the shift to be carried out by.
    pub fn rule_shifts(&self) -> Vec<(String, Vec<(String, i32)>)> {
        let mut shifts = Vec::new();
        for binding in &self.bindings {
            let shares = |green: i32| {
                vec![
                    (
                        binding.blue_target_group_arn.clone(),
                        WHOLE_TRAFFIC_SHARE - green,
                    ),
                    (binding.green_target_group_arn.clone(), green),
                ]
            };
            if let Some(rule) = stated(&binding.production_listener_rule) {
                shifts.push((rule.to_string(), shares(self.production_share)));
            }
            if let Some(rule) = stated(&binding.test_listener_rule) {
                shifts.push((
                    rule.to_string(),
                    shares(if self.test_shifted {
                        WHOLE_TRAFFIC_SHARE
                    } else {
                        0
                    }),
                ));
            }
        }
        shifts
    }
}

// Whether a blue/green setting NAMES a resource at all is the reading the module that owns
// those members already makes (`super::blue_green_load_balancers::stated`): a member left out,
// or left blank, names none, and there is then nothing for a shift to be carried out by.

impl ServiceRecord {
    /// The target group the PRODUCTION traffic of the `loadBalancers` entry whose
    /// `targetGroupArn` is `primary` stands on.
    ///
    /// The entry's own group until a rollout has handed production over to the alternate one
    /// ([`LIFECYCLE_STAGE_CLEAN_UP`]), and whichever group the last such hand-over left it on
    /// from then on.
    pub fn production_target_group<'a>(&'a self, primary: &'a str) -> &'a str {
        self.production_target_groups
            .get(primary)
            .map_or(primary, String::as_str)
    }
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// Start the traffic shift the rollout `deployment_id` of `key`'s service performs, and
    /// answer whether it performs one.
    ///
    /// A rollout shifts traffic when its own configuration states one of the shifting
    /// strategies ([`shifts_traffic`]), the service binds a target group with blue/green
    /// settings to shift between, and the service HAS a revision to shift from — `replacing`,
    /// which is false for the first rollout of a service, whose tasks fill the group
    /// production already stands on.
    ///
    /// A rollout that shifts NOTHING takes the shift the rollout before it left off the
    /// service: its own tasks fill the group production stands on, which is where the last
    /// hand-over left it ([`ServiceRecord::production_target_group`]), and the task set it
    /// replaces is one the scheduler retires like any other.
    pub(super) fn start_traffic_shift(
        &mut self,
        key: &(String, String),
        deployment_id: &str,
        replacing: bool,
    ) -> bool {
        let Some(service) = self.services.get(key) else {
            return false;
        };
        if !replacing || !shifts_traffic(&service.deployment_configuration) {
            if let Some(service) = self.services.get_mut(key) {
                service.traffic_shift = None;
            }
            return false;
        }
        let bindings: Vec<ShiftBinding> = service
            .load_balancers
            .iter()
            .filter_map(|entry| {
                let primary = stated(&entry.target_group_arn)?;
                let advanced = entry.advanced_configuration.as_ref()?;
                let alternate = stated(&advanced.alternate_target_group_arn)?;
                let blue = service.production_target_group(primary);
                // The revision being deployed fills the group production is NOT on, which is
                // the entry's own group once a previous rollout handed production over to the
                // alternate one.
                let green = if blue == alternate { primary } else { alternate };
                Some(ShiftBinding {
                    primary_target_group_arn: primary.to_string(),
                    blue_target_group_arn: blue.to_string(),
                    green_target_group_arn: green.to_string(),
                    production_listener_rule: advanced.production_listener_rule.clone(),
                    test_listener_rule: advanced.test_listener_rule.clone(),
                })
            })
            .collect();
        if let Some(service) = self.services.get_mut(key) {
            service.traffic_shift = (!bindings.is_empty()).then(|| ServiceTrafficShift {
                deployment_id: deployment_id.to_string(),
                bindings,
                // Nothing has been shifted by a rollout that is only now starting.
                test_shifted: false,
                production_share: 0,
                cleaned_up: false,
            });
            return service.traffic_shift.is_some();
        }
        false
    }

    /// The target group the task `task` of `service` is registered in for the `loadBalancers`
    /// entry `binding`, and `None` for an entry that binds no target group at all.
    ///
    /// The group a task fills is its own REVISION's: the tasks of the rollout a shift is
    /// deploying fill the green group and the tasks of the revision it replaces stay in the
    /// blue one, which is what lets a caller verify the new revision through the alternate
    /// group while production is still served out of the other (see this module's header). A
    /// service with no shift on it registers every task in the group its production traffic
    /// stands on.
    pub(super) fn placement_target_group(
        &self,
        service: &ServiceRecord,
        task: &TaskRecord,
        binding: &LoadBalancer,
    ) -> Option<String> {
        let primary = stated(&binding.target_group_arn)?;
        let shifting = service
            .traffic_shift
            .as_ref()
            .and_then(|shift| Some((shift, shift.binding(primary)?)));
        let Some((shift, bound)) = shifting else {
            return Some(service.production_target_group(primary).to_string());
        };
        if task.started_by.as_deref() == Some(shift.deployment_id.as_str()) {
            Some(bound.green_target_group_arn.clone())
        } else {
            Some(bound.blue_target_group_arn.clone())
        }
    }

    /// Whether `service` still holds the task set a traffic shift has not scaled down yet.
    ///
    /// "CLEAN_UP - The stage when the blue service revision has completely scaled down to 0
    /// running tasks": the revision being replaced keeps running until that stage, which is
    /// the whole premise of a blue/green rollout — it is what production is served out of
    /// while the new revision is baked — so the scheduler retires none of its tasks before
    /// then ([`Self::scale_service`]).
    pub(super) fn holds_unshifted_task_set(&self, service: &ServiceRecord) -> bool {
        service
            .traffic_shift
            .as_ref()
            .is_some_and(|shift| !shift.cleaned_up)
    }

    /// Take off `key`'s service the traffic shift the rollout `deployment_id` started, and
    /// answer the listener-rule shifts that leaves owed: the shares it had moved put back on
    /// the revision the production traffic is served out of.
    ///
    /// What a rollback and a stop leave: the rollout that was shifting the traffic is over, so
    /// the revision it was deploying is one the scheduler now replaces like any other, and the
    /// test path stops serving a revision the service is no longer deploying. The production
    /// shares are put back rather than left where the shift had stepped them, because the
    /// revision they were being moved ONTO is the one going away.
    ///
    /// Nothing happens for a service whose shift another rollout started: a shift belongs to the
    /// rollout that began it.
    pub(super) fn undo_traffic_shift(
        &mut self,
        key: &(String, String),
        deployment_id: &str,
    ) -> Vec<(String, Vec<(String, i32)>)> {
        let Some(service) = self.services.get_mut(key) else {
            return Vec::new();
        };
        if service
            .traffic_shift
            .as_ref()
            .is_none_or(|shift| shift.deployment_id != deployment_id)
        {
            return Vec::new();
        }
        let Some(mut shift) = service.traffic_shift.take() else {
            return Vec::new();
        };
        shift.test_shifted = false;
        shift.production_share = 0;
        shift.rule_shifts()
    }

    /// Materialise the TRAFFIC-SHIFT stages the clock owes, as of `now`, and release the shift
    /// of a rollout that has ENDED without reaching its clean-up.
    ///
    /// Each stage was reached at this instant whether or not anybody called, so a reporting
    /// operation may run this — and each stage is entered at most once, because the plan entry
    /// is taken off with it. A rollout standing at a PAUSE hook enters no further stage until
    /// the action on that hook is taken ([`Self::resume_service_deployment`]), and one that is
    /// already ending — stopped, rolled back or finished — enters none at all.
    pub(super) fn advance_traffic_shifts(&mut self, now: SystemTime) {
        let arns: Vec<String> = self.service_deployments.keys().cloned().collect();
        for arn in arns {
            // A rollout that ENDED without reaching its clean-up — one a monitor failed, or one
            // whose service was left behind — shifts nothing further, so the shift it started is
            // over: the task set it was holding beside the one it was replacing is one the
            // scheduler now retires, and the shares it had moved go back
            // ([`Self::undo_traffic_shift`]). A stop and a rollback release their own, at the
            // instant they are asked for.
            let ended = self.service_deployments.get(&arn).and_then(|record| {
                record.is_in_terminal_status().then(|| {
                    (
                        (record.cluster_name.clone(), record.service_name.clone()),
                        record.deployment_id.clone(),
                    )
                })
            });
            if let Some((key, deployment_id)) = ended {
                let held = self
                    .services
                    .get(&key)
                    .and_then(|service| service.traffic_shift.as_ref())
                    .is_some_and(|shift| {
                        shift.deployment_id == deployment_id && !shift.cleaned_up
                    });
                if held {
                    let undone = self.undo_traffic_shift(&key, &deployment_id);
                    self.traffic_shift_rule_writes.extend(undone);
                }
                continue;
            }
            let due = self.service_deployments.get(&arn).is_some_and(|record| {
                !record.pending_stages.is_empty()
                    && !record.is_finished()
                    && !record.is_stopping()
                    && record.awaiting_hook().is_none()
                    && record.stage_due_at.is_some_and(|due| due <= now)
            });
            if !due {
                continue;
            }
            // The scale-up the rollout does not leave until the green task set is up and the
            // load balancer has returned a healthy status for it.
            if self.awaits_green_task_set(&arn) {
                continue;
            }
            self.enter_next_shift_stage(&arn, now);
        }
    }

    /// Whether the rollout `arn` records is still SCALING UP: whether the next stage it would
    /// enter is the one that follows [`LIFECYCLE_STAGE_SCALE_UP`] and the green task set it
    /// launched is not up and healthy yet.
    ///
    /// "SCALE_UP - The stage when the green service revision scales up to 100% and launches new
    /// tasks": a rollout that left this stage with its tasks still coming up would report a
    /// green revision nothing could be verified against, which is what the stages after it are
    /// for.
    fn awaits_green_task_set(&self, arn: &str) -> bool {
        let Some(record) = self.service_deployments.get(arn) else {
            return false;
        };
        if record
            .pending_stages
            .first()
            .is_none_or(|stage| stage.stage != LIFECYCLE_HOOK_STAGE_ORDER[2])
        {
            return false;
        }
        let Some(service) = self
            .services
            .get(&(record.cluster_name.clone(), record.service_name.clone()))
        else {
            return false;
        };
        let tally = self.deployment_tally(&service.cluster_name, &record.deployment_id);
        tally.running < service.desired_count
            || tally.pending > 0
            || self.rollout_awaits_target_health(service)
    }

    /// Enter the next stage of the rollout `arn` records: perform the shift that stage makes,
    /// and either pause at the hook configured there or arm the stage after it.
    fn enter_next_shift_stage(&mut self, arn: &str, now: SystemTime) {
        let Some(record) = self.service_deployments.get_mut(arn) else {
            return;
        };
        if record.pending_stages.is_empty() {
            return;
        }
        let stage = record.pending_stages.remove(0);
        let key = (record.cluster_name.clone(), record.service_name.clone());
        let last = record.pending_stages.is_empty();
        // The hook is MINTED only once the stage it belongs to has been reached, so an id is
        // never burned on a stage no rollout entered.
        let hook_id = stage
            .hook
            .is_some()
            .then(|| self.next_lifecycle_hook_id());
        // The shift this stage makes, applied to the service's own record and queued for the
        // service that owns the listener rules ([`Self::settle_traffic_shifts`]).
        let shifts = self.apply_shift_stage(&key, &stage);
        self.traffic_shift_rule_writes.extend(shifts);
        let Some(record) = self.service_deployments.get_mut(arn) else {
            return;
        };
        match (stage.hook, hook_id) {
            (Some(configured), Some(hook_id)) => {
                record.stage_due_at = None;
                record.lifecycle_hooks.push(LifecycleHookRecord {
                    hook_id,
                    stage: configured.stage,
                    status: LIFECYCLE_HOOK_AWAITING_ACTION.to_string(),
                    // "The number of minutes Amazon ECS waits for the lifecycle hook to
                    // complete before taking the timeout action", counted from the instant the
                    // rollout reached the stage.
                    expires_at: minutes_from(now, configured.timeout_minutes),
                    timeout_action: configured.timeout_action,
                    // Nobody has acted on a hook the rollout has only just reached.
                    taken_action: None,
                });
            }
            _ => {
                record.stage_due_at = (!last).then(|| now + TRANSITION_SPAN);
            }
        }
        if last {
            // The rollout has travelled through every stage: what is left is the end it
            // reaches, which the clock settles like every other
            // ([`Self::advance_service_deployments`]).
            record.complete_due_at = Some(now + TRANSITION_SPAN);
        }
    }

    /// Write onto `key`'s service the shift the stage `stage` makes, and answer the
    /// listener-rule shifts it leaves owed.
    fn apply_shift_stage(
        &mut self,
        key: &(String, String),
        stage: &ShiftStage,
    ) -> Vec<(String, Vec<(String, i32)>)> {
        let Some(service) = self.services.get_mut(key) else {
            return Vec::new();
        };
        let Some(shift) = service.traffic_shift.as_mut() else {
            return Vec::new();
        };
        if stage.shifts_test_traffic {
            shift.test_shifted = true;
        }
        if let Some(share) = stage.production_share {
            shift.production_share = share;
        }
        if stage.cleans_up {
            shift.cleaned_up = true;
        }
        let shifts = shift.rule_shifts();
        // "The green service revision is now the production service revision after this
        // stage": the group it fills is where the production traffic of each entry stands from
        // the clean-up on, which is what the NEXT rollout of this service shifts away from.
        if stage.cleans_up {
            let handed: Vec<(String, String)> = shift
                .bindings
                .iter()
                .map(|binding| {
                    (
                        binding.primary_target_group_arn.clone(),
                        binding.green_target_group_arn.clone(),
                    )
                })
                .collect();
            for (primary, green) in handed {
                service.production_target_groups.insert(primary, green);
            }
        }
        shifts
    }
}

/// Carry out the listener-rule shifts this account's rollouts have QUEUED, through the writer
/// seam of the service that owns those rules.
///
/// Called with NO guard of this store held, by the doors and the clock pump that settle the
/// load balancers a service binds ([`super::settle_load_balancer_targets`]): the shift was owed
/// by the stage the rollout reached, whether or not anybody called, so it is not the caller's
/// own write.
///
/// Nothing happens on an engine that holds no Elastic Load Balancing v2 store: there is then no
/// listener rule to shift and none Amazon ECS could have shifted.
pub fn settle_traffic_shifts<Eng: Send + Sync + 'static>(engine: &Eng) {
    let Some(state) = service_state(engine) else {
        return;
    };
    let shifts = ::std::mem::take(&mut state.lock().traffic_shift_rule_writes);
    for (rule, weights) in shifts {
        ::service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::shift_service_managed_traffic(
            engine, &rule, &weights,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{CanaryConfiguration, LinearConfiguration};

    /// A deployment configuration under `strategy`, with the percentage that strategy's own
    /// configuration states.
    fn configuration(strategy: &str, percent: Option<f64>) -> DeploymentConfiguration {
        DeploymentConfiguration {
            strategy: Some(strategy.to_string()),
            linear_configuration: (strategy == DEPLOYMENT_STRATEGY_LINEAR).then_some(
                LinearConfiguration {
                    step_percent: percent,
                    step_bake_time_in_minutes: None,
                },
            ),
            canary_configuration: (strategy == DEPLOYMENT_STRATEGY_CANARY).then_some(
                CanaryConfiguration {
                    canary_percent: percent,
                    canary_bake_time_in_minutes: None,
                },
            ),
            ..DeploymentConfiguration::default()
        }
    }

    /// RULE: a rollout shifts the production traffic in the steps its own strategy states, and
    /// the last step always leaves the whole of it on the revision being deployed.
    ///
    /// The rows span what the rule generalises over: the strategy, the percentage it states
    /// (none, a share that divides the whole, one that does not, the smallest and the largest
    /// the members admit) and the rolling strategy that shifts nothing.
    #[test]
    fn the_production_traffic_is_shifted_in_the_steps_the_strategy_states() {
        let rows: &[(&str, DeploymentConfiguration, Vec<i32>, bool)] = &[
            (
                "blue/green shifts in one step",
                configuration(DEPLOYMENT_STRATEGY_BLUE_GREEN, None),
                vec![100],
                true,
            ),
            (
                "linear in halves",
                configuration(DEPLOYMENT_STRATEGY_LINEAR, Some(50.0)),
                vec![50, 100],
                true,
            ),
            (
                "linear in tenths",
                configuration(DEPLOYMENT_STRATEGY_LINEAR, Some(10.0)),
                vec![10, 20, 30, 40, 50, 60, 70, 80, 90, 100],
                true,
            ),
            (
                "linear in a step that does not divide the whole",
                configuration(DEPLOYMENT_STRATEGY_LINEAR, Some(30.0)),
                vec![30, 60, 90, 100],
                true,
            ),
            (
                "linear at the whole",
                configuration(DEPLOYMENT_STRATEGY_LINEAR, Some(100.0)),
                vec![100],
                true,
            ),
            (
                "linear in a step smaller than one whole share",
                configuration(DEPLOYMENT_STRATEGY_LINEAR, Some(0.4)),
                (1..=100).collect(),
                true,
            ),
            (
                "linear stating no step",
                configuration(DEPLOYMENT_STRATEGY_LINEAR, None),
                vec![100],
                true,
            ),
            (
                "canary at a tenth",
                configuration(DEPLOYMENT_STRATEGY_CANARY, Some(10.0)),
                vec![10, 100],
                true,
            ),
            (
                "canary at the smallest share the member admits",
                configuration(DEPLOYMENT_STRATEGY_CANARY, Some(0.1)),
                vec![1, 100],
                true,
            ),
            (
                "canary stating no share",
                configuration(DEPLOYMENT_STRATEGY_CANARY, None),
                vec![100],
                true,
            ),
            (
                "the rolling strategy shifts nothing",
                configuration(DEPLOYMENT_STRATEGY_ROLLING, None),
                vec![100],
                false,
            ),
        ];
        for (case, held, expected, shifting) in rows {
            let steps = traffic_shift_steps(held);
            assert_eq!(
                &steps, expected,
                "case {case:?}: expected the steps {expected:?}, got {steps:?}"
            );
            let shifts = shifts_traffic(held);
            assert_eq!(
                shifts, *shifting,
                "case {case:?}: expected shifts_traffic {shifting}, got {shifts}"
            );
        }
    }

    /// RULE: the stage plan is the documented stage order, with the pre-shift pause and the
    /// shift repeated once per step, and only the test shift, the production shifts and the
    /// clean-up carry an action.
    #[test]
    fn the_stage_plan_repeats_the_shift_once_per_step() {
        let plan = traffic_shift_stage_plan(&configuration(DEPLOYMENT_STRATEGY_LINEAR, Some(50.0)));
        let stages: Vec<&str> = plan.iter().map(|stage| stage.stage.as_str()).collect();
        let expected = vec![
            "RECONCILE_SERVICE",
            "PRE_SCALE_UP",
            "SCALE_UP",
            "POST_SCALE_UP",
            "TEST_TRAFFIC_SHIFT",
            "POST_TEST_TRAFFIC_SHIFT",
            "PRE_PRODUCTION_TRAFFIC_SHIFT",
            "PRODUCTION_TRAFFIC_SHIFT",
            "PRE_PRODUCTION_TRAFFIC_SHIFT",
            "PRODUCTION_TRAFFIC_SHIFT",
            "POST_PRODUCTION_TRAFFIC_SHIFT",
            "BAKE_TIME",
            "CLEAN_UP",
        ];
        assert_eq!(
            stages, expected,
            "case \"a linear rollout in halves\": expected {expected:?}, got {stages:?}"
        );
        let shares: Vec<Option<i32>> = plan.iter().map(|stage| stage.production_share).collect();
        let expected_shares = vec![
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Some(50),
            None,
            Some(100),
            None,
            None,
            None,
        ];
        assert_eq!(
            shares, expected_shares,
            "case \"a linear rollout in halves\": expected the shares {expected_shares:?}, got \
             {shares:?}"
        );
        assert!(
            plan.iter().filter(|stage| stage.shifts_test_traffic).count() == 1
                && plan.iter().filter(|stage| stage.cleans_up).count() == 1,
            "case \"a linear rollout in halves\": exactly one stage shifts the test traffic and \
             one cleans up, got {plan:?}"
        );
    }

    /// RULE: the shift states the two shares of each path out of the whole, and names no rule
    /// a blue/green setting left out.
    ///
    /// One row of that table: what it is about, the entry's two groups and rules, whether the
    /// test traffic has been shifted, the production share held, and the shifts the two paths
    /// are left owed.
    type ShiftRow = (
        &'static str,
        ShiftBinding,
        bool,
        i32,
        Vec<(String, Vec<(String, i32)>)>,
    );

    #[test]
    fn the_rule_shifts_state_both_shares_of_every_configured_path() {        let binding = |production: Option<&str>, test: Option<&str>| ShiftBinding {
            primary_target_group_arn: "blue".to_string(),
            blue_target_group_arn: "blue".to_string(),
            green_target_group_arn: "green".to_string(),
            production_listener_rule: production.map(str::to_string),
            test_listener_rule: test.map(str::to_string),
        };
        let rows: &[ShiftRow] = &[
            (
                "nothing shifted yet",
                binding(Some("prod-rule"), Some("test-rule")),
                false,
                0,
                vec![
                    (
                        "prod-rule".to_string(),
                        vec![("blue".to_string(), 100), ("green".to_string(), 0)],
                    ),
                    (
                        "test-rule".to_string(),
                        vec![("blue".to_string(), 100), ("green".to_string(), 0)],
                    ),
                ],
            ),
            (
                "the test traffic on green, production still on blue",
                binding(Some("prod-rule"), Some("test-rule")),
                true,
                0,
                vec![
                    (
                        "prod-rule".to_string(),
                        vec![("blue".to_string(), 100), ("green".to_string(), 0)],
                    ),
                    (
                        "test-rule".to_string(),
                        vec![("blue".to_string(), 0), ("green".to_string(), 100)],
                    ),
                ],
            ),
            (
                "half the production traffic on green",
                binding(Some("prod-rule"), None),
                true,
                50,
                vec![(
                    "prod-rule".to_string(),
                    vec![("blue".to_string(), 50), ("green".to_string(), 50)],
                )],
            ),
            (
                "an entry naming no rule at all",
                binding(None, Some("   ")),
                true,
                100,
                Vec::new(),
            ),
        ];
        for (case, bound, test_shifted, production_share, expected) in rows {
            let shift = ServiceTrafficShift {
                deployment_id: "ecs-svc/1".to_string(),
                bindings: vec![bound.clone()],
                test_shifted: *test_shifted,
                production_share: *production_share,
                cleaned_up: false,
            };
            let shifts = shift.rule_shifts();
            assert_eq!(
                &shifts, expected,
                "case {case:?}: expected {expected:?}, got {shifts:?}"
            );
        }
    }
}
