Issue-Source: trace-sweep-divergence
Issue-Trace: sso-admin-catalog-list-application-providers
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sso-admin-catalog-list-application-providers
Issue-Shape-Id: com.amazonaws.ssoadmin#SWBExternalService
Issue-Key: sso-admin|ListApplicationProviders|2xx->2xx|$.ApplicationProviders[*]
Issue-Key: sso-admin|ListApplicationProviders|2xx->2xx|$.ApplicationProviders[*].DisplayData.IconUrl
Issue-Finder-Service: com.amazonaws.ssoadmin#SWBExternalService
Issue-Trace-Services: com.amazonaws.ssoadmin#SWBExternalService
Issue-Commit: 37db05d02cd6155664fa121baea6cf84d66a365b

# sso-admin ListApplicationProviders publishes a locally authored application-provider catalog that diverges from AWS's published one

> _Note: this issue was identified against the code base at commit `37db05d02cd6155664fa121baea6cf84d66a365b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListApplicationProviders

## Description
ListApplicationProviders answers HTTP 200 with a well-formed ListApplicationProvidersResponse, but the CATALOG it enumerates is a hand-authored list in the service crate rather than the application-provider catalog IAM Identity Center publishes. Four separable causes, all observable in the one recorded step (fixture sso-admin-catalog-list-application-providers, step task#1). All four live in the same data module, so each is a distinct edit to that catalog's content, not to the handler.

Cause 1 of 4 - the catalog is truncated to roughly a third of the published one.
AWS: recorded behavior only (the Smithy model carries no catalog: ApplicationProviderArn is only the pattern ^arn:aws(-[a-z]{1,5}){0,3}:sso::aws:applicationProvider/[a-zA-Z0-9-/]+$ and ApplicationProvider only the per-entry structure; ListApplicationProviders is documented as "Lists the application providers configured in the IAM Identity Center identity store"). The recording shows the service publishing 394 ApplicationProviders entries for an un-paginated call, including entries the emulator holds no record of at all, e.g. arn:aws:sso::aws:applicationProvider/catalog/Jamf (FederationProtocol SAML) and arn:aws:sso::aws:applicationProvider/codewhisperer (FederationProtocol OAUTH, DisplayName "Kiro").
Emulator: publishes 126 entries - 9 head entries, 6 AWS managed providers, the custom provider and 110 catalog applications - so $.ApplicationProviders[126] through $.ApplicationProviders[393] are absent from the response entirely (268 entries missing). The replay reports each of those indices as "missing".
Why: a client enumerating providers to choose one never sees two thirds of them; and because DescribeApplicationProvider resolves the SAME fixed catalog (built_in_application_provider matches on the id alone), every one of those ARNs is answered ResourceNotFoundException by this emulator even though AWS serves it - so the gap is not confined to a cosmetic list length, it withdraws providers from the whole provider surface.
Fix: the catalog data itself - the BUILT_IN_APPLICATION_PROVIDERS table in the service's state module, not the ListApplicationProviders handler (the handler is a faithful page-in-published-order read of whatever that table holds).
Traces: sso-admin-catalog-list-application-providers#task#1.

Cause 2 of 4 - the published ORDER diverges from index 9 onward, so even entries the emulator does hold are reported in the wrong position.
AWS: recorded behavior only. The recording publishes catalog/Jamf at index 9 and codewhisperer ("Kiro") at index 10, immediately after the athena provider at index 8. The order of a service-published catalog is the service's own data, and the handler correctly does not sort, so the order is whatever the table states.
Emulator: publishes emr at index 9 and emr-serverless at index 10; its own comment acknowledges that only the first nine entries follow the recorded order and that "the entries after them are the ones this emulator publishes, in the order written here, which is not the published order of any larger catalog".
Why: positional comparison of the first page against AWS fails for every index past 8, and a client that pages with MaxResults gets a different partition of providers per page than AWS gives, so a NextToken-driven walk visits a different set per page.
Fix: the ordering of the same catalog table (it is published in written order by design).
Traces: sso-admin-catalog-list-application-providers#task#1 ($.ApplicationProviders[9], [10], and every index past 8).

Cause 3 of 4 - an AWS managed provider's DisplayData.DisplayName (and therefore its Description) is the emulator's own wording, not the published one.
AWS: recorded behavior only; DisplayData$DisplayName is "The name of the application provider that appears in the portal" (Name, length 1..100) and DisplayData$Description is "The description of the application provider that appears in the portal" (length 1..128). For the athena provider the recording publishes DisplayName "Athena" and Description "Athena Application". The composition rule the emulator already encodes - Description is "<DisplayName> Application" - is confirmed by the recording; it is the DisplayName that is wrong, and the Description is wrong as a consequence of it. Fixed text in that Description is the trailing word "Application"; the variable part is the provider's published display name.
Emulator: publishes DisplayName "Amazon Athena" and Description "Amazon Athena Application" for arn:aws:sso::aws:applicationProvider/athena, so $.ApplicationProviders[8] mismatches on both members while its ARN, FederationProtocol and ResourceServerConfig agree.
Why: a portal or CLI rendering provider tiles shows a label AWS does not publish, and any client matching a provider by its display name fails to find it.
Fix: the per-entry display_name values in the same catalog table (the AWS managed providers are spelled with an "Amazon "/"AWS " prefix the published catalog does not carry on this entry).
Traces: sso-admin-catalog-list-application-providers#task#1 ($.ApplicationProviders[8]).

Cause 4 of 4 - DisplayData.IconUrl names a DERIVED icon asset id for every entry the catalog records no asset id for.
AWS: recorded behavior only; IconUrl is "A URL that points to an icon that represents the application provider" (length 1..768, pattern ^(http|https)://.*$). The asset segment of that address (app-<assetId>, e.g. app-6609afc77952eb2a for catalog/Jamf, app-ef2b73498322a6ec for athena) is per-entry published catalog data - it cannot be computed from the provider id or display name.
Emulator: records a real asset id for only five entries (Statuspage, glue, Dmarcian, athena, custom) and synthesises one from the entry's id for all the rest (icon_asset_id falls back to derived_icon_asset_id), so the IconUrl of every other entry carries an asset segment AWS never published. The replay flags $.ApplicationProviders[N].DisplayData.IconUrl for indices 1, 2, 4, 5, 7 and ~120 further entries, while the three head entries that DO carry a recorded asset id (indices 0, 3, 6) compare equal - which is what isolates the asset id, rather than the address's authority, as the cause.
Why: the icon a client fetches for a provider is addressed by an asset id that does not identify that provider's published asset, so provider artwork cannot be correlated with AWS's.
NOT part of this cause: the authority and path namespace of the address (the emulator publishes the icon on the endpoint it is reached at, under its reserved /_aws/ namespace, and serves the fetch itself). That host and port are per-environment values and the replay comparison already treats them as equal - the three entries with recorded asset ids pass unchanged.
Fix: the per-entry recorded icon asset ids in the same catalog table.
Traces: sso-admin-catalog-list-application-providers#task#1 ($.ApplicationProviders[1|2|4|5|7|...].DisplayData.IconUrl).

No open issue covers this operation; the only other open sso-family issues concern the sso portal service (ListAccounts routing, GetRoleCredentials expiry) and are unrelated to the sso-admin provider catalog.

## Evidence
Replay of fixture sso-admin-catalog-list-application-providers, step task#1 (service sso-admin, operation ListApplicationProviders): expected_status 200, actual_status 200 - the divergence is wholly in the response body.

Expected (recorded) vs actual, per the replay detail:
- $.ApplicationProviders[8]: expected {ApplicationProviderArn: arn:aws:sso::aws:applicationProvider/athena, FederationProtocol: OAUTH, DisplayData: {DisplayName: "Athena", Description: "Athena Application", IconUrl: .../app-ef2b73498322a6ec/icons/default.png}, ResourceServerConfig.Scopes["athena:workgroup:read_write"] = {DetailedTitle: "Details on make workgroup related request to Amazon Athena", LongDescription: "Read/Write action to the Amazon Athena WorkGroup"}}; actual the same ARN, protocol and scopes but DisplayData {DisplayName: "Amazon Athena", Description: "Amazon Athena Application"}.
- $.ApplicationProviders[9]: expected {ApplicationProviderArn: arn:aws:sso::aws:applicationProvider/catalog/Jamf, FederationProtocol: SAML, DisplayData: {DisplayName: "Jamf", Description: "Jamf Application", IconUrl: .../app-6609afc77952eb2a/icons/default.png}}; actual {ApplicationProviderArn: arn:aws:sso::aws:applicationProvider/emr, FederationProtocol: OAUTH, DisplayData: {DisplayName: "Amazon EMR", Description: "Amazon EMR Application", IconUrl: .../app-8ca22233efdf6191/icons/default.png}}.
- $.ApplicationProviders[10]: expected arn:aws:sso::aws:applicationProvider/codewhisperer, DisplayName "Kiro", Description "Kiro Application", icon asset app-2c5d6d7f36b1cdfa; actual a different entry.
- $.ApplicationProviders[126] .. $.ApplicationProviders[393]: reported "missing" - the recorded response carries 394 entries, the emulator serves 126 (9 head entries + 6 AWS managed providers + the custom provider + 110 catalog applications).
- $.ApplicationProviders[N].DisplayData.IconUrl flagged for indices 1, 2, 4, 5, 7 and ~120 more, but NOT for 0, 3 or 6 - exactly the entries whose icon asset id is recorded rather than derived.

Source of the emulator behavior (file citations):
- services/service-com-amazonaws-ssoadmin-swbexternalservice/src/state/application_provider_catalog.rs:414-596 - BUILT_IN_APPLICATION_PROVIDERS, the 126-entry hand-authored catalog and its written order (its own doc comment at :392-401 states the membership and order are the emulator's, not the published catalog's).
- .../application_provider_catalog.rs:449-460 - the athena entry's display_name "Amazon Athena".
- .../application_provider_catalog.rs:192-195 - description() = "<display_name> Application", so the wrong DisplayName propagates into Description.
- .../application_provider_catalog.rs:162-167 - icon_asset_id() falls back to derived_icon_asset_id(self.id) for every entry with no recorded_icon_asset_id.
- services/service-com-amazonaws-ssoadmin-swbexternalservice/src/ops/list_application_providers.rs:196-216 - the handler is a faithful ordered page over that table, so no fix belongs in it.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), or call ListApplicationProviders directly against the sso-admin endpoint:
   aws sso-admin list-application-providers --endpoint-url <emulator endpoint>
2. Count the ApplicationProviders array: the emulator returns 126 entries; the recorded AWS response for the same un-paginated call carries 394.
3. Inspect $.ApplicationProviders[8]: the athena provider is published with DisplayName "Amazon Athena" / Description "Amazon Athena Application" instead of "Athena" / "Athena Application".
4. Inspect $.ApplicationProviders[9] and [10]: the emulator publishes emr and emr-serverless where the recording publishes catalog/Jamf (SAML) and codewhisperer ("Kiro").
5. Compare the DisplayData.IconUrl asset segment (app-<assetId>) of entries 1, 2, 4, 5 and 7 against the recording: each carries a synthesised asset id, while entries 0, 3 and 6 - the ones with a recorded asset id - agree.
6. Confirm the collateral effect: aws sso-admin describe-application-provider --application-provider-arn arn:aws:sso::aws:applicationProvider/catalog/Jamf answers ResourceNotFoundException, because the same catalog backs that read.
