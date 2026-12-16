Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-managed-login-branding-crud
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-managed-login-branding-crud cognito-idp-managed-login-branding-lifecycle cognito-idp-ui-customization-crud cognito-idp-ui-customization-global-and-client cognito-idp-ui-customization-lifecycle cognito-idp-ui-customization-requires-domain cognito-idp-ui-customization-round-trip
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Assets[*].ResourceId
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.componentClasses.statusIndicator.darkMode.pending.indicatorColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.componentClasses.statusIndicator.lightMode.pending.indicatorColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.idpButton.standard.darkMode.defaults.borderColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.idpButton.standard.darkMode.defaults.textColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.idpButton.standard.lightMode.defaults.borderColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.idpButton.standard.lightMode.defaults.textColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.pageFooter.darkMode.background.color
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.pageFooter.lightMode.borderColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.pageHeader.darkMode.background.color
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.pageHeader.lightMode.borderColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.primaryButton.darkMode.disabled.backgroundColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.primaryButton.darkMode.disabled.borderColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.primaryButton.lightMode.disabled.backgroundColor
Issue-Key: cognito-idp|DescribeManagedLoginBranding|2xx->2xx|$.ManagedLoginBranding.Settings.components.primaryButton.lightMode.disabled.borderColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Assets[*].ResourceId
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.componentClasses.statusIndicator.darkMode.pending.indicatorColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.componentClasses.statusIndicator.lightMode.pending.indicatorColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.idpButton.standard.darkMode.defaults.borderColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.idpButton.standard.darkMode.defaults.textColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.idpButton.standard.lightMode.defaults.borderColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.idpButton.standard.lightMode.defaults.textColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.pageFooter.darkMode.background.color
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.pageFooter.lightMode.borderColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.pageHeader.darkMode.background.color
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.pageHeader.lightMode.borderColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.primaryButton.darkMode.disabled.backgroundColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.primaryButton.darkMode.disabled.borderColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.primaryButton.lightMode.disabled.backgroundColor
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|2xx->2xx|$.ManagedLoginBranding.Settings.components.primaryButton.lightMode.disabled.borderColor
Issue-Key: cognito-idp|SetUICustomization|2xx->2xx|$.UICustomization.CSSUrl
Issue-Key: cognito-idp|GetUICustomization|2xx->2xx|$.UICustomization.CSSUrl
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 5b411c503ca19d77b54204d59fa91b59c7bbfe7d

# cognito-idp: managed-login branding defaults and UI-customization CSS URLs are wrong

