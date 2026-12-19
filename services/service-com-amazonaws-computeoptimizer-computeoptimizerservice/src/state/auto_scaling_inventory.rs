// SPDX-License-Identifier: CC0-1.0

//! The Auto Scaling groups Compute Optimizer has analysed FOR AN ACCOUNT.
//!
//! Compute Optimizer "generates recommendations for Amazon EC2 Auto Scaling groups that meet a
//! specific set of requirements", and a group is a resource Amazon EC2 Auto Scaling owns: WHICH
//! groups this endpoint analyses is that service's own inventory and nothing else, so a group
//! the account created has a recommendation to report, a group it never created has none, and
//! an account that runs no group at all reads the empty list. What each group RUNS — its size
//! parameters, the instance types its launch source names and the instances it holds — is read
//! from that store too; what one of those instance types provides and what an hour of it costs
//! is the Amazon EC2 catalog's ([`super::ec2_inventory`], the one basis every instance hour of
//! this service is priced on); and the utilization is what was published for the instances the
//! group runs.
//!
//! The same shape as the other inventory analyses of this service: the Amazon EC2 instance
//! analysis reads the Amazon EC2 inventory and the `AWS/EC2` series
//! ([`super::ec2_inventory`]), the Amazon EBS analysis the volumes of that same store
//! ([`super::ebs_inventory`]), the Amazon ECS analysis the ECS inventory
//! ([`super::ecs_analysis`]), the database analysis the Amazon RDS inventory
//! ([`super::rds_inventory`]) and the Lambda analysis the AWS Lambda inventory
//! ([`super::lambda_inventory`]).
//!
//! [`analysed_auto_scaling_groups`] is the ONE selection every Auto Scaling group surface of
//! this service reads — the recommendation reader, the summary that counts those rows, the
//! export of the same rows and the idle analysis of a group — so no two of them can disagree
//! about which groups the account has an analysis for. What is DERIVED from one group's
//! analysis lives in [`super::auto_scaling_groups`].
//!
//! Reads only: the Auto Scaling inventory, the Amazon EC2 inventory and the CloudWatch series
//! are other services' state, and nothing here writes to any of them, nor to this service's own
//! store. Each store is read under its OWN lock, taken and released in turn, so no two of them
//! are ever held at once — this service's store included, which the caller copies what the
//! analysis needs out of before it calls ([`AnalysisInputs`]); and the sweep is bounded by
//! [`MAX_ANALYSED_AUTO_SCALING_GROUPS`] groups and by [`MAX_ANALYSED_GROUP_INSTANCES`] members
//! of each, so no number of groups or instances another service's store holds can size the
//! work one request does.

use super::*;

use ::service_com_amazonaws_autoscaling_autoscaling_2011_01_01 as autoscaling;
use ::service_com_amazonaws_ec2_amazonec2 as ec2;

use crate::ops::types::ALLOCATION_STRATEGY_VALUES;

/// How many Auto Scaling groups ONE analysis builds a row for, whatever the Auto Scaling
/// inventory holds: the ceiling of the sweep itself, so the work behind a read is bounded by a
/// number THIS service states rather than by how many groups a caller created.
///
/// Stated as a multiple of the largest page any reader of this service hands out
/// ([`MAX_PAGE_SIZE`]) rather than as a figure of its own, so the bound can never cut a page
/// short — the same bound the Amazon EC2 instance sweep of this service takes
/// ([`MAX_ANALYSED_INSTANCES`]).
pub const MAX_ANALYSED_AUTO_SCALING_GROUPS: usize = 2 * MAX_PAGE_SIZE;

/// How many of ONE group's instances an analysis reads, for the same reason: a caller can
/// launch instances into a group without this service stating how many, so what one read folds
/// per group is bounded here.
pub const MAX_ANALYSED_GROUP_INSTANCES: usize = DEFAULT_PAGE_SIZE;

/// The `AllocationStrategy` values this API reports
/// (`crate::ops::types::ALLOCATION_STRATEGY_VALUES`).
pub const ALLOCATION_STRATEGY_PRIORITIZED: &str = "Prioritized";
/// See [`ALLOCATION_STRATEGY_PRIORITIZED`].
pub const ALLOCATION_STRATEGY_LOWEST_PRICE: &str = "LowestPrice";

