Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup-external.appliance-tag-map-past-its-bounds-rejected backup-external.appliance-tag-request-for-unknown-id-rejected backup-external.pending-appliance-force-delete-rejected backup-external.pending-appliance-refuses-unknown-nodes-and-unissued-provider-arns backup-external.pending-appliance-rejects-empty-agent-upgrade-window backup-external.create-appliance-client-token-over-64-chars-rejected backup-external.create-appliance-rejects-user-arn-as-appliance-role backup-external.list-appliances-pages-one-at-a-time-with-issued-token backup-external.list-appliances-small-pages-concatenate-to-the-default-listing backup-external.create-appliance-client-token-reused-with-other-parameters-rejected backup-external.create-appliance-role-without-platform-permission-rejected backup-external.pending-appliance-refuses-malformed-tag-key-hour-and-arn
Issue-Shape-Id: com.amazonaws.backupexternal#BackupExternal
Issue-Key: backup-external.appliance-tag-map-past-its-bounds-rejected|run#13|AssertionError|assert isinstance(image, str) and re.fullmatch(r"ami-[0-9a-f]{8}(?:[0-9a-f]{9})?", image), (
Issue-Key: backup-external.appliance-tag-request-for-unknown-id-rejected|run#16|AssertionError|assert isinstance(created.get("Image"), str) and created["Image"], "CreateAppliance returned no Image"
Issue-Key: backup-external.pending-appliance-force-delete-rejected|run#18|AssertionError|assert bool(created.get("Image")), "CreateAppliance returned no Image for an EC2 appliance"
Issue-Key: backup-external.pending-appliance-refuses-unknown-nodes-and-unissued-provider-arns|run#15|AssertionError|assert isinstance(created.get("Image"), str) and created["Image"], (
Issue-Key: backup-external.pending-appliance-rejects-empty-agent-upgrade-window|run#13|AssertionError|assert re.fullmatch(r"ami-[0-9a-f]{8,17}", image), (
Issue-Key: backup-external.create-appliance-client-token-over-64-chars-rejected|run#11|AssertionError|assert got == (
Issue-Key: backup-external.create-appliance-rejects-user-arn-as-appliance-role|run#13|AssertionError|assert refusal == (
Issue-Key: backup-external.list-appliances-pages-one-at-a-time-with-issued-token|run#19|AssertionError|assert refusal == (
Issue-Key: backup-external.list-appliances-small-pages-concatenate-to-the-default-listing|run#19|AssertionError|assert got == ("ValidationException", "Invalid NextToken"), f"an unissued token gave {got!r}"
Issue-Key: backup-external.create-appliance-client-token-reused-with-other-parameters-rejected|_refusal#16|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {sorted(result)!r}")
Issue-Key: backup-external.create-appliance-role-without-platform-permission-rejected|_refusal#18|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded with keys {sorted(result)!r}")
Issue-Key: backup-external.pending-appliance-refuses-malformed-tag-key-hour-and-arn|_refusal#25|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {sorted(result)!r}")
Issue-Finder-Service: com.amazonaws.backupexternal#BackupExternal
Issue-Trace-Services: com.amazonaws.backupexternal#BackupExternal
Issue-Commit: 8b2425fb9ce56669dfcc40aefb51b1699ae096aa

# backup-external: CreateAppliance omits Image, skips role/idempotency/tag validation, and mis-words ValidationException messages (6 causes)

