// SPDX-License-Identifier: CC0-1.0

//! The Auto Scaling groups Compute Optimizer has analysed, and the recommendation a reader
//! of one derives from that analysis.
//!
//! Part of [`super`]'s one state module, in its own file so one concern lives in one place.

use super::*;

/// One Auto Scaling group Compute Optimizer has analysed: the group as it is configured,
/// the utilization it observed, and the candidate configurations the analysis found for
/// it. Every value a recommendation REPORTS is either one of these stored observations
/// or a figure computed from them, so two readers of the same row cannot disagree.
#[derive(Debug, Clone)]
pub struct AnalyzedAutoScalingGroup {
    /// The account that owns the group.
    pub account_id: String,
    /// The group's own id — the identifier segment of its ARN. A row keeps the group's
    /// REGION-FREE identity, because Compute Optimizer is regional: the ARN a reader reports
    /// names the region of the endpoint the request addressed, which [`Self::arn_in`] builds
    /// from this id and the group's name.
    pub group_id: String,
    /// `autoScalingGroupName`.
    pub name: String,
    /// The group's current configuration.
    pub current: GroupConfiguration,
    /// The utilization the analysis observed, as (`MetricName`, value) pairs at the
    /// [`METRIC_STATISTIC_MAXIMUM`] statistic — the only statistic this API reports.
    pub utilization: Vec<(String, f64)>,
    /// `currentPerformanceRisk`: "the risk of the current Auto Scaling group not meeting
    /// the performance needs of its workloads", a `CurrentPerformanceRisk` value.
    pub current_performance_risk: String,
    /// The workload types the analysis inferred for the instances in the group
    /// (`InferredWorkloadType` values), empty where it inferred none.
    pub inferred_workload_types: Vec<String>,
    /// The candidate configurations the analysis found, best first — so the reported
    /// `rank` is a candidate's position in this list ("the top recommendation option is
    /// ranked as 1").
    pub candidates: Vec<GroupConfiguration>,
    /// The Savings Plans / Reserved Instances discount rate that applies to this
    /// group's compute spend, as a fraction of the on-demand price, or `0.0` where none
    /// does. It is what separates `savingsOpportunityAfterDiscounts` from the on-demand
    /// `savingsOpportunity`.
    pub savings_plans_discount_rate: f64,
}

impl AnalyzedAutoScalingGroup {
    /// This group's identity WITHOUT the region — the resource part of its ARN.
    pub fn arn_resource(&self) -> String {
        auto_scaling_group_arn_resource(&self.group_id, &self.name)
    }

    /// This group's ARN as the endpoint in `region` reports it — the form
    /// `AutoScalingGroupRecommendation$autoScalingGroupArn` carries ([`resource_arn_in`]).
    pub fn arn_in(&self, region: &str) -> String {
        resource_arn_in(
            AUTO_SCALING_ARN_SERVICE,
            region,
            &self.account_id,
            &self.arn_resource(),
        )
    }