/// Amazon EC2 Auto Scaling's own spelling of an allocation strategy paired with the
/// `AllocationStrategy` value this API reports it as.
///
/// The spellings are the ones that service accepts for the On-Demand half of a mixed instances
/// policy's distribution (`autoscaling::state::group_configuration` states the set). A strategy
/// only a SPOT distribution can run under — capacity-optimized and its price-capacity variants
/// — is one this enum names no value for, so a group running it is reported with no allocation
/// strategy rather than with a value the model does not declare.
const ALLOCATION_STRATEGIES: &[(&str, &str)] = &[
    ("prioritized", ALLOCATION_STRATEGY_PRIORITIZED),
    ("lowest-price", ALLOCATION_STRATEGY_LOWEST_PRICE),
];

/// The analysed Auto Scaling groups of one account at the endpoint of `region`, in group-name
/// order — the order every reader reports and pages them in, so a page boundary is stable
/// across calls.
///
/// A group becomes an analysed resource only once the analysis has something to compute from,
/// which is the "specific set of requirements" Compute Optimizer documents for one: the account
/// is enrolled and the analysis its enrollment started is due
/// ([`Enrollment::analysis_visible`], the gate every reader of this service applies), Amazon
/// EC2 Auto Scaling still holds the group in this endpoint's Region, the instance type its
/// launches produce is one the Amazon EC2 catalog publishes a capacity for, and CPU utilization
/// was published for at least one of the instances the group runs inside the look-back window —
/// the series an instance type is sized against, and so the one the analysis cannot do without.
/// A group that fails any of those is absent from the answer — the state of every group of a
/// freshly enrolled account, which Compute Optimizer has accumulated no metric history for yet
/// — rather than reported with an invented finding.
///
/// Three bounded passes, each under ONE store's lock: WHICH groups this endpoint analyses and
/// what each is configured to run is snapshotted from the Auto Scaling store, what Amazon EC2
/// holds about the instances they run is read from the Amazon EC2 store, and what was published
/// for those instances is read from the metric store. What this service itself holds for the
/// account was copied out of its store before the call ([`AnalysisInputs`]), so none of those
/// locks is taken while this service's own is held.
pub fn analysed_auto_scaling_groups<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &AnalysisInputs,
    region: &str,
    account_id: &str,
    now: f64,
) -> Vec<AnalyzedAutoScalingGroup> {
    debug_assert!(
        ALLOCATION_STRATEGIES
            .iter()
            .all(|(_, reported)| ALLOCATION_STRATEGY_VALUES.contains(reported)),
        "a group's allocation strategy may only be reported as a modelled AllocationStrategy"
    );
    // The gate every recommendation reader applies, ahead of any inventory read: an account
    // that never opted in, one that opted out and one that has just opted in hold no analysis
    // at all, whatever their inventory holds.
    if !store.enrollment.analysis_visible() {
        return Vec::new();
    }
    // The inventory holds the resources of the ONE account this emulator presents
    // ([`engine::emulator_account_id`]), so an account the request named that is not it — a
    // member account of the organization this service records — owns no group here and has no
    // inventory swept on its behalf.
    if account_id != ::engine::emulator_account_id() {
        return Vec::new();
    }
    // An emulator that does not hold the Auto Scaling inventory, or the metric store the
    // analysis reads, has no group to analyse — the same answer as an account that runs none —
    // rather than a recommendation computed from an input nothing provided.
    let (Some(inventory), Some(observations)) = (
        autoscaling::state::service_state(engine),
        cloudwatch::state::service_state(engine),
    ) else {
        return Vec::new();
    };
    // Pass one, under the Auto Scaling store's lock alone: the groups of this Region and what
    // each of them is configured to run. The lock is released before anything else is read.
    let mut candidates = analysed_candidates(&inventory.lock(), region);
    // Pass two, under the Amazon EC2 store's lock alone: what that service holds about the
    // instances those groups run — the guests whose applications a workload type is inferred
    // from, and the image whose platform prices their hour.
    if let Some(instances) = ec2::state::service_state(engine) {
        let instances = instances.lock();
        for candidate in &mut candidates {
            read_group_instances(&instances, candidate);
        }
    }
    // Pass three, under the metric store's lock alone: what was published for them.
    let observations = observations.lock();
    candidates
        .into_iter()
        .filter_map(|candidate| {
            observed_group(store, &observations, candidate, region, account_id, now)
        })
        .collect()
}

