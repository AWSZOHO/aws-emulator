Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 0228b1da102430cf85c85d2758b14e496b64a690

# GetLicenseRecommendations resumes a walk by OFFSET over a selection re-derived from live inventory, which the crate's own rule says must be resumed by a boundary identifier

_Filed: 2026-12-13T05:16:03Z_
_Operation: GetLicenseRecommendations | Class: pagination_

> _Note: this issue was identified against the code base at commit `0228b1da102430cf85c85d2758b14e496b64a690`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

GetLicenseRecommendations builds its selection by re-deriving the account's licensed instances from Amazon EC2's live inventory and the Application Insights store on EVERY call, and then pages that sequence by a numeric OFFSET cursor (`crate::state::resume_offset` / `crate::state::offset_page`).

The crate states, in its sibling readers over exactly the same kind of re-derived selection, that a position cursor is the wrong cursor for such a sequence: the members of the selection appear and disappear between two pages of one walk, so an offset names a different resource on the next page — skipping one the walk never reported or repeating one it already did — and a selection that has shrunk past the offset makes the service refuse the very token it minted. Those siblings therefore name the boundary RESOURCE in the token (`crate::state::decode_resource_page_token` + `boundary_page`). The license reader, whose selection is re-derived from another service's live store in the same way, skips that rule.

Concrete consequences on input the model allows: (1) if a licensed instance that sorts earlier in instance-id order stops being analysed (EC2 stops/terminates it, or its Application Insights component is removed) between two pages, the next page starts one item late and a license recommendation is never reported; (2) if a new licensed instance appears earlier in the order, one recommendation is reported twice; (3) if the selection shrinks to at most the offset, `offset_page` answers `None` and the handler refuses a `nextToken` this very service minted with INVALID_NEXT_TOKEN_MESSAGE.

## Evidence

The license reader pages by offset, over a selection re-derived per call:

- services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/get_license_recommendations.rs:275-281 —
```
        let Some(offset) =
            crate::state::resume_offset(input.next_token.as_deref(), &selection_fingerprint)
        else {
            return Err(invalid_parameter(
                crate::state::INVALID_NEXT_TOKEN_MESSAGE.to_string(),
            ));
        };
```
- services/.../src/ops/get_license_recommendations.rs:328-334 — `let analysed = crate::state::analysed_licenses(&*self.engine, &guard, &region, &account_id, crate::state::now_secs());`
- services/.../src/state/license_inventory.rs:197-199 proves the selection is read from ANOTHER service's live store on every call: `let (Some(inventory), Some(watchers)) = (ec2::state::service_state(engine), application_insights::state::service_state(engine))`, and license_inventory.rs:149-151 says the sequence is "in instance-id order — the order every reader reports and pages them in, so a page boundary is stable across calls."

The crate's own rule for exactly this condition, in a sibling handler of the same crate:

- services/.../src/ops/get_rds_database_recommendations.rs:316-324 —
```
        // WHERE a resumed walk starts: the DATABASE the token names, not a position in the
        // sequence. The selection below is re-derived from the account's live Amazon RDS
        // inventory on every call, so the positions of its members shift whenever that
        // inventory changes between two pages of one walk — and a position would then name a
        // different database, skipping one the walk never reported or reporting one twice.
        // Naming the boundary resource itself is what makes a page of this walk resume at
        // exactly the database it stopped before, which is how this service's other readers
        // over a live inventory — EC2 instances, EBS volumes, Lambda function versions, Amazon
        // ECS services — resume theirs ([`crate::state::decode_resource_page_token`]).
```
- services/.../src/ops/get_enrollment_statuses_for_organization.rs:208-214 states the same, including the self-refusal symptom: "a position would then name a different account, repeating one the walk already reported or stepping over one it never did, while a selection that has shrunk past the position would leave the service refusing the very token it minted."

The sibling readers over live inventory all take the boundary path: get_ec2_instance_recommendations.rs:357-367, get_ebs_volume_recommendations.rs:345-357, get_lambda_function_recommendations.rs (boundary_page), get_ecs_service_recommendations.rs:451-456, get_rds_database_recommendations.rs:325-337.

Test coverage: tests/all/license_recommendations.rs and tests/all/shared_paging_rules.rs exercise the license walk, but no test changes the EC2/Application Insights inventory between two pages of one walk, so the skip/repeat is unpinned.

## Steps to Reproduce

1. Opt the account in with UpdateEnrollmentStatus(status=Active) and let the analysis delay elapse so licence recommendations are visible.
2. Seed at least three licensed Amazon EC2 instances (running, with a SQL Server Application Insights tier) so GetLicenseRecommendations reports three recommendations in instance-id order.
3. Call GetLicenseRecommendations with maxResults=1 and keep the returned nextToken (it encodes offset=1).
4. Stop or terminate the FIRST instance in instance-id order in EC2, so the re-derived selection now holds only the second and third licences.
5. Call GetLicenseRecommendations again with that nextToken: the walk resumes at offset 1 of the NEW two-item sequence and reports the third licence, so the second licence is never reported by the walk.
6. Repeat with only two licensed instances and remove one: the selection shrinks to length 1, offset 1 >= len, and `offset_page` returns None, so the handler refuses its own nextToken with InvalidParameterValueException.
