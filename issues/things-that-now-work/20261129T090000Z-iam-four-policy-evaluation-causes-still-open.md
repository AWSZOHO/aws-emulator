Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam.condition-key-presence-per-service-through-null-session-policies iam.bucket-policy-grant-to-role-session-or-account-under-a-boundary-or-session-policy iam.deny-not-principal-levels-in-queue-and-bucket-policies iam.op-contract-resync-mfa-device iam.principal-arn-of-a-role-under-a-path-in-trust-and-resource-conditions iam.session-of-a-deleted-role-against-resource-policies iam.unqualified-operator-on-multivalued-key-never-matches
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam.condition-key-presence-per-service-through-null-session-policies|run#50|AssertionError|assert not wrong, text.replace(account, "<account>")
Issue-Key: iam.bucket-policy-grant-to-role-session-or-account-under-a-boundary-or-session-policy|_await_marker#19|AssertionError|raise AssertionError(
Issue-Key: iam.deny-not-principal-levels-in-queue-and-bucket-policies|_await_version#21|AssertionError|raise AssertionError(
Issue-Key: iam.op-contract-resync-mfa-device|_wait_past_totp_window#15|Timeout|time.sleep(1)
Issue-Key: iam.principal-arn-of-a-role-under-a-path-in-trust-and-resource-conditions|_await#27|Timeout|raise AssertionError(f"{what}: not reached within {_WAIT_S}s")
Issue-Key: iam.session-of-a-deleted-role-against-resource-policies|_make_role#37|Timeout|ctx.on_cleanup(_teardown(lambda: iam.delete_role_policy(RoleName=name, PolicyName=_POLICY),
Issue-Key: iam.unqualified-operator-on-multivalued-key-never-matches|_until_allowed#19|TimeoutError|raise TimeoutError("an allowed TagQueue: the run budget ended first; not graded")
Issue-Commit: cc8c6d4514b1c20009096c9d1c08086c7dabca5f

# iam: four policy-evaluation causes still open — the two ORGANIZATION condition keys, the account-root and NotPrincipal resource-policy grants, and four propagation polls that never settle

> _Provenance: these are the causes of
> `20261128T090000Z-iam-five-policy-evaluation-causes-still-open.md` that its fix did NOT close.
> That issue is resolved for one of its five causes — a deleted user's credential still accepted at
> two services, trace id `iam.session-token-of-a-deleted-user-against-resource-policies`, which now
> passes — and for four of the six condition keys of its first cause; its report has moved to
> `issues/things-that-now-work/`. The keys above are re-filed here unchanged so a later scan still
> owns them. The findings below are what that fix established while tracing them; nothing here is
> fixed._

## Operation
AssumeRole

## Description