/// Whether the Amazon EC2 instance `arn` names is PART OF an Auto Scaling group.
///
/// Which instances a group holds is Amazon EC2 Auto Scaling's own record, so membership is read
/// from the store that OWNS a group rather than from anything this service keeps — the same
/// inventory the group analysis above reads. An instance is part of a group for as long as the
/// group still holds it: one on its way out — terminating, detaching or detached — has left the
/// group and stands alone again, while one parked in `Standby` is still the group's, which is
/// why the group launches a replacement for it (`autoscaling::state::StoredInstance`). A group's
/// instances run in the group's own Region (`autoscaling::state::StoredGroup::region`), so only
/// the groups of the Region the ARN names can hold the instance it names, and only this
/// account's groups hold instances here at all ([`is_foreign_account`]).
///
/// `false` for an ARN that names no Amazon EC2 instance — an Auto Scaling group's own ARN, say —
/// and for an emulator that holds no Auto Scaling inventory: neither names an instance a group
/// holds. The walk takes the Auto Scaling store's lock alone, and releases it before returning,
/// so it is a read a caller can take before locking this service's own store; it is bounded by
/// the groups that store will hold (`autoscaling::state::MAX_GROUPS`).
pub fn instance_in_auto_scaling_group<Eng: Send + Sync + 'static>(engine: &Eng, arn: &str) -> bool {
    let Some(instance) = parse_instance_arn(arn) else {
        return false;
    };
    if is_foreign_account(instance.account_id) {
        return false;
    }
    let Some(inventory) = autoscaling::state::service_state(engine) else {
        return false;
    };
    let inventory = inventory.lock();
    inventory.groups.values().any(|group| {
        group.region == instance.region
            && group.instances.iter().any(|member| {
                member.instance_id == instance.instance_id && !member.is_leaving_group()
            })
    })
}

/// One Auto Scaling group this endpoint analyses, as the Auto Scaling inventory describes it:
/// the parts of the record the analysis reads, taken while that store's lock is held so the
/// lock is not held while anything else is read.
#[derive(Debug, Clone)]
struct AnalysedGroupCandidate {
    /// The group's own id — the identifier segment of the ARN Amazon EC2 Auto Scaling minted
    /// for it ([`group_id_of`]), so the group this analysis reports and the group that service
    /// reports are named by ONE identity.
    group_id: String,
    /// The group's name.
    name: String,
    /// The instance types the group's launches produce ([`configured_instance_types`]).
    instance_types: Vec<String>,
    /// The `AllocationStrategy` the group spreads its launches with
    /// ([`allocation_strategy`]).
    allocation_strategy: Option<String>,
    /// The group's size parameters, as Amazon EC2 Auto Scaling holds them.
    desired_capacity: i32,
    /// See [`Self::desired_capacity`].
    min_size: i32,
    /// See [`Self::desired_capacity`].
    max_size: i32,
    /// The instances that count towards the group's capacity, by id: the ones whose published
    /// utilization is the workload this group was observed running.
    members: Vec<String>,
    /// Whether the hour of this group's instances carries a Windows licence premium, which is
    /// the basis a candidate type's hour is priced on too. Read in pass two.
    windows_licence: bool,
    /// The `InferredWorkloadType`s the applications in the group's instances give it. Read in
    /// pass two.
    inferred_workload_types: Vec<String>,
}

/// The groups of `region` this analysis builds a row for, in group-name order, up to
/// [`MAX_ANALYSED_AUTO_SCALING_GROUPS`].
///
/// Amazon EC2 Auto Scaling holds its groups keyed by name, so the sweep walks them in that
/// order and stops once it holds the ceiling: a group past it costs one comparison rather than
/// a row, so neither the rows nor the allocation behind them grows with the inventory.
fn analysed_candidates(
    inventory: &autoscaling::state::ComAmazonawsAutoscalingAutoscaling20110101State,
    region: &str,
) -> Vec<AnalysedGroupCandidate> {
    let mut candidates: Vec<AnalysedGroupCandidate> = Vec::new();
    for group in inventory.groups.values() {
        // Compute Optimizer is REGIONAL: the groups this endpoint analyses are the ones of its
        // own Region, which for a group is the Region it was created in and the one the
        // instances it launches run in (`autoscaling::state::StoredGroup::region`).
        if group.region != region {
            continue;
        }
        if candidates.len() >= MAX_ANALYSED_AUTO_SCALING_GROUPS {
            break;
        }
        let Some(group_id) = group_id_of(&group.arn) else {
            continue;
        };
        candidates.push(AnalysedGroupCandidate {
            group_id,
            name: group.name.clone(),
            instance_types: configured_instance_types(group),
            allocation_strategy: allocation_strategy(group),
            desired_capacity: group.desired_capacity,
            min_size: group.min_size,
            max_size: group.max_size,
            members: group
                .active_instances()
                .take(MAX_ANALYSED_GROUP_INSTANCES)
                .map(|instance| instance.instance_id.clone())
                .collect(),
            windows_licence: false,
            inferred_workload_types: Vec::new(),
        });
    }
    candidates
}

