Issue-Severity: CRITICAL
Issue-Gap-Class: missing
Issue-Finder-Service: com.amazonaws.coda#CODA_20261007
Issue-Commit: 6cc2e9a93676f96248d1933438dbbde746d249a4

# Bootstrap the coda emulator

_Filed: 2026-12-15T21:55:18Z_
_Operation: service-com-amazonaws-coda-coda-20261007 | Class: missing_

> _Note: this issue was identified against the code base at commit `6cc2e9a93676f96248d1933438dbbde746d249a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every one of the 37 operations in this crate is an unmodified scaffold that answers HTTP 501 `NotImplemented` and holds no state (all 38 files under `src/ops/` carry the `//! SCAFFOLDED, NOT IMPLEMENTED:` header). Implement a FIRST, SMALL slice: the service-provider delegation happy path, statefully, so a realistic client script works end-to-end.

### Happy path (implement these 6, in this order)

1. **CreateCapability** — in: `Name` (required), `Type` (`DELEGATION_AND_ACCESS|DELEGATION_ONLY`, required), `Description`, `DefaultRoleName`, `ManagedPolicyArns`, `PolicyDocument`, `ParameterDefinitions`, `Tags`. out: `Capability` (CapabilityDetail, required) — must mint a `CapabilityArn` matching `^arn:aws[a-z0-9-]*:coda::(aws|[0-9]{12}):capability/[a-z0-9]{1,64}$`, set `OwnerType=SERVICE_PROVIDER`, `CreatedAt`/`UpdatedAt`, and PERSIST the record.
2. **CreatePackage** — in: `Name` (required), `CapabilityArns` (len 1..50, required), `Description`, `Tags`. out: `Package` (PackageDetail, required) with a minted `PackageArn`, `OwnerType`, `CapabilityArns` echoed FROM the stored capabilities. Each ARN in `CapabilityArns` must resolve against stored capabilities; an unknown one is `ResourceNotFoundException`.
3. **CreateAccessGroup** — in: `Name` (required), `Description`, `Tags`. out: `AccessGroup` (AccessGroupDetail, required) with minted `AccessGroupArn`, `Name`, `CreatedAt`, `UpdatedAt`, `Description`, `Tags`, persisted.
4. **CreateDelegation** — in: `PackageArn` (required), `DefaultAccessGroupArn` (required), `Target` (DelegationTarget union: `Account` | `Organization` | `OrganizationalUnits`, required), `ExpiresAt` (required), `TargetName`, `Message`, `Description`, `CapabilityParameters`, `RoleTags`, `Tags`. out: `Delegation` (DelegationDetail, required) with minted `DelegationArn`, `Status=REQUESTED`, `TargetAccountId` derived from `Target`, `CreatedAt`/`UpdatedAt`/`ExpiresAt`, and the stored `PackageArn`/`DefaultAccessGroupArn`. Unknown `PackageArn` or `DefaultAccessGroupArn` → `ResourceNotFoundException`.
5. **GetDelegation** — in: `DelegationArn` (required). out: `Delegation` (DelegationDetail, required) + `Capabilities` (list<DelegationCapability>). Must return exactly what step 4 stored (not a freshly fabricated struct); unknown ARN → `ResourceNotFoundException`.
6. **CancelDelegation** — in: `DelegationArn` (required). out: `Delegation` (DelegationDetail, required) with `Status=CANCELLED` and a bumped `UpdatedAt`, persisted, so a subsequent GetDelegation also reports `CANCELLED`. Per the model, `CANCELLED` means "The service provider canceled the delegation before it was accepted", so cancelling a delegation that is not `REQUESTED` is `ConflictException`; unknown ARN → `ResourceNotFoundException`.

Every one of these must compute its response from persisted state. No canned bodies, no echoing the input back without storing it, no minting an ARN that is never recorded. A create followed by a get must return what was created, and the cancel must be visible to the next reader.

### State Model

Add to `ComAmazonawsCodaCoda20261007State` in `src/state.rs`:

- `capabilities: HashMap<String /*CapabilityArn*/, Capability { arn, owner_type, name, description, r#type, default_role_name, managed_policy_arns: Vec<String>, policy_document: Option<String>, parameter_definitions: Vec<CapabilityParameterDefinition>, tags: HashMap<String,String>, created_at, updated_at }>`
- `packages: HashMap<String /*PackageArn*/, Package { arn, owner_type, name, description, capability_arns: Vec<String>, tags, created_at, updated_at }>`
- `access_groups: HashMap<String /*AccessGroupArn*/, AccessGroup { arn, name, description, tags, policy_document: Option<String>, created_at, updated_at }>`
- `delegations: HashMap<String /*DelegationArn*/, Delegation { arn, package_arn, default_access_group_arn, target: DelegationTarget, target_account_id, target_name, status: DelegationStatus, status_reason, renewal_status, proposed_expires_at, description, message, expires_at, accepted_at, revoked_at, created_at, updated_at, capability_parameters, role_tags, tags, acceptance_acknowledgments }>`
- `client_tokens: HashMap<String /*ClientToken*/, String /*resulting resource ARN*/>` so a retried create with the same `@idempotencyToken` returns the first result instead of a second resource.
- Monotonic id counters (or a deterministic generator) producing the `[a-z0-9]{1,64}` suffix each ARN pattern requires, and a single ARN-building helper shared by all four create paths.