=== Cause 1 of 4: the two ORGANIZATION condition keys are absent from every per-service request context ===
AWS: `aws:PrincipalOrgID` and `aws:ResourceOrgID` are "included in the request context only if the
principal is a member of an organization" (IAM User Guide, "AWS global condition context keys"), so
in the recorded account — which belongs to one — a session policy of the form
`{Effect: Deny, Action: "*", Resource: "*", Condition: {Null: {<key>: "true"}}}` does NOT match and
every probe (`dynamodb:DescribeTable`, `s3:ListBucket`, …) succeeds.
Emulator: AWS Organizations is opt-in per account and this emulator's one account belongs to NO
organization until `organizations:CreateOrganization` records one — which is the same rule
`core/router/tests/all/account_standalone_identity_without_an_organization.rs` pins for
`organizations:DescribeOrganization`. For a standalone account the request context carries no value
for either key however the gate publishes it, so the `Null` clause HOLDS and the `Deny` refuses:
`('AccessDeniedException', 'User: <role>/… is not authorized to perform: dynamodb:DescribeTable on
resource: <table> with an explicit deny in a session policy')`.
What is left to decide, and why it is a decision rather than a defect in a gate: whether the one
account this emulator serves should belong to an organization by DEFAULT. Nothing smaller closes
this cause — publishing the two keys with no value in DynamoDB's and S3's gates (as
`services/service-com-amazonaws-sqs-amazonsqs/src/state/authorization.rs` already does, reading AWS
Organizations' own store) leaves the clause decided from their ABSENCE, which refuses exactly as the
undecided reading does. Making the account a member by default changes what
`organizations:DescribeOrganization`, `organizations:CreateOrganization` and Account Management's
standalone-account refusals answer, so it belongs to those services' own records.
Traces: iam.condition-key-presence-per-service-through-null-session-policies.

=== Cause 2 of 4: an S3 bucket policy granting the account-root principal never becomes effective ===
AWS: when the caller's identity-based grant is withheld by a permissions boundary or a session
policy, a bucket policy naming the caller's ACCOUNT (`arn:aws:iam::<account>:root`) delegates to the
account, so the identity-based policy still has to allow the action; the read is then refused
`AccessDenied` with `... because no identity-based policy allows the s3:GetObject action`. When the
bucket policy instead names the ROLE, the refusal must name the withholding policy type
(`permissions boundary` / `session policy`), and when it names the SESSION the read succeeds.
Emulator: the `account` form never settles — the check's poll runs its full 150 s and the last
observation is `('AccessDenied', 'OK')`, a two-legged tuple whose legs are the boundary-withheld and
the session-policy-withheld reads of the same version. One leg therefore answers the other's
outcome: the gate to read is
`services/service-com-amazonaws-s3-amazons3/src/service/request_authorization.rs`'s `denial`, whose
ladder returns on a resource-based grant before the credential's own scope is consulted, and
`Caller::scope` beside it.
Traces: iam.bucket-policy-grant-to-role-session-or-account-under-a-boundary-or-session-policy.

=== Cause 3 of 4: a Deny with NotPrincipal in a queue or bucket policy never becomes effective at the account+role level ===
AWS: `NotPrincipal` with `Effect: Deny` in an SQS queue policy or an S3 bucket policy denies
everyone EXCEPT the listed principals, matched at each principal level (account root, role ARN,
assumed-role session ARN).
Emulator: one of the four graded calls stays denied for 180 s — last observation
`('OK', 'OK', 'AccessDenied', 'OK')`.
What was ruled out while tracing it: `::service_common::iam_authorization::names_principal` already
decides `NotPrincipal` as `hit != negated` over every spelling it is handed, and both gates already
hand it the session ARN, the role ARN, the account root ARN and the bare account id for a DENY
(`sqs/src/state/authorization.rs`'s `authorize_in_context`,
`s3/src/service/request_authorization.rs`'s `Caller::denied_spellings`). So the cause is elsewhere —
the next thing to check is which operation each of the four graded calls is, and whether AWS lifts
such a `Deny` only where EVERY level of the requester is listed.
Traces: iam.deny-not-principal-levels-in-queue-and-bucket-policies.

=== Cause 4 of 4: ResyncMFADevice and three propagation polls never settle ===
AWS: `ResyncMFADevice` takes two consecutive TOTP codes for the device and either resynchronises it
(200) or is refused `InvalidAuthenticationCode` with `Authentication code for device is not
valid.`; and a trust-policy or identity-policy change becomes effective within seconds, which is all
the three polls below absorb. (a) A trust policy naming a role under a PATH as the principal admits
`AssumeRole` for that role's sessions; (b) a session minted from a role that is then DELETED stops
being honoured against resource policies; (c) a policy that allows `sqs:TagQueue` makes `TagQueue`
succeed.
Emulator: none reaches a verdict — the MFA check and (a) and (b) end `Check timed out after 60.0s`,
and (c) ends `TimeoutError: an allowed TagQueue: the run budget ended first; not graded`.
What was ruled out while tracing them: `ResyncMFADevice` is implemented
(`services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/resync_mfa_device.rs`),
authenticates a PAIR of codes over a wider resync span than an enable, records nothing until a pair
is accepted and refuses a pair at or before the step the last synchronisation recorded; a role under
a path resolves through `sts::state::parse_role_arn`, `IamState::principal_sourced_policies` and
SQS's `role_arn_of_session`. Leg (b) MOVED under the previous fix — Amazon SQS now refuses a session
whose role is gone ahead of every operation
(`services/service-com-amazonaws-sqs-amazonsqs/src/service/credential_admission.rs`) — and the check
now times out one frame later, in its own `_send`. The replay reports only the checks' own harness
frames and the last observation, which is not enough to place a cause: the next step is the check
sources, not more code reading.
Traces: iam.op-contract-resync-mfa-device,
iam.principal-arn-of-a-role-under-a-path-in-trust-and-resource-conditions,
iam.session-of-a-deleted-role-against-resource-policies,
iam.unqualified-operator-on-multivalued-key-never-matches.

## Steps to Reproduce
1. Cause 1: CreateRole, AssumeRole with a session policy
   `[{Allow *}, {Deny *, Condition: {Null: {<key>: "true"}}}]` for aws:PrincipalOrgID and
   aws:ResourceOrgID. With that session call dynamodb:DescribeTable and s3:ListBucket; both must
   succeed, and observed both are denied with the explicit-session-policy-deny message. The four
   other keys of the original matrix (aws:SourceIp, aws:SecureTransport, aws:ViaAWSService,
   aws:CalledVia) now answer correctly.
2. Cause 2: put an identity policy on a role allowing s3:GetObject but withhold it with a
   permissions boundary and, separately, with a session policy; PutBucketPolicy naming
   `arn:aws:iam::<account>:root` as Principal; GetObject as that session and poll — both legs must
   settle (AccessDenied naming the identity-based policy); observed the account form never settles
   within 150 s, one leg answering OK.
3. Cause 3: put an SQS queue policy and an S3 bucket policy each with
   `{Effect: Deny, NotPrincipal: {AWS: [<account root>, <role arn>]}, Action: *, Resource: *}`;
   call both services as that role; observed one of the four graded calls stays AccessDenied for
   180 s.
4. Cause 4: (a) CreateVirtualMFADevice + EnableMFADevice, then ResyncMFADevice with two
   consecutive TOTP codes and with a bad code — both must answer promptly (200 /
   InvalidAuthenticationCode 'Authentication code for device is not valid.'); (b) CreateRole under
   `/sim2real/behav/` and a second role whose trust policy names it, then AssumeRole and poll;
   (c) AssumeRole a role, DeleteRole it, then use the session against a resource policy and poll;
   (d) attach a policy allowing sqs:TagQueue and poll TagQueue until allowed. All must settle
   within seconds; observed none does.
