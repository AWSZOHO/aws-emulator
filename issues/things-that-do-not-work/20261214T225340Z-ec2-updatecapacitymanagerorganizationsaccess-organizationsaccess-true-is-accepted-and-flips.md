Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.op-contract-update-capacity-manager-organizations-access ec2.capacity-manager-organizations-access-toggle-scopes-metric-data
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.op-contract-update-capacity-manager-organizations-access|_error#9|AssertionError|raise AssertionError(
Issue-Key: ec2.capacity-manager-organizations-access-toggle-scopes-metric-data|run#8|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 0cbc1017944499eeaeac5d02cd63eae8e46e1273

# ec2: UpdateCapacityManagerOrganizationsAccess(OrganizationsAccess=true) is accepted and flips the account setting instead of refusing CapacityManager.OrganizationTrustedAccessDisabled

> _Note: this issue was identified against the code base at commit `0cbc1017944499eeaeac5d02cd63eae8e46e1273`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateCapacityManagerOrganizationsAccess

## Description
Cause 1 of 1: the Capacity Manager Organizations-access entitlement gate is missing, so turning Organizations access ON always succeeds on an account that is not an AWS Organizations management / delegated-administrator account, and the account-level OrganizationsAccess flag is mutated to true.

AWS: Smithy (services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json) models UpdateCapacityManagerOrganizationsAccess with required input member OrganizationsAccess (BoxedBoolean), plus DryRun and ClientToken, and output members CapacityManagerStatus (enum) / OrganizationsAccess (boolean); the operation declares no operation-specific errors, so the refusal is a service-common ec2Query error. Recorded behavior: on an account whose Capacity Manager was just enabled with OrganizationsAccess=false and which holds no Organizations trusted access, the call is REFUSED — error code `CapacityManager.OrganizationTrustedAccessDisabled` with the message `This account can't access Capacity Manager with AWS Organizations. Enable trusted access or use account mode.` That message is entirely fixed text for this error class — it carries no request- or state-derived values at all. The refusal leaves the setting untouched: a following GetCapacityManagerAttributes still reports OrganizationsAccess=false. (The same recordings show DryRun=true is correctly short-circuited with DryRunOperation "Request would have succeeded, but DryRun flag is set." — that leg passes today and is not part of this defect.)

Emulator: the call returns HTTP 200 with a success body `{CapacityManagerStatus: 'enabled', OrganizationsAccess: true}` (content-type text/xml;charset=UTF-8). No error is raised at all, and the account singleton is updated, so the subsequent independent GetCapacityManagerAttributes read reports OrganizationsAccess=true. Replay output: `AssertionError: expected a ClientError, but the call SUCCEEDED and returned {'CapacityManagerStatus': 'enabled', 'OrganizationsAccess': True, ... 'HTTPStatusCode': 200 ...}` and `AssertionError: UpdateCapacityManagerOrganizationsAccess(OrganizationsAccess=True) unexpectedly succeeded on an account that is not an AWS Organizations management/delegated-administrator account`.

Why: a client that uses this call to discover whether the account may operate Capacity Manager in organization mode is told yes when AWS says no. Code that branches on the CapacityManager.OrganizationTrustedAccessDisabled refusal (falling back to account mode, or surfacing "enable trusted access first") never takes that branch against the emulator, and every downstream read then runs against an account whose OrganizationsAccess is wrongly true — so organization-scoped Capacity Manager metric queries are exercised in a scope AWS would never have granted, and the negative/error path of that integration is never covered. The non-refusal is also an unintended state mutation: AWS guarantees the denied toggle is a no-op on the setting, while the emulator persists true.

Fix: the UpdateCapacityManagerOrganizationsAccess handler's validation/entitlement check in the ec2 service crate — the enable (OrganizationsAccess=true) path must, after the DryRun short-circuit, reject with the ec2Query error code CapacityManager.OrganizationTrustedAccessDisabled and AWS's fixed message when the calling account is not an Organizations management/delegated-administrator account with Capacity Manager trusted access, and must leave the Capacity Manager account-singleton state (OrganizationsAccess) unchanged on refusal.

Note: one further boundary of this operation — the disable leg, where OrganizationsAccess=false when organizations access was never on is refused InvalidParameterValue "Capacity Manager doesn't have organizations access enabled." — is asserted by op-contract-update-capacity-manager-organizations-access but was never reached, because the check aborts on the cause above; it should be confirmed when re-replaying. No existing open issue covers Capacity Manager (searches for 'capacity' / 'capacity-manager' return only ECS/Lambda/autoscaling capacity-provider and capacity-reservation issues).

Traces: ec2.op-contract-update-capacity-manager-organizations-access, ec2.capacity-manager-organizations-access-toggle-scopes-metric-data.

## Evidence
Check ec2.op-contract-update-capacity-manager-organizations-access (mismatch):
  expected: ClientError with Code='CapacityManager.OrganizationTrustedAccessDisabled', Message='This account can't access Capacity Manager with AWS Organizations. Enable trusted access or use account mode.'
  actual:   HTTP 200, body {'CapacityManagerStatus': 'enabled', 'OrganizationsAccess': True}
  replay detail: AssertionError: expected a ClientError, but the call SUCCEEDED and returned {'CapacityManagerStatus': 'enabled', 'OrganizationsAccess': True, 'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'text/xml;charset=UTF-8', ...}}}

Check ec2.capacity-manager-organizations-access-toggle-scopes-metric-data (mismatch):
  expected: the toggle is refused CapacityManager.OrganizationTrustedAccessDisabled and GetCapacityManagerAttributes still reports OrganizationsAccess=False
  actual:   the toggle succeeds
  replay detail: AssertionError: UpdateCapacityManagerOrganizationsAccess(OrganizationsAccess=True) unexpectedly succeeded on an account that is not an AWS Organizations management/delegated-administrator account

Both checks first confirm the positive control: EnableCapacityManager(OrganizationsAccess=False) succeeds and GetCapacityManagerAttributes reports CapacityManagerStatus='enabled', OrganizationsAccess=False — so the divergence is isolated to the enable-Organizations-access refusal, not to Capacity Manager being unavailable. Note the DryRun leg of the op-contract check passes (DryRunOperation, 'Request would have succeeded, but DryRun flag is set.'), which places the missing gate after the DryRun short-circuit.

## Steps to Reproduce
1. ec2:GetCapacityManagerAttributes — if it refuses with CapacityManager.Disabled, call ec2:EnableCapacityManager(OrganizationsAccess=false).
2. ec2:GetCapacityManagerAttributes — observe CapacityManagerStatus='enabled', OrganizationsAccess=false (positive control passes).
3. ec2:UpdateCapacityManagerOrganizationsAccess(OrganizationsAccess=true, DryRun=true) — observe DryRunOperation 'Request would have succeeded, but DryRun flag is set.' (correct today).
4. ec2:UpdateCapacityManagerOrganizationsAccess(OrganizationsAccess=true) from an account that is not an Organizations management/delegated-administrator account.
   Expected: refusal with code CapacityManager.OrganizationTrustedAccessDisabled and message 'This account can't access Capacity Manager with AWS Organizations. Enable trusted access or use account mode.'
   Actual: HTTP 200 with {CapacityManagerStatus: 'enabled', OrganizationsAccess: true}.
5. ec2:GetCapacityManagerAttributes again.
   Expected: OrganizationsAccess still false (the refusal is a no-op).
   Actual: OrganizationsAccess is true — the denied toggle mutated the account setting.
6. Re-replay: ec2.op-contract-update-capacity-manager-organizations-access and ec2.capacity-manager-organizations-access-toggle-scopes-metric-data.