/// The group's own id, read off the ARN Amazon EC2 Auto Scaling minted for it: the identifier
/// segment of
/// `arn:aws:autoscaling:{region}:{account}:autoScalingGroup:{id}:autoScalingGroupName/{name}`
/// (`autoscaling::state::group_arn`, the one place that ARN is built).
///
/// `None` for an ARN of any other shape, which names no group this analysis could report under
/// an ARN of its own.
fn group_id_of(arn: &str) -> Option<String> {
    let mut fields = arn.split(':');
    let id = fields.nth(6)?;
    (!id.is_empty() && fields.next().is_some()).then(|| id.to_string())
}

/// The instance types ONE launch of `group` produces, each once.
///
/// What a group runs is stated by its launch source: the types the overrides of its mixed
/// instances policy name (`autoscaling::state::declared_instance_types`), which is what makes a
/// group a MIXED one — "list the instance types within an EC2 Auto Scaling group that has mixed
/// instance types" (`AutoScalingGroupConfiguration$mixedInstanceTypes`). A group whose launch
/// source names none leaves the type to its launch template or its launch configuration, which
/// are other records; what such a group actually runs is then read off the instances it holds,
/// and off the type its attribute-based selection came to
/// (`autoscaling::state::StoredGroup::launch_instance_type`) for a group that holds none yet.
fn configured_instance_types(group: &autoscaling::state::StoredGroup) -> Vec<String> {
    let declared =
        autoscaling::state::declared_instance_types(group.mixed_instances_policy.as_ref());
    if !declared.is_empty() {
        return declared.into_iter().collect();
    }
    let running: BTreeSet<String> = group
        .active_instances()
        .take(MAX_ANALYSED_GROUP_INSTANCES)
        .filter_map(|instance| instance.instance_type.clone())
        .collect();
    if !running.is_empty() {
        return running.into_iter().collect();
    }
    group.launch_instance_type().into_iter().collect()
}

/// The `AllocationStrategy` `group` spreads its launches with, or `None` for a group that
/// states none — the member "is only available for EC2 Auto Scaling groups with mixed instance
/// types", so a group launching from a single source has no strategy to report.
///
/// The strategy read is the On-Demand half of the group's instances distribution, which is the
/// half every group running a mixed instances policy states
/// (`autoscaling::state::group_defaults` fills it in), reported under the value this API's own
/// vocabulary names it by ([`ALLOCATION_STRATEGIES`]).
fn allocation_strategy(group: &autoscaling::state::StoredGroup) -> Option<String> {
    let stated = group
        .mixed_instances_policy
        .as_ref()?
        .instances_distribution
        .as_ref()?
        .on_demand_allocation_strategy
        .as_deref()?;
    ALLOCATION_STRATEGIES
        .iter()
        .find(|(spelled, _)| *spelled == stated)
        .map(|(_, reported)| (*reported).to_string())
}

