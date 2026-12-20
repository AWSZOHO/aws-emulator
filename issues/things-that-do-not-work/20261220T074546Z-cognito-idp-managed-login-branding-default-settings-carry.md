Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-managed-login-branding-crud
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-managed-login-branding-crud cognito-idp-managed-login-branding-lifecycle
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.componentClasses.statusIndicator.darkMode.pending.indicatorColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.componentClasses.statusIndicator.lightMode.pending.indicatorColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.componentClasses.statusIndicator.darkMode.pending.indicatorColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.componentClasses.statusIndicator.lightMode.pending.indicatorColor
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: b932c4dafa8aa3d6dd1f73ee9368640751150478

# cognito-idp: managed login branding default Settings carry the wrong statusIndicator pending colors

> _Note: this issue was identified against the code base at commit `b932c4dafa8aa3d6dd1f73ee9368640751150478`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeManagedLoginBranding

## Description
Two net-new root causes (2 causes), one per read path onto the same stored object: the managed-login branding Settings document the emulator serves differs from the Cognito-provided default document at componentClasses.statusIndicator.<lightMode|darkMode>.pending.indicatorColor. The replay report lists NEITHER cluster as owned by an open issue (owned_by is empty for both) and neither carries a stub_path. The only other open managed-login-branding issue, 20261209T124555Z-cloudformation-cognito-idp-cognito-managed-login-branding-fn-getatt-managedloginbrandingid-returns.md, is about the CloudFormation Fn::GetAtt ManagedLoginBrandingId value and carries no Settings/indicatorColor replay key, so re-replaying it never exercises these steps.

=== Cause 1 of 2: DescribeManagedLoginBranding returns the wrong pending indicatorColor in both light and dark mode ===
AWS: Smithy: DescribeManagedLoginBranding{UserPoolId (required, UserPoolIdType, @length 1..55, pattern ^[\\w-]+_[0-9a-zA-Z]+$), ManagedLoginBrandingId (required, pattern ^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[4][0-9a-fA-F]{3}-[89abAB][0-9a-fA-F]{3}-[0-9a-fA-F]{12}$), ReturnMergedResources (BooleanType, default false)} -> {ManagedLoginBranding: ManagedLoginBrandingType{ManagedLoginBrandingId, UserPoolId, UseCognitoProvidedValues, Settings (Document), Assets, CreationDate, LastModifiedDate}}; errors InvalidParameterException(400), NotAuthorizedException(403), OperationNotEnabledException(400), ResourceNotFoundException(404), TooManyRequestsException(429), InternalErrorException(500). Settings is a @document shape, so the model does not type its contents — the contents are recorded behavior only. Recorded behavior: when a branding style is created with UseCognitoProvidedValues (or described with ReturnMergedResources), Cognito returns its own default Settings document, and in that document componentClasses.statusIndicator.lightMode.pending.indicatorColor and componentClasses.statusIndicator.darkMode.pending.indicatorColor are BOTH the same fixed value, 'AAAAAAAA' (an 8-digit RRGGBBAA hex string — a neutral grey at full alpha, identical in the two modes). These are constants of the Cognito-provided default document, not values derived from the request or from pool state.
Emulator: the describe answers HTTP 200 and the rest of the Settings document matches, but the two pending indicatorColor values are mode-specific invented colours instead of the shared default: lightMode.pending.indicatorColor is '5f6b7aff' and darkMode.pending.indicatorColor is 'aeb6c0ff'. So the emulator's built-in default branding document carries a different (and, unlike AWS's, per-mode) value for the statusIndicator pending state.
Why: managed-login branding Settings are read back by clients and by infrastructure tooling to diff a style against the Cognito-provided defaults, to decide whether a style has been customized, and to seed a branding editor. A default document that disagrees with Cognito's makes every such diff report a spurious change, and a client that renders the pending status indicator from these values draws a colour AWS never serves. Because the discrepancy is in the DEFAULT document, it appears for every pool that takes the Cognito-provided values, not just one.
Fix: the default managed-login branding Settings document the cognito-idp state seeds when a branding style is created with UseCognitoProvidedValues (and merges for ReturnMergedResources), not the DescribeManagedLoginBranding handler itself: componentClasses.statusIndicator.lightMode.pending.indicatorColor and componentClasses.statusIndicator.darkMode.pending.indicatorColor must both carry the Cognito default 'AAAAAAAA'. Any other default colour values that were invented alongside these two should be re-checked against the recorded default document at the same time.
Traces: cognito-idp-managed-login-branding-crud#task#6.

=== Cause 2 of 2: DescribeManagedLoginBrandingByClient returns the same wrong pending indicatorColor ===
AWS: Smithy: DescribeManagedLoginBrandingByClient{UserPoolId (required, UserPoolIdType, @length 1..55, pattern ^[\\w-]+_[0-9a-zA-Z]+$), ClientId (required, ClientIdType, @length 1..128, pattern ^[\\w+]+$, @sensitive), ReturnMergedResources (BooleanType, default false)} -> {ManagedLoginBranding: ManagedLoginBrandingType}; same error set as DescribeManagedLoginBranding. Settings is the same @document shape, so its contents are recorded behavior only: resolving the style by app client returns the SAME Settings document as resolving it by branding id, so componentClasses.statusIndicator.lightMode.pending.indicatorColor and componentClasses.statusIndicator.darkMode.pending.indicatorColor are again both the fixed default 'AAAAAAAA'.
Emulator: the by-client describe answers HTTP 200 and returns the identical wrong pair — lightMode.pending.indicatorColor '5f6b7aff' and darkMode.pending.indicatorColor 'aeb6c0ff' — confirming that the defect is in the stored/seeded default document rather than in one handler's serialization, and that both resolution paths must agree once the default is corrected.
Why: the by-client path is how a hosted-UI/managed-login front end fetches the branding for the app client it is signing a user in to, so this is the path that actually drives rendering. It renders the pending status indicator with a colour AWS does not serve, and tooling that compares the by-id and by-client views against AWS's defaults sees the same spurious customization here.
Fix: same component as Cause 1 — the seeded default Settings document in cognito-idp branding state; the DescribeManagedLoginBrandingByClient handler must then serve that corrected document unchanged for the style resolved from the app client.
Traces: cognito-idp-managed-login-branding-lifecycle#task#6.

