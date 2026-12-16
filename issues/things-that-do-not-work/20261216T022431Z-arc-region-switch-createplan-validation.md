Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.arcregionswitch#ArcRegionSwitch
Issue-Commit: 67cfe02047bfe05834cb725cdfea22482850c0cb

# CreatePlan stores a `primaryRegion` that is not one of the plan's two `regions`, producing a plan whose own primary Region it reports as unavailable

_Filed: 2026-12-16T02:24:31Z_
_Operation: CreatePlan | Class: validation_

> _Note: this issue was identified against the code base at commit `67cfe02047bfe05834cb725cdfea22482850c0cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreatePlan` copies `primaryRegion` straight into the stored record without checking that it is one of the two Regions the request's `regions` names. The model cannot refuse it (the member carries only the `Region` pattern, not a relationship to `regions`), so nothing before the handler does, and the handler does not either.

The result is a stored plan that contradicts itself everywhere the crate treats a plan's `regions` as exhaustive:

* `StoredPlan::is_available_in_region` answers that the plan is available in exactly the Regions `regions` names, so `GetPlanInRegion`/`ListPlansInRegion`/`ListRoute53HealthChecksInRegion` called from the plan's own `primaryRegion` answer `ResourceNotFoundException` — the plan is not there in the Region it reports as primary.
* `StoredPlan::counterpart_region` is documented to be unique "when `region` is one of them", and nothing calls it with the primary Region, so the primary Region never resolves a counterpart.
* `StartPlanExecution` refuses any `targetRegion` outside `plan.regions`, so no execution can ever target the Region the plan calls primary.

This is the same class of incoherence the handler already refuses one line earlier: it rejects a `regions` pair naming one Region twice on the stated ground that the model constrains the count but not the coherence of the set, and that such a plan "describes no switch at all". A plan whose primary Region is outside its own pair describes no switch from that Region either, and the handler lets it through.

## Evidence

What the operation documents — the CreatePlan doc sentence, quoted in the handler at services/service-com-amazonaws-arcregionswitch-arcregionswitch/src/ops/create_plan.rs:34-38 (smithy_query query="operation", operation="CreatePlan"):
```
//! Creates a new Region switch plan. A plan defines the steps required to shift traffic
//! from one Amazon Web Services Region to another. You must specify a name for the plan,
//! the primary Region, and at least one additional Region.
```
so the plan's Regions ARE the primary Region plus the additional one(s) — and `regions` is `@length(min: 2, max: 2)` (`RegionList`), which leaves exactly one "additional" Region beside the primary.

The check the handler DOES apply to the same member group, with its stated rationale — src/ops/create_plan.rs:179-187:
```
        // The two Regions of a plan name one switch between them, so they have to be two
        // different Regions. The model constrains the COUNT (`regions` is
        // `@length(2, 2)`, already refused at the boundary) but not their distinctness,
        // so nothing before this handler refuses a pair that names one Region twice —
        // and such a plan describes no switch at all. Refused as a 400
        // `ValidationException`, with nothing stored.
        if let Some(violation) = crate::state::region_pair_violation(&input.regions) {
            return Err(crate::scaffolded::Scaffolded::validation(violation));
        }
```

The member that is not checked — src/ops/create_plan.rs:236-238:
```
                    regions: input.regions,
                    recovery_approach: input.recovery_approach,
                    primary_region: input.primary_region,
```

What the rest of the crate assumes about a plan's Regions — src/state.rs:653-668:
```
    /// A plan's `regions` are the Amazon Web Services Regions it covers (`RegionList`,
    /// len 2..2), and `ListPlansInRegion` is documented to list the plans "available in
    /// the current Amazon Web Services Region" — so a plan is available in exactly the
    /// Regions its own `regions` names.
    pub fn is_available_in_region(&self, region: &str) -> bool {
        self.plan.regions.iter().any(|r| r == region)
    }

    /// The plan's other Region: a plan carries exactly two (`RegionList`, len 2..2), so
    /// the Region that is not `region` is unique when `region` is one of them.
    pub fn counterpart_region(&self, region: &str) -> Option<String> {
```
and src/ops/start_plan_execution.rs:320-333:
```
            // A plan names exactly two Regions and an execution shifts traffic between
            // them, so a target outside the plan's Regions is an invalid argument.
            if !plan_regions.contains(&input.target_region) {
                return Err(StartPlanExecutionErrorModeled::IllegalArgumentException(
```

Test coverage: every case in this crate that names a `primaryRegion` names one of that plan's own Regions — tests/all/get_plan_in_region.rs:75-82 (`regions` ["ap-southeast-2", "sa-east-1"], `primaryRegion` "ap-southeast-2"), tests/all/plan_lifecycle.rs:336-340 (`regions` ["eu-central-1", "eu-west-1"], `primaryRegion` "eu-west-1") and tests/all/plan_update_concurrency.rs:211-217 (`regions` ["eu-west-1", "eu-central-1"], `primaryRegion` "eu-west-1"). No test creates a plan whose primary Region sits outside its pair, so none pins the current acceptance.

## Steps to Reproduce

1. Call CreatePlan with `name`="stray", `regions`=["us-east-1","us-west-2"], `recoveryApproach`="activePassive", a valid `executionRole` and `workflows`, and `primaryRegion`="eu-west-1" (a Region the plan does not cover; it matches the `Region` pattern, so the boundary validator accepts it).
2. Expected (the handler's own reading of a Region set the model constrains only by count, plus the operation doc's "You must specify ... the primary Region, and at least one additional Region"): a 400 refusal with nothing stored, as the duplicate-Region pair gets.
3. Actual: 200, and the stored plan reports `primaryRegion`: "eu-west-1" beside `regions`: ["us-east-1","us-west-2"].
4. Call GetPlanInRegion for that ARN with a request signed in eu-west-1 — the plan's own primary Region.
5. Actual: ResourceNotFoundException "Plan not found for ARN: <arn>" (at IN_REGION_NOT_FOUND_STATUS 400) — the plan is unavailable in the Region it names as primary.
6. Call StartPlanExecution with `targetRegion`="eu-west-1": IllegalArgumentException "targetRegion eu-west-1 is not one of the plan's Regions (us-east-1, us-west-2)" — no execution can ever target the primary Region.
