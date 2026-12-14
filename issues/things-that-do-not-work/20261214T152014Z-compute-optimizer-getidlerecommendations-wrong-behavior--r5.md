Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 3670398f4f5fdd6e702eca922b183af0f249b73e

# Report the database's tags on an idle Aurora/RDS recommendation instead of dropping them

_Filed: 2026-12-14T15:20:14Z_
_Operation: GetIdleRecommendations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `3670398f4f5fdd6e702eca922b183af0f249b73e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`IdleResourceAnalysis::to_recommendation` reports `IdleRecommendation$tags` from the analysis record (`src/state/idle.rs:197`), and every idle analysis that this service builds from a live resource copies that resource's tags into it — except the Aurora/RDS one, which hard-codes an empty list.

The reason the code gives for dropping them is factually wrong about this crate: it claims `RDSDBRecommendation` declares no tags member. It does. The model declares `RDSDBRecommendation$tags`, this crate's generated type declares `pub tags: Option<Vec<Tag>>`, the RDS analysis record carries the database's tags (read from the Amazon RDS inventory), and `GetRDSDatabaseRecommendations` reports them for the same database.

So for one and the same analysed database, `GetRDSDatabaseRecommendations` reports its tags while `GetIdleRecommendations` reports none — and `ExportIdleRecommendations` writes an empty `Tags` column for it (`src/state/export.rs:2987-2992` builds the cell from the same `analysis.tags`). The contrast with the Auto Scaling group arm is what shows the mistake: there the identical sentence is TRUE (`AutoScalingGroupRecommendation` really declares no tags member — see the struct literal at `src/ops/get_auto_scaling_group_recommendations.rs:565-588`, which names no `tags` field), so the sentence was copied to a case it does not hold for.

## Evidence

The code that drops them, with its stated reason — `src/state/idle_inventory.rs:289-301`:
```
    observed_idle(&utilization).then(|| IdleResourceAnalysis {
        account_id: resource.account_id.clone(),
        ...
        monthly_cost: resource.current_monthly_cost,
        // A database recommendation reports no tags (`RDSDBRecommendation` declares no such
        // member), so the analysis recorded none for it.
        tags: Vec::new(),
    })
```

The same crate, contradicting that reason — `src/ops/types/get_rds_database_recommendations_types.rs:57`:
```
    pub tags: Option<Vec<Tag>>,
```
and `src/state.rs:3558`, inside `rds_recommendation`:
```
            tags: (!detail.tags.is_empty()).then_some(detail.tags),
```
and the tags being recorded in the first place — `src/state/rds_inventory.rs:341-348`:
```
            tags: record
                .tags
                .iter()
                .map(|tag| Tag {
                    key: tag.key.clone(),
                    value: tag.value.clone(),
                })
                .collect(),
```

The model, for both shapes (`smithy_query query="shape" shape="RDSDBRecommendation,IdleRecommendation"`):
- `RDSDBRecommendation$tags` — "A list of tags assigned to your DB instance recommendations."
- `IdleRecommendation$tags` — "A list of tags assigned to your idle resource recommendations."

The sibling idle analyses that DO carry the resource's tags — `src/state/idle_inventory.rs:223` (`tags: observed.tags.clone()`, EC2 instance), `:264` (`tags: volume.tags.clone()`, EBS volume), `:337-347` (ECS service, mapped off the recommendation's own tags).

The reader that publishes them — `src/state/idle.rs:197`: `tags: modelled_tags(&self.tags),`.

Test coverage: `tests/all/idle_recommendations.rs` and `tests/all/idle_recommendations_export.rs` exercise the idle surface; `tests/all/rds_database_recommendations.rs` exercises the database reader. No test pins an empty `tags` for an idle database with a stated reason.

## Steps to Reproduce

1. Opt the account in to Compute Optimizer and let the analysis become visible.
2. Put an Amazon RDS DB instance in the RDS inventory with at least one tag (e.g. Owner=TeamA) and publish utilization low enough that the idle test finds it idle.
3. Call GetRDSDatabaseRecommendations: the recommendation for that database reports `tags: [{key: "Owner", value: "TeamA"}]`.
4. Call GetIdleRecommendations: the IdleRecommendation for the same database reports no `tags` at all, although `IdleRecommendation$tags` is "A list of tags assigned to your idle resource recommendations" and the crate holds those tags.
5. Run ExportIdleRecommendations with fieldsToExport including `Tags` and read the CSV: the database's `Tags` cell is empty, while the EC2-instance and EBS-volume rows carry theirs.