    /// The group's `Finding`.
    ///
    /// "An Auto Scaling group is considered not optimized when Compute Optimizer
    /// identifies a recommendation that can provide better performance for your
    /// workload", and "optimized when Compute Optimizer determines that the group is
    /// correctly provisioned to run your workload based on the chosen instance type" —
    /// so the group is `NotOptimized` exactly when the analysis found a candidate that
    /// is not the group's own configuration, and `Optimized` when its own configuration
    /// is the best the analysis found.
    pub fn finding(&self) -> &'static str {
        if self
            .candidates
            .iter()
            .any(|candidate| candidate.differs_from(&self.current))
        {
            FINDING_NOT_OPTIMIZED
        } else {
            FINDING_OPTIMIZED
        }
    }

    /// The options a reader of this group's recommendation REPORTS, best first: the stored
    /// candidate configurations the preferences in force admit
    /// ([`GroupConfiguration::option_admitted`]) — the request's `cpuVendorArchitectures` and
    /// the account's preferred-resource lists — kept in the order the analysis found them, so
    /// an option's `rank` is its position among them ("the top recommendation option is ranked
    /// as 1").
    ///
    /// Selected here once for the same reason the admission rule itself is stated once
    /// ([`architecture_admitted`]): the reader of these recommendations and their export report
    /// the options of ONE analysis, so under the same preference they cannot report different
    /// options or different ranks.
    pub fn admitted_options(
        &self,
        preferences: &EffectivePreferences,
        requested_architectures: &[String],
    ) -> Vec<&GroupConfiguration> {
        self.candidates
            .iter()
            .filter(|candidate| candidate.option_admitted(preferences, requested_architectures))
            .collect()
    }

    /// The observed utilization as the modelled `UtilizationMetrics`.
    pub fn utilization_metrics(&self) -> Vec<UtilizationMetric> {
        self.utilization
            .iter()
            .map(|(name, value)| UtilizationMetric {
                name: Some(name.clone()),
                statistic: Some(METRIC_STATISTIC_MAXIMUM.to_string()),
                value: round_hundredths(*value),
            })
            .collect()
    }

    /// The utilization the observed workload is projected to reach on `candidate`.
    ///
    /// The same work runs on whatever capacity the configuration provides, so each
    /// percentage scales with the ratio of the capacity it was observed on to the
    /// capacity it is projected onto — CPU by the group's total vCPUs, memory by the
    /// group's total memory — through the one projection [`project_percentage`] states.
    pub fn projected_utilization_metrics(
        &self,
        candidate: &GroupConfiguration,
    ) -> Vec<UtilizationMetric> {
        self.utilization
            .iter()
            .map(|(name, observed)| {
                let (from, to) = if name == METRIC_MEMORY {
                    (self.current.total_memory_gib(), candidate.total_memory_gib())
                } else {
                    (self.current.total_vcpus(), candidate.total_vcpus())
                };
                UtilizationMetric {
                    name: Some(name.clone()),
                    statistic: Some(METRIC_STATISTIC_MAXIMUM.to_string()),
                    value: project_percentage(*observed, from, to),
                }
            })
            .collect()
    }

    /// The `MigrationEffort` of moving this group onto `candidate`, by the rule the
    /// model states: "The migration effort is `VeryLow` if both the current and
    /// recommended instance types are of the same CPU architecture", `Low` "if Amazon
    /// EMR is the inferred workload type and an Amazon Web Services Graviton instance
    /// type is recommended", and `Medium` "if a workload type couldn't be inferred but
    /// an Amazon Web Services Graviton instance type is recommended".
    ///
    /// The model names Amazon EMR as the example of an inferred workload and states no
    /// rule for any other, so the emulator generalises its `Low` case to ANY workload type
    /// the analysis inferred: what the two documented Graviton cases differ on is whether
    /// a workload type was inferred at all, and naming one of the nine
    /// `InferredWorkloadType` values would make the effort of a Kafka or a Redis group
    /// depend on a value the rule says nothing about.
    ///
    /// `infers_workload_types` is whether the account leaves the workload-type inference
    /// active: with the inference deactivated no workload type is inferred for the
    /// group, which is the `Medium` case.
    ///
    /// The rule itself is the crate's ([`migration_effort`]), shared with the Amazon EC2
    /// instance analysis, so two recommendations of the same move cannot report different
    /// effort.
    pub fn migration_effort(
        &self,
        candidate: &GroupConfiguration,
        infers_workload_types: bool,
    ) -> &'static str {
        migration_effort(
            &candidate.architecture,
            infers_workload_types && !self.inferred_workload_types.is_empty(),
        )
    }

    /// The saving `candidate` offers against the group's own configuration, on the
    /// public on-demand prices stored with the analysis: the monthly cost it removes,
    /// and that saving as a percentage of the group's current monthly cost.
    ///
    /// `discount_rate` nets both sides of the comparison down by a Savings Plans /
    /// Reserved Instances discount, which is how `savingsOpportunityAfterDiscounts` is
    /// computed; pass `0.0` for the on-demand `savingsOpportunity`.
    pub fn savings(&self, candidate: &GroupConfiguration, discount_rate: f64) -> (f64, f64) {
        let retained = 1.0 - discount_rate;
        let current = round_hundredths(self.current.monthly_cost() * retained);
        let projected = round_hundredths(candidate.monthly_cost() * retained);
        let saving = round_hundredths((current - projected).max(0.0));
        (saving, percentage_of(saving, current))
    }

    /// This group as a row of the findings catalog, i.e. as `GetRecommendationSummaries`
    /// aggregates it: the finding the analysis reached, what the group costs today and what the
    /// option a reader REPORTS under `preferences` would cost — the top admitted one
    /// ([`Self::admitted_options`]) — or the group's own cost where those preferences leave it
    /// no option, which is the read that reports no saving for it either.
    ///
    /// The projection is what keeps one group's analysis in ONE place: the summary reader
    /// and `GetAutoScalingGroupRecommendations` both answer from this row's source under the
    /// preferences in force for the group, so they cannot disagree about a group's finding, its
    /// performance risk, what adopting its recommendation saves or which workload types it
    /// runs. An Auto Scaling group recommendation reports no finding reason codes
    /// (`AutoScalingGroupRecommendation` declares no such member), so the row carries none.
    ///
    /// There is no architecture to restrict the options by here: a `cpuVendorArchitectures`
    /// preference is something a REQUEST carries, and a reader that carries none restricts
    /// nothing ([`architecture_admitted`]).
    pub fn to_analysed_resource(&self, preferences: &EffectivePreferences) -> AnalysedResource {
        let reported_option = self.admitted_options(preferences, &[]).into_iter().next();
        AnalysedResource {
            account_id: self.account_id.clone(),
            resource_type: SOURCE_TYPE_AUTO_SCALING_GROUP.to_string(),
            // The catalog records a resource's REGION-FREE identity
            // ([`AnalysedResource::arn_in`]), which for a group is the id and name its ARN
            // names it by.
            arn_service: AUTO_SCALING_ARN_SERVICE.to_string(),
            arn_resource: self.arn_resource(),
            finding: self.finding().to_string(),
            finding_reason_codes: Vec::new(),
            current_performance_risk: self.current_performance_risk.clone(),
            current_monthly_cost: self.current.monthly_cost(),
            recommended_monthly_cost: reported_option.unwrap_or(&self.current).monthly_cost(),
            // "The applications that might be running on the instances in the Auto Scaling
            // group as inferred by Compute Optimizer" — none at all once the account
            // deactivated the inference with the inferred-workload-types preference, which is
            // the member the recommendation reader then omits.
            inferred_workload_types: if preferences.infers_workload_types() {
                self.inferred_workload_types.clone()
            } else {
                Vec::new()
            },
            // A group is not a database, so there is no database configuration to record.
            rds_database: None,
        }
    }
}