> _Note: this issue was identified against the code base at commit `8b2425fb9ce56669dfcc40aefb51b1699ae096aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAppliance

## Description
Six distinct root causes in the backup-external emulator, all grounded in failing behavioral checks. No existing open issue covers any of them (list_existing_issues for 'backup-external'/'backupexternal' returns nothing); the six checks the suite marked ALREADY FILED (GetAgentDownload, PutAgentUpgradeSettings, GetActivationCredentials, GetAgentUpgradeSettings, ListTags, TagResource scaffold stubs) are deliberately excluded from this bundle.

Cause 1 of 6: CreateAppliance never returns Image.
AWS: Smithy CreateApplianceOutput.Image (target SensitiveString, optional) is documented as "The appliance image to deploy: the Amazon Machine Image (AMI) ID for an EC2 appliance, or the URL to download the Open Virtual Appliance (OVA) image for a VMWARE appliance." For EnvironmentType=EC2 the value is an AMI id of the form ami-<8 to 17 lowercase hex digits>.
Emulator: Image is hard-coded absent. services/service-com-amazonaws-backupexternal-backupexternal/src/ops/create_appliance.rs builds the response in created_output() with `image: None` (and `aws_ova_image_root_certificate_download_url: None`), with a comment asserting the emulator ships no such artifact. Replays report "Image for an EC2 appliance is not an AMI ID (NoneType, 0 chars)" and "CreateAppliance returned no Image".
Why: a caller that deploys an EC2 appliance has nothing to launch — the AMI id is the only output identifying the image to boot, so any deployment flow reading created["Image"] gets None and cannot proceed. Nothing about the image needs to exist for the field to be well-formed; AWS always answers one for an EC2 create.
Fix: the CreateAppliance handler's response construction (created_output), which must synthesize a deterministic, well-formed image value per EnvironmentType — an `ami-` + hex id for EC2, an OVA download URL for VMWARE — and persist it on the stored appliance so a ClientToken replay answers the same value.
Traces: backup-external.appliance-tag-map-past-its-bounds-rejected, backup-external.appliance-tag-request-for-unknown-id-rejected, backup-external.pending-appliance-force-delete-rejected, backup-external.pending-appliance-refuses-unknown-nodes-and-unissued-provider-arns, backup-external.pending-appliance-rejects-empty-agent-upgrade-window.

Cause 2 of 6: constraint-violation ValidationException messages echo the offending value.
AWS: for this service the validation message's fixed text is "1 validation error detected: Value at '<member>' failed to satisfy constraint: <constraint clause>" — the offending value is NOT interpolated. The variable parts are the member name as the wire spells it (lowerCamel: clientToken, applianceIamRoleArn, nextToken, tags, resourceArn, startHourUtc) and the constraint clause taken from the model: for CreateApplianceInput.ClientToken (@length 1..64) "Member must have length less than or equal to 64"; for CreateApplianceInput.ApplianceIamRoleArn (target RoleArn, @pattern) "Member must satisfy regular expression pattern: ^arn:aws[a-z0-9-]{0,30}:iam::[0-9]{12}:role/[a-zA-Z0-9+=,.@_/-]+$"; for ListAppliancesInput.NextToken (@length 1..5000) "Member must have length less than or equal to 5000". HTTP 400, code ValidationException.
Emulator: emits the same text with the rejected value spliced in — "1 validation error detected: Value 'ttt…t' at 'clientToken' failed to satisfy constraint: Member must have length less than or equal to 64"; "1 validation error detected: Value 'arn:aws:iam::<account>:user/<name>' at 'applianceIamRoleArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws[a-z0-9-]{0,30}:iam::[0-9]{12}:role/[a-zA-Z0-9+=,.@_/-]+$"; "1 validation error detected: Value 'TTT…T… [5001 bytes]' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 5000". The code (ValidationException) and status are right; only the message's fixed text diverges. (The quoted values above are this run's fill-ins, not part of the requirement.)
Why: clients and tests that match on the documented message text never match, and the emulator leaks a client token — a credential-class value — back into an error body, where AWS deliberately suppresses it.
Fix: the shared constraint-validation message builder used by the centralized deserialize→validate step for this service: drop the "Value '<value>' " interpolation and emit "Value at '<member>'" for length, range and pattern violations alike.
Traces: backup-external.create-appliance-client-token-over-64-chars-rejected, backup-external.create-appliance-rejects-user-arn-as-appliance-role, backup-external.list-appliances-pages-one-at-a-time-with-issued-token.

Cause 3 of 6: wrong message for a NextToken this service did not issue.
AWS: ListAppliances refuses an unissued continuation token with code ValidationException, HTTP 400, and message "Invalid NextToken" — entirely fixed text, no request values.
Emulator: answers ValidationException with "The request contains invalid parameters: nextToken is not a continuation token this operation issued." The refusal itself is correct; its wording is not. Built at services/service-com-amazonaws-backupexternal-backupexternal/src/ops/list_appliances.rs via invalid_parameter(NEXT_TOKEN_MEMBER, "is not a continuation token this operation issued").
Why: a paginating client that distinguishes a stale/expired token from other validation faults by its message text cannot recognise this one, and retry logic keyed on "Invalid NextToken" never fires.
Fix: the ListAppliances handler's unissued-token branch — emit the fixed message "Invalid NextToken" instead of the generic invalid_parameter template.
Traces: backup-external.list-appliances-small-pages-concatenate-to-the-default-listing.

Cause 4 of 6: ClientToken reused with different request parameters is accepted instead of refused.
AWS: CreateAppliance is @idempotent with an @idempotencyToken ClientToken. Replaying the SAME parameters under a token already used returns the first appliance; reusing that token with DIFFERENT parameters is refused with code ValidationException, HTTP 400, message "The clientToken was already used with different request parameters." (fixed text, no variable parts), and creates nothing.
Emulator: the call succeeds, returning a response carrying ApplianceArn/CreatedAt/ActivationToken/ActivationTokenExpiresAt. The handler (create_appliance.rs) looks the token up with store.appliance_for_client_token(&region, token) and, on a hit, returns created_output(appliance) without comparing any request member against the stored record — so a mismatched replay is silently treated as a plain replay rather than a conflict.
Why: the idempotency contract is inverted — a client that accidentally reuses a token with changed parameters is told its new request succeeded while the service applied the old one, so the caller believes an appliance exists with parameters nothing ever stored.
Fix: the CreateAppliance handler's idempotency lookup plus the stored appliance state: persist the request fingerprint (name, environment type, role ARN, node fault tolerance, network configuration, tags) alongside the client token and, on a token hit whose fingerprint differs, return ValidationException with that message and write nothing.
Traces: backup-external.create-appliance-client-token-reused-with-other-parameters-rejected.

Cause 5 of 6: the appliance IAM role is never checked for assumability or the platform permission.
AWS: CreateAppliance evaluates the role named by ApplianceIamRoleArn before minting anything and refuses with code ValidationException, HTTP 400 and one of these fixed messages: "Appliance IAM Role cannot be assumed by AWS Backup External. Update its trust policy and retry in a few seconds." when the trust policy does not let backup-external.amazonaws.com assume it, and "Appliance IAM Role does not have the backup-external:AppliancePlatform permission. Grant it and retry in a few seconds." when the role is assumable but lacks that action. Both are fixed text with no request values. Nothing is created for the refused request.
Emulator: a role holding only cloudwatch:PutMetricData (no backup-external:AppliancePlatform) is accepted — the create succeeds and returns ApplianceArn/CreatedAt/ActivationToken/ActivationTokenExpiresAt, and the appliance appears in ListAppliances. create_appliance.rs stores input.appliance_iam_role_arn verbatim and performs no role resolution at all.
Why: the role-propagation handshake every real deployment implements (retry while the service answers these two messages, then proceed) never engages; a caller that mis-scoped its role gets a PENDING appliance that could never activate, instead of the 400 telling it what to grant.
Fix: CreateAppliance's pre-mint validation — resolve the named role against the emulated IAM state, check its trust policy for backup-external.amazonaws.com (sts:AssumeRole/sts:TagSession) and its policies for backup-external:AppliancePlatform, and return ValidationException with the corresponding fixed message, storing nothing.
Traces: backup-external.create-appliance-role-without-platform-permission-rejected.

Cause 6 of 6: AwsTagMap keys are not validated against their charset and length bounds.
AWS: Smithy AwsTagMap key target TagKey carries @length(min 1, max 128) and @pattern ^[\p{L}\p{Z}\p{N}_.:/=+\-@]*$. A CreateAppliance whose Tags map holds a key outside that charset (e.g. one containing '#') is refused with code ValidationException, HTTP 400 and the message "1 validation error detected: Value at 'tags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\p{L}\p{Z}\p{N}_.:/=+\-@]*]" — all fixed text except the member name 'tags' and the bounds, which come from the model. Nothing is created.
Emulator: the request succeeds, answering ApplianceArn/CreatedAt/ActivationToken/ActivationTokenExpiresAt, and the appliance is listed; map-key constraints are evaluated nowhere, while a key inside the charset ("team:a/b=c+d-e@f.g h") is correctly accepted.
Why: tag keys AWS would never store are persisted, so a caller that later reads or copies those tags to a real account hits a refusal the emulator never predicted, and tag-validation negative tests pass against the emulator while failing against AWS.
Fix: the centralized input validation for map shapes (AwsTagMap) in this service's validate step, so every operation taking Tags enforces the key length/pattern and the value length/pattern and renders the aggregated "Map keys must satisfy constraint: [...]" message.
Traces: backup-external.pending-appliance-refuses-malformed-tag-key-hour-and-arn.

## Evidence
Suite: 1/22 passed (4.5%) for backup-external; 13 mismatched, 8 errored.

Cause 1 — expected: created["Image"] matches ^ami-[0-9a-f]{8,17}$ for EnvironmentType=EC2. Actual: AssertionError "Image for an EC2 appliance is not an AMI ID (NoneType, 0 chars)" / "CreateAppliance returned no Image" / "an EC2 appliance's Image is not an AMI id (0 chars)". Source: created_output() in src/ops/create_appliance.rs sets `image: None`.

Cause 2 — expected: ("ValidationException", "1 validation error detected: Value at 'clientToken' failed to satisfy constraint: Member must have length less than or equal to 64"). Actual: ("ValidationException", "1 validation error detected: Value 'ttttttttttttttttttttttttttttttttttttttttttttttttttttttttttttttttt' at 'clientToken' failed to satisfy constraint: Member must have length less than or equal to 64").
Expected: ("ValidationException", "1 validation error detected: Value at 'applianceIamRoleArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws[a-z0-9-]{0,30}:iam::[0-9]{12}:role/[a-zA-Z0-9+=,.@_/-]+$"). Actual: same text with "Value 'arn:aws:iam::000000000000:user/<name>' at 'applianceIamRoleArn'".
Expected: ("ValidationException", "1 validation error detected: Value at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 5000"). Actual: same text with the 5001-character token spliced in after "Value ".

Cause 3 — expected: ("ValidationException", "Invalid NextToken"). Actual: ("ValidationException", "The request contains invalid parameters: nextToken is not a continuation token this operation issued.").

Cause 4 — expected: ("ValidationException", "The clientToken was already used with different request parameters."). Actual: AssertionError "expected a refusal, but the call succeeded: ['ActivationToken', 'ActivationTokenExpiresAt', 'ApplianceArn', 'CreatedAt', 'ResponseMetadata']".

Cause 5 — expected: ("ValidationException", "Appliance IAM Role does not have the backup-external:AppliancePlatform permission. Grant it and retry in a few seconds.") with HTTP 400 and no appliance listed. Actual: AssertionError "expected a refusal, but the call succeeded with keys ['ActivationToken', 'ActivationTokenExpiresAt', 'ApplianceArn', 'CreatedAt', 'ResponseMetadata']".

Cause 6 — expected: ("ValidationException", "1 validation error detected: Value at 'tags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*]") for Tags={"sim2real": <v>, "team#a": "x"}. Actual: AssertionError "expected a refusal, but the call succeeded: ['ActivationToken', 'ActivationTokenExpiresAt', 'ApplianceArn', 'CreatedAt']".

## Steps to Reproduce
Boot the emulator and point a botocore backup-external client at it (an iam client in the same emulator supplies the roles).

Cause 1: create an IAM role trusting backup-external.amazonaws.com with backup-external:AppliancePlatform, then CreateAppliance(EnvironmentType="EC2", ApplianceIamRoleArn=<role>, NodeFaultTolerance=1, NetworkConfiguration={SubnetGateway,SubnetMask,DnsServers,NtpServers}, ClientToken=<uuid>). Read the response's Image member: it is absent, where AWS returns an ami-<hex> id.

Cause 2: (a) repeat that create with ClientToken="t"*65; (b) repeat it with ApplianceIamRoleArn set to an IAM USER ARN (arn:aws:iam::<account>:user/<name>); (c) call ListAppliances(NextToken="T"*5001). Each is refused with ValidationException/HTTP 400, but each message splices the rejected value in after "Value ".

Cause 3: call ListAppliances(NextToken="notatoken") (a value this emulator never issued). The message is the generic invalid-parameter template rather than "Invalid NextToken".

Cause 4: CreateAppliance once with ClientToken=T; replay the identical request (same appliance returned — correct); then call it again with the SAME ClientToken=T but ApplianceName changed. The call succeeds instead of being refused.

Cause 5: create an IAM role trusting backup-external.amazonaws.com whose inline policy grants ONLY cloudwatch:PutMetricData, then CreateAppliance with that role. The create succeeds and the appliance is listed, instead of a 400 ValidationException naming the missing backup-external:AppliancePlatform permission.

Cause 6: CreateAppliance with Tags={"sim2real": "x", "team#a": "x"} ('#' is outside the TagKey charset). The create succeeds and the appliance is listed with that key stored.
