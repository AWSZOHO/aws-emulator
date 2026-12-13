Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.eksauth#EKSAuthFrontend
Issue-Commit: 659c1fa17284a330d4c6a696e07db9c4c14beca1

# assumedRoleUser.arn reports an STS session ARN instead of the IAM role ARN the model documents

_Filed: 2026-12-13T06:47:15Z_
_Operation: AssumeRoleForPodIdentity | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `659c1fa17284a330d4c6a696e07db9c4c14beca1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model documents `assumedRoleUser` as carrying the PERMANENT IAM role identity in its `arn` member: "An object with the permanent IAM role identity and the temporary session name." / "The ARN of the IAM role that the temporary credentials authenticate to."

The handler instead reports the STS assumed-role USER ARN of the session it just minted — `arn:<partition>:sts::<account>:assumed-role/<role name>/<session name>` — so the member a client reads to learn WHICH IAM role the pod got is not an IAM role ARN at all (its service field is `sts`, not `iam`, and it carries a per-call session name).

The permanent role ARN is already computed and in hand at the point the answer is built: `VendedSession::role_arn` is documented as "The ARN of the PERMANENT IAM role the session speaks for — the role at the END of the chain", and the handler persists exactly that value into `PodIdentitySession::assumed_role_arn` one statement earlier. Only the output member is populated from the session ARN instead. The per-call session half of the pair is what the OTHER member is modelled for: `assumeRoleId` is documented as "a unique identifier that contains the role ID, a colon (:), and the role session name", and the handler already builds it that way — so reporting the session ARN in `arn` makes both members name the session and nothing report the role.

## Evidence

MODEL (smithy_query query="doc" shape="AssumeRoleForPodIdentityResponse" member="assumedRoleUser"):
  "An object with the permanent IAM role identity and the temporary session name."
  "The ARN of the IAM role that the temporary credentials authenticate to."
MODEL (smithy_query query="doc" shape="AssumedRoleUser" member="arn"):
  "The ARN of the IAM role that the temporary credentials authenticate to."

CODE — the value actually returned, `services/service-com-amazonaws-eksauth-eksauthfrontend/src/ops/assume_role_for_pod_identity.rs:450-461`:
```
            assumed_role_user: AssumedRoleUser {
                // ... the `sts`
                // assumed-role ARN of the role the credentials authenticate to —
                // `arn:<partition>:sts::<account>:assumed-role/<role name>/<session
                // name>` ...
                arn: vended.assumed_role_user_arn,
                assume_role_id: vended.assume_role_id,
            },
```

CODE — what that value IS, `services/service-com-amazonaws-eksauth-eksauthfrontend/src/state/role_session.rs:333-338`:
```
fn assumed_role_user_arn(role: &ResolvedRole, session_name: &str) -> String {
    format!(
        "arn:{}:sts::{}:assumed-role/{}/{session_name}",
        role.partition, role.account, role.name
    )
}
```

CODE — the modelled value is already available beside it, `services/service-com-amazonaws-eksauth-eksauthfrontend/src/state/role_session.rs:142-144`:
```
    /// The ARN of the PERMANENT IAM role the session speaks for — the role at the END of
    /// the chain, as the record naming it spells it.
    pub role_arn: String,
```
and the handler persists exactly that into the session record one statement before building the answer, `src/ops/assume_role_for_pod_identity.rs:406-409`:
```
            // The role the session SPEAKS FOR — the end of the chain, ...
            assumed_role_arn: vended.role_arn.clone(),
```

TEST COVERAGE: the current (sts-ARN) value is pinned by `tests/all/assumed_role_user_is_the_session_identity.rs:7-14` ("the assumed-role user's `arn` is `arn:<partition>:sts::<account>:assumed-role/<role name>/<session name>`"), whose expectation helper `assumed_role_user_arn_of` (same file, line 56) composes that spelling. The suite that asserted the modelled rule was retired: `tests/all/assumed_role_user_is_the_permanent_role.rs:3-6` — "Retired. The rule this suite stated — `assumedRoleUser.arn` carrying the permanent IAM role ARN of the role a pod identity exchange vends a session of — is not what the operation answers". The already-FIXED bootstrap issue states the opposite of today's code as its done criterion: "`assumedRoleUser` = `AssumedRoleUser{arn, assumeRoleId}` where `arn` is the association's IAM role ARN" (20261021T210823Z-bootstrap-service-com-amazonaws-eksauth-eksauthfrontend.md).

## Steps to Reproduce

1. Seed a cluster `demo-cluster` and a pod identity association for namespace `default` / service account `my-sa` bound to `arn:aws:iam::000000000000:role/pod-role` through the state seam (as `tests/all/assume_role_for_pod_identity.rs` `Harness::seeded` does).
2. Mint a projected service account token for that pair and POST it to `/clusters/demo-cluster/assume-role-for-pod-identity`.
3. Read `assumedRoleUser.arn` from the 200 response.
4. Observe `arn:aws:sts::000000000000:assumed-role/pod-role/eks-demo-cluster-my-app-7d9f8-<uuid>`, not the association's IAM role ARN `arn:aws:iam::000000000000:role/pod-role` the model documents as "The ARN of the IAM role that the temporary credentials authenticate to".
5. Repeat the call: the member changes between calls (it carries the per-call session name), while the modelled "permanent IAM role identity" is stable.