impl ComAmazonawsComputeoptimizerComputeoptimizerserviceState {
    /// The findings-catalog rows of the Auto Scaling groups `account_id` owns, as the endpoint
    /// in `region` reports them: each group of `groups` — the ONE sweep every Auto Scaling
    /// group surface of this service reads them by ([`analysed_auto_scaling_groups`]) —
    /// projected under the preferences in force FOR IT ([`Self::effective_preferences_for`],
    /// the one scope precedence this service resolves a preference with) — "you can create
    /// recommendation preferences for Auto Scaling groups only at the resource level", so each
    /// group resolves its own.
    ///
    /// Projected here rather than recorded with the store, so a summary aggregating these rows
    /// prices exactly the options `GetAutoScalingGroupRecommendations` reports for the same
    /// groups, whenever a preference was stored.
    pub fn analysed_auto_scaling_group_resources(
        &self,
        groups: &[AnalyzedAutoScalingGroup],
        region: &str,
        account_id: &str,
    ) -> Vec<AnalysedResource> {
        groups
            .iter()
            .filter(|group| group.account_id == account_id)
            .map(|group| {
                let preferences = self.effective_preferences_for(
                    &group.arn_in(region),
                    RESOURCE_TYPE_AUTO_SCALING_GROUP,
                    account_id,
                );
                group.to_analysed_resource(&preferences)
            })
            .collect()
    }
}

/// One Auto Scaling group's identity WITHOUT the region — the resource part of the ARN Compute
/// Optimizer reports it under, built from the group's own id and its name.
///
/// THE ONE spelling of that resource part: a stored analysis reports it
/// ([`AnalyzedAutoScalingGroup::arn_resource`]) and the sweep that builds the analysis resolves
/// a group's preferences by it before there is an analysis to ask
/// ([`analysed_auto_scaling_groups`]), so the two cannot name one group differently.
pub fn auto_scaling_group_arn_resource(group_id: &str, name: &str) -> String {
    format!("autoScalingGroup:{group_id}:autoScalingGroupName/{name}")
}