/// Read what Amazon EC2 holds about the instances `candidate` runs into the candidate: the
/// workload types the applications in their guests give the group, and whether the hour of
/// those instances carries a Windows licence premium.
///
/// "The applications that might be running on the instances in the Auto Scaling group as
/// inferred by Compute Optimizer" (`AutoScalingGroupRecommendation$inferredWorkloadTypes`) — so
/// a group runs the workload types its instances run, each once, inferred by the one rule this
/// service infers a workload type with ([`super::ec2_inventory`]). An instance the account's
/// Amazon EC2 inventory does not hold contributes neither: nothing is known about a guest that
/// is not there.
fn read_group_instances(
    inventory: &ec2::state::ComAmazonawsEc2Amazonec2State,
    candidate: &mut AnalysedGroupCandidate,
) {
    let mut workload_types: BTreeSet<String> = BTreeSet::new();
    for member in &candidate.members {
        let Some(record) = inventory.instances.get(member) else {
            continue;
        };
        workload_types.extend(inferred_workload_types(&record.guest_runtime));
        // "`Some(Windows)` for a Windows image": the licence premium belongs to the AMI an
        // instance was launched from, which is what makes the On-Demand hour of a Windows
        // instance sit above the hour of a Linux instance of the same type. A member running
        // such an image prices the group's hour on that basis, since that is the image this
        // group launches.
        if record
            .image_id
            .as_deref()
            .and_then(|image_id| inventory.images.get(image_id))
            .and_then(|image| image.platform.as_deref())
            .is_some_and(|platform| platform == ec2::state::IMAGE_PLATFORM_WINDOWS)
        {
            candidate.windows_licence = true;
        }
    }
    candidate.inferred_workload_types = workload_types.into_iter().collect();
}

/// What was observed of one metric across the instances of a group.
#[derive(Debug, Clone, Copy)]
struct GroupMetric {
    /// The highest figure the metric reached on any instance of the group, which is what the
    /// group was observed at under [`METRIC_STATISTIC_MAXIMUM`] — the one statistic this API
    /// reports.
    peak: f64,
    /// The mean of the averages its instances were observed at, which is what the group
    /// averaged over the window.
    average: f64,
}