## Evidence
Replay summary for this run: trace_set_id simparity-wire-aws-v1, emulator_up true ("/__admin/health answered 200 and the :41027 data listener accepts"), fixtures_replayed 430, steps_total 3982, steps_passed 3768, steps_mismatched 154, steps_blocked 60, steps_errored 0, score_pct 94.6, divergence_count 40, bootstrap_signal false.

Cause 1 — fixture cognito-idp-managed-login-branding-crud, step task#6, operation DescribeManagedLoginBranding (service cognito-idp), verdict mismatch, expected_status 200, actual_status 200, affected_count 1, stub_path empty, owned_by empty.
Divergence key: service=cognito-idp|DescribeManagedLoginBranding|status=200->200|keys=$.ManagedLoginBranding.Settings.componentClasses.statusIndicator.darkMode.pending.indicatorColor,$.ManagedLoginBranding.Settings.componentClasses.statusIndicator.lightMode.pending.indicatorColor
Replay detail verbatim:
`$.ManagedLoginBranding.Settings.componentClasses.statusIndicator.lightMode.pending.indicatorColor: value_mismatch (expected 'AAAAAAAA', got '5f6b7aff')`
`$.ManagedLoginBranding.Settings.componentClasses.statusIndicator.darkMode.pending.indicatorColor: value_mismatch (expected 'AAAAAAAA', got 'aeb6c0ff')`
Expected: HTTP 200 whose ManagedLoginBranding.Settings carries componentClasses.statusIndicator.lightMode.pending.indicatorColor = 'AAAAAAAA' AND componentClasses.statusIndicator.darkMode.pending.indicatorColor = 'AAAAAAAA'. 'AAAAAAAA' is fixed text of the Cognito-provided default Settings document (an RRGGBBAA hex string), identical across the two modes; it is not derived from the request or from pool state.
Actual: HTTP 200 with lightMode.pending.indicatorColor = '5f6b7aff' and darkMode.pending.indicatorColor = 'aeb6c0ff' — two different, mode-specific colours where AWS serves one shared default.
No status or error code diverges on this step (200 expected, 200 served); the rest of the Settings document and every other asserted member matched.

Cause 2 — fixture cognito-idp-managed-login-branding-lifecycle, step task#6, operation DescribeManagedLoginBrandingByClient (service cognito-idp), verdict mismatch, expected_status 200, actual_status 200, affected_count 1, stub_path empty, owned_by empty.
Divergence key: service=cognito-idp|DescribeManagedLoginBrandingByClient|status=200->200|keys=$.ManagedLoginBranding.Settings.componentClasses.statusIndicator.darkMode.pending.indicatorColor,$.ManagedLoginBranding.Settings.componentClasses.statusIndicator.lightMode.pending.indicatorColor
Replay detail verbatim:
`$.ManagedLoginBranding.Settings.componentClasses.statusIndicator.lightMode.pending.indicatorColor: value_mismatch (expected 'AAAAAAAA', got '5f6b7aff')`
`$.ManagedLoginBranding.Settings.componentClasses.statusIndicator.darkMode.pending.indicatorColor: value_mismatch (expected 'AAAAAAAA', got 'aeb6c0ff')`
Expected: the by-client resolution returns the same default Settings document, with both pending indicatorColor values = 'AAAAAAAA'.
Actual: byte-identical wrong pair to Cause 1 ('5f6b7aff' / 'aeb6c0ff'), which is what identifies the seeded default document — not either handler's serializer — as the component at fault.

Neither cause involves a per-run value: the branding id, pool id and app-client id in these fixtures vary per run and are not asserted here; the only diverging values are the two fixed default colours.

## Steps to Reproduce
Cause 1 (DescribeManagedLoginBranding):
1. CreateUserPool, then CreateUserPoolClient for it.
2. CreateManagedLoginBranding(UserPoolId=<poolId>, ClientId=<clientId>, UseCognitoProvidedValues=true) — per the model, Settings and Assets must be omitted when UseCognitoProvidedValues is true — and keep the returned ManagedLoginBrandingId.
3. Call DescribeManagedLoginBranding(UserPoolId=<poolId>, ManagedLoginBrandingId=<brandingId>).
4. Read $.ManagedLoginBranding.Settings.componentClasses.statusIndicator.lightMode.pending.indicatorColor and .darkMode.pending.indicatorColor.
   Expected: both are 'AAAAAAAA'.
   Actual: lightMode is '5f6b7aff' and darkMode is 'aeb6c0ff'.

Cause 2 (DescribeManagedLoginBrandingByClient):
5. For the same pool and app client, call DescribeManagedLoginBrandingByClient(UserPoolId=<poolId>, ClientId=<clientId>).
6. Read the same two Settings paths.
   Expected: both are 'AAAAAAAA', identical to what the by-id describe returns.
   Actual: the same wrong pair, '5f6b7aff' (light) and 'aeb6c0ff' (dark).

Replay reproduction: replay fixture cognito-idp-managed-login-branding-crud and inspect step task#6 (Cause 1), and fixture cognito-idp-managed-login-branding-lifecycle step task#6 (Cause 2).