> _Note: this issue was identified against the code base at commit `5b411c503ca19d77b54204d59fa91b59c7bbfe7d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeManagedLoginBranding

## Description
Four causes on the managed-login/hosted-UI presentation surface: the branding defaults the emulator synthesises do not match the document Cognito returns, and the CSS URL it publishes is the emulator's own listener rather than the pool's managed-login distribution.

Cause 1 of 4: DescribeManagedLoginBranding returns different default assets and default settings than Cognito's branding document.
AWS: recorded behavior only — a branding created with defaults is read back with one Assets entry per identity-provider logo keyed by ResourceId (the provider name, e.g. 'LoginWithAmazon', 'SignInWithApple', 'Facebook', 'Google', with the light/dark variant carried by the entry's ColorMode/Extension members rather than appended to the id), and with the documented default Settings palette (e.g. components.primaryButton.{light,dark}Mode.disabled.backgroundColor/borderColor, components.pageHeader/pageFooter border and background colours, componentClasses.statusIndicator pending indicator colours, components.idpButton.standard defaults border/text colours).
Emulator: emits ResourceIds with the colour mode fused into the id ('Facebook-DARK', 'Google-LIGHT', 'LoginWithAmazon-DARK', 'SignInWithApple-LIGHT', …), shifting every asset index, and a different default palette (primaryButton disabled background/border 'd1d5dbff'/'5f6b7aff' instead of 'ffffffff', pageHeader/pageFooter borderColor 'd1d5dbff' instead of 'd5dbdbff', dark background '0f1b2aff' instead of '0f141aff', and likewise for the statusIndicator and idpButton defaults).
Why: ResourceId is the key by which a client addresses and replaces a branding asset, so an id that is not the provider name makes asset updates target nothing; and a caller that reads the defaults in order to patch one field writes back a palette the hosted UI never had.
Fix: the managed-login branding defaults in cognito-idp state plus DescribeManagedLoginBranding's serializer — key assets by provider ResourceId and seed the documented default Settings values.
Traces: cognito-idp-managed-login-branding-crud#task#6.

Cause 2 of 4: the by-client read path has the same defaults.
AWS: recorded behavior only — DescribeManagedLoginBrandingByClient returns the identical document for the client's branding.
Emulator: identical divergences to cause 1 (fused ResourceIds, shifted asset indices, altered default palette).
Why: as cause 1, on the read path that apps use at sign-in time to theme the managed login page.
Fix: as cause 1 (shared defaults/serializer, reached via the by-client lookup).
Traces: cognito-idp-managed-login-branding-lifecycle#task#6.

Cause 3 of 4: SetUICustomization returns a CSSUrl on the emulator's data listener instead of the pool's distribution.
AWS: recorded behavior only — UICustomization.CSSUrl is https://<the pool domain's CloudFront distribution domain>/<userPoolId>/<clientId|ALL>/{{css_version}}/assets/CSS/custom-css.css. The host is the same distribution domain DescribeUserPoolDomain reports for the pool; the concrete distribution name is per-run, but that it is a distribution domain — and the same one the domain reports — is the requirement.
Emulator: returns https://127.0.0.1:<data-listener-port>/<userPoolId>/<clientId>/{{css_version}}/assets/CSS/custom-css.css — a raw loopback authority that is not the distribution it announces for the pool's domain.
Why: the CSS URL is handed to browsers to style the hosted UI; a loopback host with the data port is not an address a browser on another host can fetch, and it is inconsistent with the distribution the domain API reports.
Fix: SetUICustomization's serializer — build CSSUrl from the pool domain's distribution domain, not from the request's listener authority.
Traces: cognito-idp-ui-customization-crud#task#4, cognito-idp-ui-customization-global-and-client#task#4/#task#6, cognito-idp-ui-customization-lifecycle#task#5/#task#7, cognito-idp-ui-customization-requires-domain#task#6, cognito-idp-ui-customization-round-trip#task#5.

Cause 4 of 4: the same on the read path.
AWS: recorded behavior only — GetUICustomization returns the same distribution-hosted CSSUrl, with 'ALL' as the client segment for the pool-wide customization.
Emulator: again returns the 127.0.0.1:<port> authority. (The css-version segment differs only as a per-run timestamp and is not part of this finding.)
Why: as cause 3, for clients that read the customization back rather than relying on the set response.
Fix: as cause 3, in GetUICustomization's serializer.
Traces: cognito-idp-ui-customization-lifecycle#task#6/#task#8, cognito-idp-ui-customization-requires-domain#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1 (all four steps answer 200; the payloads diverge):
- DescribeManagedLoginBranding (cognito-idp-managed-login-branding-crud#task#6): $.ManagedLoginBranding.Assets[30..37].ResourceId expected 'LoginWithAmazon'/'SignInWithApple'/'Facebook'/'Google', got 'Facebook-DARK'/'Facebook-LIGHT'/'Google-DARK'/'Google-LIGHT'/'LoginWithAmazon-DARK'/'LoginWithAmazon-LIGHT'/'SignInWithApple-DARK'/'SignInWithApple-LIGHT'; Settings.components.primaryButton.lightMode.disabled.backgroundColor/borderColor expected 'ffffffff', got 'd1d5dbff'; darkMode disabled expected 'ffffffff', got '5f6b7aff'; pageFooter/pageHeader lightMode.borderColor expected 'd5dbdbff', got 'd1d5dbff'; pageFooter/pageHeader darkMode.background.color expected '0f141aff', got '0f1b2aff'; also componentClasses.statusIndicator.{light,dark}Mode.pending.indicatorColor and components.idpButton.standard.{light,dark}Mode.defaults.borderColor/textColor.
- DescribeManagedLoginBrandingByClient (cognito-idp-managed-login-branding-lifecycle#task#6): the identical set of asset-id and default-palette mismatches.
- SetUICustomization (cognito-idp-ui-customization-crud#task#4, 7 affected steps): $.UICustomization.CSSUrl expected 'https://<distribution>.cloudfront.net/<poolId>/<clientId>/{{css_version}}/assets/CSS/custom-css.css', got 'https://127.0.0.1:36585/<poolId>/<clientId>/{{css_version}}/assets/CSS/custom-css.css'.
- GetUICustomization (cognito-idp-ui-customization-lifecycle#task#6, 3 affected steps): CSSUrl host is again 127.0.0.1:<port> instead of the pool domain's distribution (verdict resource_not_identified).

## Steps to Reproduce
1. Replay cognito-idp-managed-login-branding-crud step task#6 (CreateManagedLoginBranding with UseCognitoProvidedValues, then DescribeManagedLoginBranding) and compare Assets[*].ResourceId and the default Settings palette with the recording.
2. Replay cognito-idp-managed-login-branding-lifecycle step task#6 for DescribeManagedLoginBrandingByClient.
3. Replay cognito-idp-ui-customization-crud step task#4: SetUICustomization's returned CSSUrl host must be the pool domain's CloudFront distribution (the same value DescribeUserPoolDomain reports), not 127.0.0.1:<port>.
4. Replay cognito-idp-ui-customization-lifecycle step task#6 for the GetUICustomization read path.
