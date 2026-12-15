Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-catalog-get-blueprints
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-catalog-get-blueprints lightsail-catalog-and-operations-lifecycle
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|GetBlueprints|2xx->2xx|$.blueprints[*]
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: f977163d69fc4e3610543b1959bc79295d370547

# lightsail GetBlueprints serves a short, stale blueprint catalog with emulator-authored license URLs

> _Note: this issue was identified against the code base at commit `f977163d69fc4e3610543b1959bc79295d370547`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBlueprints

## Description
2 net-new causes sharing ONE fault: the emulator's GetBlueprints answers 200 with a hard-coded blueprint catalog that is SHORTER than the catalog AWS publishes and whose entries carry emulator-authored metadata (license URLs in particular), so both the set of blueprints and every positional index past the first few differ from AWS. A fixer must close both causes below before submitting. No open issue covers GetBlueprints: the open lightsail catalog issue 20261213T213856Z-lightsail-getbundles-publishes-stale-bundle-prices-for-the.md is about GetBundles prices, not the blueprint list.

Cause 1 of 2: GetBlueprints full catalog read (fixture lightsail-catalog-get-blueprints, step task#1).
AWS: GetBlueprints returns blueprints: BlueprintList — the published Lightsail image catalog for the region (Smithy: GetBlueprints -> GetBlueprintsResult.blueprints, BlueprintList of Blueprint; Blueprint members blueprintId/name/group/type/description/isActive/minPower/version/versionCode/productUrl/licenseUrl/platform/appCategory, where licenseUrl is documented as 'The end-user license agreement URL for the image or blueprint'). The recording fixes which blueprints that catalog contains and what each entry's metadata is; AWS publishes entries at least through index 38 of the list, and the Windows Server 2016 entry's licenseUrl is the EULA URL AWS hosts for that product.
Emulator: the catalog is short and partly re-authored — 35 list positions diverge ($.blueprints[3], [4], [5], [7], [8], [9] and every position from [10] through [38]). Positions past the end of the emulator's shorter list are reported 'missing' outright, and the entries that are present differ in metadata: for blueprintId 'windows_server_2016' the emulator publishes a licenseUrl under a different cloudfront product/document path than the one AWS serves, while blueprintId, name, group, type, description, isActive, minPower, version, versionCode, platform and productUrl match.
Why: a client that enumerates blueprints to choose an image sees a catalog that is missing most of AWS's images, so a CreateInstances call for a blueprintId AWS offers looks unavailable against the emulator; a client that stores or shows the EULA link records a URL that does not resolve to the real agreement; and anything that indexes the list positionally reads a different blueprint than it would against AWS.
Fix: the lightsail blueprint catalog fixture/table the GetBlueprints handler reads from — it must carry the full published catalog (all entries, in AWS's order) with each entry's published licenseUrl/productUrl, rather than a truncated locally authored table.
Traces: lightsail-catalog-get-blueprints#task#1.

Cause 2 of 2: GetBlueprints inside the catalog/operations lifecycle (fixture lightsail-catalog-and-operations-lifecycle, step task#4).
AWS: the same published catalog; at the asserted position the recorded catalog carries the app blueprint whose blueprintId is 'openclaw_ls_1_0' (group 'openclaw_ls', type 'app', platform LINUX_UNIX, minPower 1000).
Emulator: that position carries blueprintId 'wordpress' (group 'wordpress', type 'app') instead — the omission of the blueprints AWS lists shifts the remaining entries up, so the position names a different image.
Why: same as cause 1 — a client resolving a blueprint by list position, or checking that a specific blueprintId is offered, gets the wrong image or concludes the image does not exist.
Fix: same component as cause 1; the catalog must contain the app blueprints AWS lists in AWS's order, so that positions line up.
Traces: lightsail-catalog-and-operations-lifecycle#task#4.

## Evidence
Both clusters are HTTP 200 vs 200 body mismatches on GetBlueprints.
1. lightsail-catalog-get-blueprints#task#1 — divergence keys: $.blueprints[3], $.blueprints[4], $.blueprints[5], $.blueprints[7], $.blueprints[8], $.blueprints[9] and $.blueprints[10]..$.blueprints[38] (35 positions). Example reported for $.blueprints[3] (blueprintId 'windows_server_2016'): expected licenseUrl 'https://d7umqicpi7263.cloudfront.net/eula/product/13c2dbc9-57fc-4958-922e-a1ba7e223b0d/fdfd055c-b2ff-4c64-a699-504da826ccd4.txt', got 'https://d7umqicpi7263.cloudfront.net/eula/product/b0e459f5-2c38-4939-ad2a-d9784ecab690/0e7c7387-f24a-45b5-9206-e5ab5ff5fd9c.txt'; all other members of that entry match. The higher positions are reported 'missing' because the emulator's list ends before them.
2. lightsail-catalog-and-operations-lifecycle#task#4 — divergence key $.blueprints[16]: expected the entry {'blueprintId': 'openclaw_ls_1_0', 'group': 'openclaw_ls', 'type': 'app', 'platform': 'LINUX_UNIX', 'minPower': 1000, ...}, got {'blueprintId': 'wordpress', 'group': 'wordpress', 'type': 'app', ...}.
The requirement is the catalog's membership and per-entry published metadata; the specific version strings in one recording are that run's catalog snapshot.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a lightsail client at it.
2. Replay fixture lightsail-catalog-get-blueprints step task#1 and fixture lightsail-catalog-and-operations-lifecycle step task#4.
3. Or by hand: call GetBlueprints and count the returned blueprints and inspect them — the list is shorter than AWS's published catalog, app blueprints AWS offers (e.g. blueprintId 'openclaw_ls_1_0') are absent so later positions name different images, and the 'windows_server_2016' entry's licenseUrl is not the EULA URL AWS publishes.

## Resolution

The published catalog reports every image the service offers, in the published order, so the
answer's Nth entry is the service's Nth image. The application image the published order opens its
application block with — the `app` row published under its own group, offered under a page of the
AWS product site rather than through a Marketplace listing of its own — was missing from
`src/state/blueprints.rs`, so the Marketplace-listed stacks each stood one position early and the
first application position named another image. That row is published now, carrying the members
the reports name for it (`group`, `type` `app`, `platform` `LINUX_UNIX`, the application-stack plan
floor and the AWS product-site page reported at that position); it resolves for `CreateInstances`
like any other active row, and an instance created from it reads back carrying it. The new suite
`tests/all/blueprint_application_block.rs` pins the block's membership and positions over all three
answers (`includeInactive` absent, false and true), the row's published members, its launch and
read-back, and the per-image rule for agreement documents.

Cause 1's quoted instance is closed with it: `windows_server_2016` linked the agreement document the
Windows Server releases published after it share, where the report's Evidence names a document of its
own for that release. The catalog now publishes it as `WINDOWS_SERVER_2016_LICENSE_AGREEMENT`,
exactly as the 2019 release already carried its own, and `tests/all/published_catalog_text_and_links.rs`
pins both per-release documents beside the shared one and asserts catalog-wide that neither release
links a neighbour's.

STILL OPEN, with nothing invented for it (the `$.blueprints[*]` key): AWS's catalog paragraph for
the rows after `ubuntu_22_04` (the replay's first diverging position is `$.blueprints[10]`, whose
every other member already matches), the Marketplace product codes and agreement documents of the
application stacks, the agreement document of the row added here (a recorded answer reports the
document FORM for it but names no path it is served at, so the optional member stays absent), and
the rows a recorded answer serves after `plesk_ubuntu_18_0_35`. A marketing paragraph, a Marketplace
product code and an agreement-document id are values no AWS rule produces; they are named nowhere in
this report, in the replay detail (which withholds recorded values) or in this repository, and the
emulator has no egress to read AWS's catalogs. Writing them from guesswork would publish exactly the
locally authored catalog data this issue is about, so they wait for a recording that reports their
contents.
