Issue-Source: trace-sweep-divergence
Issue-Trace: redshift-create-authentication-profile-name-edges
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: redshift-create-authentication-profile-name-edges redshift-delete-authentication-profile-name-edges redshift-describe-authentication-profile-name-pattern-edge redshift-modify-authentication-profile-name-pattern-edge redshift-inbound-integration-arn-pattern-edge
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift|CreateAuthenticationProfile|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: redshift|DeleteAuthenticationProfile|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: redshift|DescribeAuthenticationProfiles|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: redshift|ModifyAuthenticationProfile|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Related: 20261217T060837Z-redshift-identifier-pre-validation-missing-on-resume-snapshot.md
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: 4170033812428dc023f4bb1838c9cb103c070f22

# redshift constraint-violation messages echo an unanchored regular expression instead of the modelled anchored pattern

> _Note: this issue was identified against the code base at commit `4170033812428dc023f4bb1838c9cb103c070f22`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAuthenticationProfile

## Description
Five net-new root causes, all the same fault: the emulator's standard constraint-violation message quotes the member's regular expression with its ANCHORS STRIPPED (and, for one member, with a different quantifier), where AWS quotes the modelled @pattern trait verbatim. Status (400) and error code match; the message text does not, and the message is the only place a client learns which pattern it violated.

AWS's message for a @pattern violation has a fixed template — '<N> validation error detected: Value '<value>' at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>' — whose variable parts are the count, the submitted value, the member name and THE PATTERN AS MODELLED. The emulator fills the last part with a rewritten pattern.

=== Cause 1 of 5: CreateAuthenticationProfile.AuthenticationProfileName ===
AWS: Smithy (com.amazonaws.redshift): CreateAuthenticationProfile$AuthenticationProfileName -> AuthenticationProfileNameString, required, @length(0..63), @pattern '^[a-zA-Z0-9\\-]+$'. The recorded refusal quotes exactly that: 'Member must satisfy regular expression pattern: ^[a-zA-Z0-9\\-]+$'.
Emulator: same status (400), same error code, but the message ends 'Member must satisfy regular expression pattern: [a-zA-Z0-9\\-]+' — the leading ^ and trailing $ are gone.
Why: a client that surfaces the message to a user, or that compiles the quoted pattern to pre-validate input locally, gets an UNANCHORED expression, which matches any string containing one legal character — the opposite of the constraint. Clients that assert on AWS's message text fail against the emulator.
Fix: the serializer/formatter for constraint violations shared by this service's validation layer — it must render the member's @pattern trait verbatim, anchors included, rather than the inner expression it compiled.

=== Cause 2 of 5: DeleteAuthenticationProfile.AuthenticationProfileName ===
AWS: Smithy: DeleteAuthenticationProfile$AuthenticationProfileName -> AuthenticationProfileNameString with the same @pattern '^[a-zA-Z0-9\\-]+$'. Recorded message quotes the anchored pattern.
Emulator: quotes '[a-zA-Z0-9\\-]+'.
Why / Fix: as cause 1.

=== Cause 3 of 5: DescribeAuthenticationProfiles.AuthenticationProfileName ===
AWS: Smithy: DescribeAuthenticationProfiles$AuthenticationProfileName -> AuthenticationProfileNameString, same @pattern. Recorded message quotes the anchored pattern.
Emulator: quotes '[a-zA-Z0-9\\-]+'.
Why / Fix: as cause 1.

=== Cause 4 of 5: ModifyAuthenticationProfile.AuthenticationProfileName ===
AWS: Smithy: ModifyAuthenticationProfile$AuthenticationProfileName -> AuthenticationProfileNameString, same @pattern. Recorded message quotes the anchored pattern.
Emulator: quotes '[a-zA-Z0-9\\-]+'.
Why / Fix: as cause 1.

=== Cause 5 of 5: DescribeInboundIntegrations.IntegrationArn ===
AWS: Smithy: DescribeInboundIntegrations$IntegrationArn -> InboundIntegrationArn, @length(1..255), @pattern '^arn:aws[a-z\\-]*:.+:[a-z0-9\\-]*:[0-9]{12}:integration:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$' as the recorded refusal quotes it (an uppercase-UUID ARN violates it because the UUID groups are [0-9a-f]).
Emulator: quotes 'arn:aws[a-z\\-]*:.+:[a-z0-9\\-]*:[0-9]*:integration:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}' — anchors stripped AND the account-id group rendered as '[0-9]*' instead of the 12-digit '[0-9]{12}'. The on-disk model for this service does carry '[0-9]*' for that group, so the emulator is quoting its own model copy; the recorded AWS response quotes '[0-9]{12}'. Hypothesis: the live service validates against a newer revision of this member's pattern than the checked-in model carries.
Why: as cause 1, plus a client reading the quoted pattern concludes any account-id length is acceptable in an integration ARN.
Fix: the same constraint-violation message formatter; the quoted expression must be the one the service validates with, anchors and all, and this member's pattern must be the 12-digit-account form AWS reports.

