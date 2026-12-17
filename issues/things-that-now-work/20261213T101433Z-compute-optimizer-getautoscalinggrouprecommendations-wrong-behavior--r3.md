Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 4899eb3387834cd64df57c3fd2b85c4db628437b

# Auto Scaling group recommendations are served from a fixed in-crate seed, so they name three invented groups and never the account's real Auto Scaling groups

_Filed: 2026-12-13T10:14:33Z_
_Operation: GetAutoScalingGroupRecommendations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4899eb3387834cd64df57c3fd2b85c4db628437b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every Auto Scaling group this operation reports comes from `seed_auto_scaling_group_analyses()`, a hardcoded list of three groups (`web-tier-asg`, `batch-worker-asg`, `mixed-fleet-asg`) with invented group ids, instance types, utilization and prices, built into the store's initial value. The Auto Scaling emulator in this repo holds the account's real groups (`services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/src/state.rs:2027` — `pub groups: BTreeMap<String, StoredGroup>`), and this crate never reads it: there is no `service-com-amazonaws-autoscaling-*` dependency in its Cargo.toml at all. So a client that creates an Auto Scaling group and then asks Compute Optimizer about it is answered 200 with recommendations for three groups it does not own, and never for the group it created; the same canned rows drive the AutoScalingGroup roll-up of GetRecommendationSummaries (`analysed_auto_scaling_group_resources`) and the rows of an ExportAutoScalingGroupRecommendations file.

That contradicts the rule this crate states for itself: foreign-owned resources are read from the owning service's store, which is how the five other surfaces work — EC2 instances and EBS volumes from Amazon EC2, databases from Amazon RDS, functions from AWS Lambda, ECS services from Amazon ECS, licensed instances from EC2 plus Application Insights. The only justification in the file is "The emulator observes no real workload, so WHICH groups are analysed is a fixed set rather than something derived from traffic" — but that reason is about the observed workload, not about which groups exist: `analysed_instances` derives utilization from CloudWatch while still taking WHICH instances exist from Amazon EC2's own inventory.

## Evidence

The crate's own rule — src/state.rs:19-23:
```
//! The ORGANIZATION's member accounts are NOT recorded here: AWS Organizations records which
//! accounts an organization holds, so no operation of this API creates one and the roster a
//! request is answered against is read from that service's store when the request asks for it
//! ([`organization_membership`]), as every other foreign-owned resource this service reports
//! is.
```
The canned analysis — src/state/auto_scaling_groups.rs:280-299:
```
/// The emulator observes no real workload, so WHICH groups are analysed is a fixed set
/// rather than something derived from traffic; ...
pub(super) fn seed_auto_scaling_group_analyses() -> Vec<AnalyzedAutoScalingGroup> {
    let account_id = ::engine::emulator_account_id().to_string();
    vec![
        AnalyzedAutoScalingGroup {
            account_id: account_id.clone(),
            group_id: "6f3a7a2c-0d6c-4a3e-9c2b-0a1b2c3d4e51".to_string(),
            name: "web-tier-asg".to_string(),
```
wired into the store at src/state.rs:4193 (`auto_scaling_group_analyses: seed_auto_scaling_group_analyses()`) and read by the handler at src/ops/get_auto_scaling_group_recommendations.rs:361 (`let analyses = guard.visible_auto_scaling_group_analyses();`).
The sibling rule for a foreign-owned resource — src/state/ec2_inventory.rs:192-195:
```
/// Two bounded passes, each under ONE store's lock: WHICH instances this endpoint analyses and
/// what each runs is snapshotted from the Amazon EC2 store, then what was published for each is
/// read from the metric store.
pub fn analysed_instances<Eng: Send + Sync + 'static>(
```
and the owning service's real store this crate never reads — services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/src/state.rs:1296 `pub struct StoredGroup {` / :2027 `pub groups: BTreeMap<String, StoredGroup>,`; services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/Cargo.toml:9-62 lists ecs, rds, cloudwatch, lambda, logs, s3, ec2, organizations and applicationinsights — no autoscaling.
Test coverage: tests/all/auto_scaling_group_recommendations.rs:28-30 computes its expectations from `State::default().auto_scaling_group_analyses`, i.e. it asserts the seed is echoed; no test creates an Auto Scaling group in the Auto Scaling service and expects a recommendation for it.

## Steps to Reproduce

1. Call autoscaling CreateAutoScalingGroup for a group named `my-app-asg` in the Region.
2. Call UpdateEnrollmentStatus(status=Active) on Compute Optimizer and wait out ANALYSIS_DELAY.
3. Call GetAutoScalingGroupRecommendations with no autoScalingGroupArns: the answer reports `web-tier-asg`, `batch-worker-asg` and `mixed-fleet-asg` under ARNs carrying the seeded group ids, and never `my-app-asg`.
4. Call GetAutoScalingGroupRecommendations naming the real ARN of `my-app-asg` in autoScalingGroupArns: the answer is an empty recommendation list.
5. Call GetRecommendationSummaries: the AutoScalingGroup summary counts the three seeded groups, not the account's one real group. ExportAutoScalingGroupRecommendations writes a .csv whose rows are the same seeded groups.
6. Compare with GetEC2InstanceRecommendations, which reports exactly the instances Amazon EC2 holds for the account.