/// One group of the account's Auto Scaling inventory as the analysis this service reports, or
/// `None` for one it has nothing to compute a recommendation from (see
/// [`analysed_auto_scaling_groups`]).
fn observed_group(
    store: &AnalysisInputs,
    observations: &cloudwatch::state::ComAmazonawsCloudwatchGraniteserviceversion20100801State,
    candidate: AnalysedGroupCandidate,
    region: &str,
    account_id: &str,
    now: f64,
) -> Option<AnalyzedAutoScalingGroup> {
    let resource_arn = resource_arn_in(
        AUTO_SCALING_ARN_SERVICE,
        region,
        account_id,
        &auto_scaling_group_arn_resource(&candidate.group_id, &candidate.name),
    );
    // The preferences in force for THIS group, by the one scope precedence this service
    // resolves a preference with — "you can create recommendation preferences for Auto Scaling
    // groups only at the resource level", so each group resolves its own. The look-back period
    // is the window the analysis folds, so the utilization it reads is the utilization the
    // recommendation says it was generated over, and the utilization preference states the
    // capacity a candidate instance type has to provide.
    let preferences =
        store.effective_preferences_for(&resource_arn, RESOURCE_TYPE_AUTO_SCALING_GROUP, account_id);
    let oldest = now - look_back_period_in_days(&preferences.look_back_period) * SECONDS_PER_DAY;
    let observed = observed_utilization_of_group(observations, &candidate.members, oldest, now);
    // "Compute Optimizer generates recommendations for ... Auto Scaling groups that meet a
    // specific set of requirements": the utilization observed on the instances the group runs
    // over the look-back period is the analysis's input, so a group the account published none
    // for has no recommendation at all. CPU is the series an instance type is sized against, so
    // it is the one the analysis cannot do without.
    observed.get(METRIC_CPU)?;
    // What one instance of the group provides and what one of its hours costs: the Amazon EC2
    // catalog's own figures for the type the group's launches produce, priced on the same
    // On-Demand hour an instance of that type is priced on ([`super::ec2_inventory`]). A group
    // whose type that catalog publishes no capacity for can be compared with no other type, and
    // so has no finding to reach for.
    let primary = candidate.instance_types.first()?;
    let published = ec2::state::instance_type_record(primary)?;
    let per_instance = type_configuration(&published, candidate.windows_licence);
    let current = group_configuration(&candidate, &per_instance);
    // What the workload needs of each resource the instance type sizes, by the crate's one
    // reading of a utilization preference ([`required_capacity_at`]). A resource the analysis
    // observed nothing of states the capacity the group runs today, since an analysis that
    // measured no memory cannot find memory to give back.
    let required = |metric_name: &str, capacity: f64| {
        observed.get(metric_name).map_or(capacity, |metric| {
            required_capacity_at(
                metric_name,
                capacity,
                metric.peak,
                metric.average,
                &preferences,
            )
        })
    };
    // The candidate configurations the analysis found: the group's own size parameters on each
    // instance type the crate's one sizing rule would move this workload onto
    // ([`rightsizing_candidates`]), so a group and an instance of the same type carrying the
    // same load are sized alike. A group that rule would move nowhere is left at the
    // configuration it runs — the analysis found nothing better, which is what makes it
    // `Optimized` and leaves it no saving to report.
    let mut candidates: Vec<GroupConfiguration> = rightsizing_candidates(
        &per_instance,
        required(METRIC_CPU, per_instance.vcpus),
        required(METRIC_MEMORY, per_instance.memory_gib),
        candidate.windows_licence,
    )
    .iter()
    .map(|option| {
        let mut configuration = group_configuration(&candidate, option);
        // The types the option would have the group launch: the one the sizing settled on for
        // a group that launches from a single source, and the POOL of that capacity for one
        // whose launch source spreads its launches over several types
        // ([`equivalent_types`]) — a group diversified today is offered a diversified
        // configuration rather than one type. An allocation strategy comes with the option
        // exactly when it still mixes types, since one "is only available for EC2 Auto Scaling
        // groups with mixed instance types".
        configuration.instance_types = if candidate.instance_types.len() > 1 {
            equivalent_types(
                option,
                candidate.windows_licence,
                candidate.instance_types.len(),
            )
        } else {
            vec![option.instance_type.clone()]
        };
        if !configuration.is_mixed() {
            configuration.allocation_strategy = None;
        }
        configuration
    })
    .collect();
    if candidates.is_empty() {
        candidates.push(current.clone());
    }
    let mut group = AnalyzedAutoScalingGroup {
        account_id: account_id.to_string(),
        group_id: candidate.group_id,
        name: candidate.name,
        current,
        // The utilization a reader REPORTS: the peak each metric reached across the group,
        // which is the `Maximum` statistic this API reports its figures under.
        utilization: observed
            .iter()
            .map(|(name, metric)| ((*name).to_string(), metric.peak))
            .collect(),
        current_performance_risk: performance_risk_band(performance_risk_score(
            observed
                .values()
                .map(|metric| metric.peak)
                .fold(0.0_f64, f64::max),
            UTILIZATION_PERCENTAGE_CEILING,
        ))
        .to_string(),
        inferred_workload_types: candidate.inferred_workload_types,
        candidates,
        // This emulator prices a group from the public On-Demand prices Amazon EC2 publishes
        // and records no Reserved Instances or Savings Plans commitment against the account's
        // compute spend, so no discount nets that spend down — which is exactly what the
        // reported savings-estimation source says the figures came from
        // ([`SAVINGS_ESTIMATION_SOURCE`]), and the same basis the Amazon EC2 instance analysis
        // of this service reports its after-discount savings on.
        savings_plans_discount_rate: 0.0,
    };
    // The `PerformanceRisk` of each option: how close the utilization projected onto it comes
    // to the capacity it provides, on this service's one risk scale — computed from the
    // projection the reader of this recommendation REPORTS for that option
    // ([`AnalyzedAutoScalingGroup::projected_utilization_metrics`]), so an option's risk and
    // its projected metrics cannot disagree.
    let risks: Vec<f64> = group
        .candidates
        .iter()
        .map(|option| option_performance_risk(&group, option))
        .collect();
    for (option, risk) in group.candidates.iter_mut().zip(risks) {
        option.performance_risk = risk;
    }
    let current_risk = option_performance_risk(&group, &group.current);
    group.current.performance_risk = current_risk;
    Some(group)
}

/// The `PerformanceRisk` running the group's observed workload on `option` carries: "the
/// performance risk of the recommended instance is calculated as the maximum performance risk
/// score across the analyzed resource specifications", so a configuration is as risky as its
/// most loaded dimension — the same rule an instance's option follows
/// ([`ObservedInstance::option_performance_risk`]).
fn option_performance_risk(group: &AnalyzedAutoScalingGroup, option: &GroupConfiguration) -> f64 {
    let peak = group
        .projected_utilization_metrics(option)
        .iter()
        .map(|metric| metric.value)
        .fold(0.0_f64, f64::max);
    round_hundredths(performance_risk_score(peak, UTILIZATION_PERCENTAGE_CEILING))
}