Operations outside this slice (ListDelegations/ListPackages/ListCapabilities/ListAccessGroups, AcceptDelegation, RejectDelegation, RevokeDelegation, the renewal family, capability grants, linked accounts, settings, tagging) stay at 501 and are filed separately.

## Evidence

OPERATIONS.md:3 — "37 operations from `smithy-model/com-amazonaws-coda-coda-20261007.json`"; all 38 files under `services/service-com-amazonaws-coda-coda-20261007/src/ops/` match `//! SCAFFOLDED, NOT IMPLEMENTED: this operation answers HTTP 501 `NotImplemented`` (e.g. `src/ops/create_delegation.rs:4`, `src/ops/get_delegation.rs:4`, `src/ops/cancel_delegation.rs:4`), so nothing is implemented.

Contract quoted from the model:
- OPERATIONS.md:63-65 (CreateCapability) — "**Input:** ... `Name` (..., required), `Type` (CapabilityType, one of: DELEGATION_AND_ACCESS | DELEGATION_ONLY, required) ... **Output:** `Capability` (CapabilityDetail, required)".
- OPERATIONS.md:82-84 (CreatePackage) — "`Name` (..., required), `CapabilityArns` (list<string>, len 1..50, required) ... **Output:** `Package` (PackageDetail, required)"; errors include `ResourceNotFoundException (HTTP 400)`.
- OPERATIONS.md:57-59 (CreateAccessGroup) — "**Output:** `AccessGroup` (AccessGroupDetail, required)".
- OPERATIONS.md:69-71 (CreateDelegation) — "`PackageArn` (..., required), `DefaultAccessGroupArn` (..., required), `Target` (DelegationTarget, required), `ExpiresAt` (timestamp, required) ... **Output:** `Delegation` (DelegationDetail, required)".
- OPERATIONS.md:144-147 (GetDelegation) — "**Traits:** @readonly ... **Output:** `Delegation` (DelegationDetail, required), `Capabilities` (list<DelegationCapability>, len ..50)".
- OPERATIONS.md:50-53 (CancelDelegation) — "**Traits:** @idempotent ... **Output:** `Delegation` (DelegationDetail, required)".
- smithy_query shape DelegationStatus: `REQUESTED` = "The delegation is offered, and the customer has not accepted or rejected it."; `CANCELLED` = "The service provider canceled the delegation before it was accepted." — this fixes the create→cancel transition.
- smithy_query shape DelegationDetail: `DelegationArn`, `PackageArn`, `TargetAccountId`, `Status`, `ExpiresAt`, `CreatedAt`, `UpdatedAt` are all `required: true`, so the stored record must carry them.
- README.md:38-42 — "Every generated stub starts out **scaffolded, not implemented** ... It deliberately does not return an empty success — a hollow `200` with a zeroed body is indistinguishable from a real implementation".
- Wire protocol: OPERATIONS.md:10-11 — "**Protocol:** `awsJson1_0`", "`POST /` with header `X-Amz-Target: CODA_20261007.<OperationName>`".

## Steps to Reproduce

1. Start the emulator and point an awsJson1_0 client at it (POST / with X-Amz-Target: CODA_20261007.<Op>).
2. CreateCapability {Name: "read-only", Type: "DELEGATION_AND_ACCESS", DefaultRoleName: "CodaReadOnly"} → expect 200 with Capability.CapabilityArn matching ^arn:aws[a-z0-9-]*:coda::[0-9]{12}:capability/[a-z0-9]{1,64}$ and OwnerType=SERVICE_PROVIDER; today it is HTTP 501 NotImplemented.
3. CreatePackage {Name: "starter", CapabilityArns: [<arn from step 2>]} → expect 200 with Package.CapabilityArns containing that ARN.
4. CreateAccessGroup {Name: "default-group"} → expect 200 with AccessGroup.AccessGroupArn, CreatedAt, UpdatedAt.
5. CreateDelegation {PackageArn: <step 3>, DefaultAccessGroupArn: <step 4>, Target: {Account: "123456789012"}, ExpiresAt: <now+30d>, Description: "demo"} → expect 200 with Delegation.Status == "REQUESTED", TargetAccountId == "123456789012" and a minted DelegationArn.
6. GetDelegation {DelegationArn: <step 5>} → expect the SAME PackageArn, Target, ExpiresAt, Description and Status=REQUESTED that step 5 returned (proves state is persisted, not fabricated per call).
7. CancelDelegation {DelegationArn: <step 5>} → expect 200 with Status == "CANCELLED"; then GetDelegation again and expect Status == "CANCELLED" with a later UpdatedAt.
8. CreateDelegation with an unknown PackageArn → expect ResourceNotFoundException (HTTP 400), not 501 and not a success.
9. GetDelegation with an unknown but pattern-valid DelegationArn → expect ResourceNotFoundException (HTTP 400).
