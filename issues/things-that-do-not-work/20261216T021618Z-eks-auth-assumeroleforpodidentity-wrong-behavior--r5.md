Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.eksauth#EKSAuthFrontend
Issue-Commit: c1c4ad1dcedd771b338305a1d2ee00e53b1d867c

# Re-pointing a pod identity association keeps the previous record's target role, policy, external id and workload-identity provider, so the exchange still vends the old target role

_Filed: 2026-12-16T02:16:18Z_
_Operation: AssumeRoleForPodIdentity | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c1c4ad1dcedd771b338305a1d2ee00e53b1d867c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`Cluster::upsert_association` (the one place `ComAmazonawsEksauthEksauthfrontendState::associate_pod_identity` records an association) has two branches that disagree about which fields of a `PodIdentityAssociationRecord` this seam owns.

The INSERT branch states the rule explicitly in a comment and writes `policy: None, target_role_arn: None, external_id: None, disable_session_tags: None, workload_identity_provider_arn: None` — "The seam a caller with no control plane behind it drives records the binding and nothing else".

The UPDATE branch, which is what the method's own doc calls the re-point ("what `UpdatePodIdentityAssociation` does"), writes only `role_arn` and `role_id` and leaves every one of those five control-plane fields exactly as the previous record carried them.

Consequence for the operation: a (namespace, service account) pair whose record was published by `program_pod_identity_associations` with a `target_role_arn` (and/or `policy`, `external_id`, `workload_identity_provider_arn`) and is then re-pointed through `associate_pod_identity` keeps that `target_role_arn`. The handler builds its session plan straight off the record (`PodIdentitySessionPlan { role_arn: association.role_arn, target_role_arn: association.target_role_arn, ... }`), and `vend_pod_identity_session` vends a session of the TARGET role whenever `target_role_arn` is `Some`. So after a successful re-point onto role B the pod is still handed credentials for the stale target role C — and `workloadIdentityProviderArn` is still reported from the stale record.

That is precisely the outcome the seam's own documentation says it avoids: "rather than silently keeping the role it was first registered with, which no caller could tell from a successful create". The caller gets `Ok(record)` with `role_arn` = B, and nothing in the answer reveals that the exchange will resolve to C.

The fix is for the update branch to reset the fields the insert branch nulls, so one seam records one thing whether the pair is new or re-pointed.

## Evidence

Side A — the rule, stated in the INSERT branch of the same function, `services/service-com-amazonaws-eksauth-eksauthfrontend/src/state.rs:620-630`:
```
            // The seam a caller with no control plane behind it drives records the
            // binding and nothing else: an association's session policy, target role,
            // external id and workload identity provider are the control plane's to
            // publish, and
            // [`ComAmazonawsEksauthEksauthfrontendState::program_pod_identity_associations`]
            // is what carries them here.
            policy: None,
            target_role_arn: None,
            external_id: None,
            disable_session_tags: None,
            workload_identity_provider_arn: None,
```

Side B — the UPDATE branch of the same function skipping it, `state.rs:595-606`:
```
        if let Some(index) = self
            .associations
            .iter()
            .position(|a| a.namespace == namespace && a.service_account == service_account)
        {
            let existing = &mut self.associations[index];
            if existing.role_arn != role_arn {
                existing.role_arn = role_arn.to_string();
                existing.role_id = role_id;
            }
            return &self.associations[index];
        }
```

The promise the seam's doc makes about that branch, `state.rs:249-252`:
```
    /// A (namespace, service account) pair carries at most one association in a cluster,
    /// so registering the pair again re-points THAT association at `role_arn` — what
    /// `UpdatePodIdentityAssociation` does — rather than silently keeping the role it was
    /// first registered with, which no caller could tell from a successful create.
```

Where the stale field decides the answer, `services/service-com-amazonaws-eksauth-eksauthfrontend/src/ops/assume_role_for_pod_identity.rs:374-383`:
```
        let plan = crate::state::PodIdentitySessionPlan {
            role_arn: association.role_arn.clone(),
            target_role_arn: association.target_role_arn.clone(),
```
and `services/service-com-amazonaws-eksauth-eksauthfrontend/src/state/role_session.rs:181-187`:
```
    let Some(target_role_arn) = plan.target_role_arn.as_deref() else {
        return mint(engine, store, now, plan, &association_role, plan.tags.clone());
    };
    let target = chained_role(engine, &association_role, target_role_arn, plan)?;
```
plus `ops/assume_role_for_pod_identity.rs:475`: `workload_identity_provider_arn: association.workload_identity_provider_arn,`.

Test coverage: no test re-points a pair at all. `tests/all/association_eligibility.rs:322-415` (`both_registration_seams_admit_the_same_entries`) drives each row through each seam ONCE, on two separate harnesses, and only compares `association_id`/`role_arn`; `tests/all/assume_role_for_pod_identity.rs:871-882` registers four fresh pairs through `associate_pod_identity` and asserts only `role_arn`. Nothing pins what the update branch does to the control-plane fields, which is why the two branches can disagree.

## Steps to Reproduce

1. Build the crate's harness: `let harness = Harness::seeded();` and `let state = service_state(&*harness.engine).expect("state");` (tests/all/assume_role_for_pod_identity.rs).
2. Publish an association for the pair `default`/`my-sa` on a registered cluster through the control-plane seam, naming a target role: `state.lock().program_pod_identity_associations("demo-cluster", DEFAULT_REGION, &[ProgrammedAssociation { association_id: "a-00000000000000001".into(), association_arn: "arn:aws:eks:us-east-1:000000000000:podidentityassociation/demo-cluster/a-00000000000000001".into(), namespace: "default".into(), service_account: "my-sa".into(), role_arn: "arn:aws:iam::000000000000:role/assoc-role".into(), policy: None, target_role_arn: Some("arn:aws:iam::000000000000:role/old-target".into()), external_id: Some("xid".into()), disable_session_tags: None, workload_identity_provider_arn: Some("arn:aws:eks:us-east-1:000000000000:workloadidentityprovider/stale".into()) }]);`
3. Re-point the SAME pair at a different role through the other seam: `state.lock().associate_pod_identity("demo-cluster", "default", "my-sa", "arn:aws:iam::000000000000:role/new-role").expect("registrable");` — it answers `Ok` with `role_arn == "arn:aws:iam::000000000000:role/new-role"`.
4. Read the record back: `state.lock().cluster("demo-cluster").unwrap().association_for("default", "my-sa")`. Observe `target_role_arn == Some("arn:aws:iam::000000000000:role/old-target")`, `external_id == Some("xid")` and `workload_identity_provider_arn == Some(...stale)` are still there, where a record the same seam CREATES carries `None` for all three (state.rs:620-630).
5. Mint a token for `default`/`my-sa` on `demo-cluster` and POST it to `/clusters/demo-cluster/assume-role-for-pod-identity`. Observe the exchange resolves against the stale `target_role_arn` (chained path in role_session.rs:181-187) rather than against `new-role`, and `workloadIdentityProviderArn` echoes the stale provider ARN — the caller cannot tell any of this from the successful re-point, which is the outcome state.rs:249-252 says this seam avoids.