/// One configuration of the group `candidate` describes, running instances of `per_instance`:
/// the group's own size parameters and launch spread, with what one instance of that type
/// provides and what one of its hours costs.
fn group_configuration(
    candidate: &AnalysedGroupCandidate,
    per_instance: &InstanceConfiguration,
) -> GroupConfiguration {
    GroupConfiguration {
        instance_types: candidate.instance_types.clone(),
        allocation_strategy: candidate.allocation_strategy.clone(),
        desired_capacity: candidate.desired_capacity,
        min_size: candidate.min_size,
        max_size: candidate.max_size,
        vcpus: per_instance.vcpus,
        memory_gib: per_instance.memory_gib,
        hourly_price: per_instance.hourly_price,
        architecture: per_instance.architecture.clone(),
        // Filled in once there is a group to project this configuration's load onto
        // ([`option_performance_risk`]): the risk IS the load that projection reaches, so it
        // follows from the configuration rather than being stated beside it.
        performance_risk: 0.0,
    }
}

/// What was published for the instances of one group over the window `oldest..now`, by metric
/// name: the metrics the instance TYPE sizes ([`metric_sized_by_instance_type`]) — a group's
/// CPU and its memory, which are also the only metrics a projection reports — folded across
/// the instances the group runs.
///
/// Each instance's series are read exactly as the Amazon EC2 instance analysis reads them
/// ([`super::ec2_inventory`]: the `AWS/EC2` series Amazon EC2 publishes about an instance and
/// the CloudWatch agent measurement its memory is observed with), so a group's utilization and
/// the utilization reported for one of its instances come from ONE reading. The group's own
/// figure is then the peak ANY of its instances reached — the group is one resource, and the
/// `Maximum` of it is the highest its instances were measured at — beside the mean of the
/// averages its instances were observed at, which is what the group averaged over the window.
/// Each statistic is folded over the instances that published THAT statistic, so a metric one
/// instance was observed under only one of them leaves the other's fold alone; a metric no
/// instance published a peak for is no observation of the group at all, and one with no average
/// to fold reads its peak, the reading an analysis with no spread recorded has.
fn observed_utilization_of_group(
    observations: &cloudwatch::state::ComAmazonawsCloudwatchGraniteserviceversion20100801State,
    members: &[String],
    oldest: f64,
    now: f64,
) -> BTreeMap<&'static str, GroupMetric> {
    /// One metric's fold across the group so far: the peak reached and how many instances
    /// reported one, beside the averages summed and how many instances reported one.
    #[derive(Debug, Default, Clone, Copy)]
    struct Fold {
        peak: f64,
        peaks: usize,
        averages: f64,
        average_readings: usize,
    }

    let mut folded: BTreeMap<&'static str, Fold> = BTreeMap::new();
    for member in members {
        for metric in observed_utilization(observations, member, oldest, now) {
            let Some(name) = sized_metric_name(&metric.name) else {
                continue;
            };
            let entry = folded.entry(name).or_default();
            if metric.statistic == METRIC_STATISTIC_MAXIMUM {
                entry.peak = entry.peak.max(metric.value);
                entry.peaks = entry.peaks.saturating_add(1);
            } else if metric.statistic == METRIC_STATISTIC_AVERAGE {
                entry.averages += metric.value;
                entry.average_readings = entry.average_readings.saturating_add(1);
            }
        }
    }
    folded
        .into_iter()
        .filter_map(|(name, fold)| {
            // A metric observed on no instance under the peak statistic is no observation of
            // the group at all.
            if fold.peaks == 0 {
                return None;
            }
            #[allow(clippy::cast_precision_loss)]
            let readings = fold.average_readings as f64;
            let average = if fold.average_readings > 0 {
                fold.averages / readings
            } else {
                fold.peak
            };
            Some((
                name,
                GroupMetric {
                    peak: fold.peak,
                    average,
                },
            ))
        })
        .collect()
}

/// The `MetricName` `metric_name` as the name this analysis keys a group's utilization by, for
/// the two metrics an instance type sizes ([`metric_sized_by_instance_type`]) and `None` for
/// every other.
///
/// The keys are `&'static str` of this crate rather than the string read, so no text another
/// store holds can reach the map a group's utilization is folded in.
fn sized_metric_name(metric_name: &str) -> Option<&'static str> {
    [METRIC_CPU, METRIC_MEMORY]
        .into_iter()
        .filter(|sized| metric_sized_by_instance_type(sized))
        .find(|sized| *sized == metric_name)
}