Traces: cause 1 redshift-create-authentication-profile-name-edges#task#2; cause 2 redshift-delete-authentication-profile-name-edges#task#3; cause 3 redshift-describe-authentication-profile-name-pattern-edge#task#1 (cluster also covers redshift-inbound-integration-arn-pattern-edge#task#3 under cause 5); cause 4 redshift-modify-authentication-profile-name-pattern-edge#task#2; cause 5 redshift-inbound-integration-arn-pattern-edge#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up=true, 622 steps, 572 passed, 50 mismatched, score 92.0%). Every cause: expected 400 / actual 400, divergence confined to $.ErrorResponse.Error.Message.

Cause 1 (redshift-create-authentication-profile-name-edges#task#2, CreateAuthenticationProfile):
  expected "1 validation error detected: Value 'sim2real-probe-redshift-apu-ca2d2b68_x' at 'authenticationProfileName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9\\-]+$"
  got      "1 validation error detected: Value 'sim2real-probe-redshift-apu-ca2d2b68_x' at 'authenticationProfileName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9\\-]+"
  (the quoted VALUE is this run's probe name and only fills the template; the diverging part is the trailing pattern)

Cause 2 (redshift-delete-authentication-profile-name-edges#task#3, DeleteAuthenticationProfile): identical shape, '^[a-zA-Z0-9\\-]+$' expected, '[a-zA-Z0-9\\-]+' served.

Cause 3 (redshift-describe-authentication-profile-name-pattern-edge#task#1, DescribeAuthenticationProfiles): identical shape, same two patterns.

Cause 4 (redshift-modify-authentication-profile-name-pattern-edge#task#2, ModifyAuthenticationProfile): identical shape, same two patterns.

Cause 5 (redshift-inbound-integration-arn-pattern-edge#task#1, DescribeInboundIntegrations; cluster also contains task#3 of the same fixture):
  expected "... at 'integrationArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws[a-z\\-]*:.+:[a-z0-9\\-]*:[0-9]{12}:integration:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$"
  got      "... Member must satisfy regular expression pattern: arn:aws[a-z\\-]*:.+:[a-z0-9\\-]*:[0-9]*:integration:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}"

Model check (smithy_query, operation=CreateAuthenticationProfile / DescribeInboundIntegrations against services/service-com-amazonaws-redshift-redshiftserviceversion20121201/smithy-model/...json): AuthenticationProfileName carries pattern '^[a-zA-Z0-9\\-]+$' (anchored) and IntegrationArn carries '^arn:aws[a-z\\-]*:.+:[a-z0-9\\-]*:[0-9]*:integration:...$' (anchored, with the [0-9]* account group). So the stripped anchors are purely a message-rendering defect; only the account-group quantifier is also a model-data difference.

## Steps to Reproduce
1. CreateAuthenticationProfile(AuthenticationProfileName='probe_name_with_underscore', AuthenticationProfileContent='{}') — the name violates the modelled pattern. Expect 400 with message ending 'Member must satisfy regular expression pattern: ^[a-zA-Z0-9\\-]+$'; observe the same message ending in the unanchored '[a-zA-Z0-9\\-]+'.
2. Repeat with DeleteAuthenticationProfile, DescribeAuthenticationProfiles and ModifyAuthenticationProfile using a name containing '_' — same divergence.
3. DescribeInboundIntegrations(IntegrationArn='arn:aws:redshift:us-west-2:000000000000:integration:3F6C2A1E-9B4D-4E7A-8C15-0D2B7E9A6F41') (uppercase UUID) — expect the anchored pattern with '[0-9]{12}'; observe the unanchored pattern with '[0-9]*'.
4. Re-replay redshift-create-authentication-profile-name-edges#task#2, redshift-delete-authentication-profile-name-edges#task#3, redshift-describe-authentication-profile-name-pattern-edge#task#1, redshift-modify-authentication-profile-name-pattern-edge#task#2 and redshift-inbound-integration-arn-pattern-edge#task#1 to confirm.
