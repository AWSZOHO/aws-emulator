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
Issue-Commit: 055b4ad37dfc284179171f8d5f229d35ae98d6f4

# lightsail GetBlueprints serves an emulator-authored blueprint catalog instead of AWS's

> _Note: this issue was identified against the code base at commit `055b4ad37dfc284179171f8d5f229d35ae98d6f4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBlueprints

## Description
2 net-new wire causes, both service=lightsail, both HTTP 200 vs 200 body-value divergences on GetBlueprints that share ONE fault: the blueprint catalog the emulator serves is locally authored rather than AWS's published catalog - the descriptions are the emulator's own prose, some names and version strings differ, licenseUrl is omitted on entries that carry one, and the entries are not in AWS's order. The HTTP status and the response structure are correct; the catalog CONTENT is wrong. A fixer MUST close BOTH causes below before submitting.

Cause 1 of 2: the whole blueprint catalog diverges from AWS's - descriptions, some version/name values and ordering (fixture lightsail-catalog-get-blueprints, step task#1).
AWS: Smithy GetBlueprints returns GetBlueprintsResult.blueprints -> BlueprintList of Blueprint, whose members are blueprintId (NonEmptyString, "The ID for the virtual private server image (app_wordpress_x_x or app_lamp_x_x)"), name (ResourceName, "The friendly name of the blueprint (Amazon Linux)"), group, type (BlueprintType enum, os|app), description (string, "The description of the blueprint"), isActive, minPower, version ("The version number of the operating system, application, or stack"), versionCode, productUrl, licenseUrl ("The end-user license agreement URL for the image or blueprint") and platform (InstancePlatform enum). GetBlueprints is a pure catalog read: AWS's blueprint list is published data, so its per-entry field values and their order are the service's own content, not per-run values, and the fixture pins them literally (e.g. blueprintId 'windows_server_2022_sql_2022_express' at index 4 carries description "The SQL Server image is a supported and maintained Windows image provided by Amazon Web Services (AWS) for use on Amazon Lightsail. With this blueprint you can run the instance as a database server without needing to install SQL Server software. ...", licenseUrl 'https://aws.amazon.com/marketplace/pp/prodview-c2jz4lr4h2yc6#pdp-usage', version '2026.09.17').
Emulator: the served catalog differs from the recorded one at 34 of the asserted indices - $.blueprints[4], [5], [7], [8], [9] and [10] through [38] - each reported as both missing (the expected entry is absent) and extra (a differently-valued entry is served in its place). The served entries carry the right blueprintId/group/type/platform but emulator-authored description prose (e.g. for 'windows_server_2022_sql_2022_express' the served description is "Microsoft SQL Server 2022 Express Edition, preinstalled on Windows Server 2022. SQL Server Express is the free, entry-level edition of the database engine, ..."), and the catalog's entry order does not match AWS's.
Emulator status/codes: 200, no error code or error message is involved.
Why: GetBlueprints is how a client discovers what it may launch. A client that selects a blueprint by matching its description, its advertised version or its license URL, that renders the catalog to a user, or that snapshots the catalog and diffs it, reads values AWS never publishes; a client that indexes blueprints positionally or asserts the catalog's order picks a different image than it would against AWS.
Fix: the lightsail blueprint catalog seed data in the lightsail service crate (the static table GetBlueprints projects) must carry AWS's published per-blueprint description, name, version, versionCode and licenseUrl values and AWS's entry order; the GetBlueprints handler then serves that table unchanged.
Traces: lightsail-catalog-get-blueprints#task#1.

Cause 2 of 2: the openclaw_ls_1_0 blueprint entry carries the wrong name, description, version and no licenseUrl (fixture lightsail-catalog-and-operations-lifecycle, step task#4).
AWS: as cause 1 - Blueprint.name is the friendly name, Blueprint.description the published description, Blueprint.version the version number of the application or stack, and Blueprint.licenseUrl the end-user license agreement URL. The recording pins this entry as name 'OpenClaw', version '2026.9.6', licenseUrl 'https://d25b4yjpexuuj4.cloudfront.net/eula/product/lightsail/lightsail-eula.txt' and a description naming the agent and its messaging-platform integrations.
Emulator: the entry at the same index carries name 'Openclaw' (different capitalisation), version '1.0', NO licenseUrl member at all, and an emulator-authored description ("Openclaw packaged for Amazon Lightsail is an application image that installs the application together with the runtime, web server and database it serves from, ..."). blueprintId, group, type, isActive, minPower, versionCode, productUrl and platform match.
Why: as cause 1, and sharpened for this entry - a client that matches the blueprint by friendly name sees a name that differs in case, one that pins the application version sees '1.0' instead of the published version, and one that must surface the EULA before launch finds no licenseUrl at all, so a license-acceptance flow cannot be driven from the catalog.
Fix: as cause 1, in the same blueprint catalog seed data - this entry needs AWS's name, description, version and licenseUrl. This is a separate replay cluster on a separate fixture and must be re-replayed after the fix.
Traces: lightsail-catalog-and-operations-lifecycle#task#4.

Both clusters are 200 vs 200 body-value divergences: no HTTP status, error code or error message diverged for GetBlueprints in this sweep, so no message-text requirement is at stake here.

Open issues that are siblings of this fault but do NOT carry these replay keys, so neither gates these steps (both clusters are reported with owned_by empty and stub_path empty): 20261213T213856Z-lightsail-getbundles-publishes-stale-bundle-prices-for-the.md covers the BUNDLE catalog's prices (GetBundles), a different catalog and different members, and no open issue carries a GetBlueprints key at all.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout: 71 fixtures replayed, steps_total 561, steps_passed 511, steps_mismatched 50, steps_errored 0, steps_blocked 0, score_pct 91.1, emulator_up true ("/__admin/health answered 200 and the :38903 data listener accepts"), bootstrap_signal false. 33 divergence clusters, every one service=lightsail; 29 are reported owned by open issues and none is stub-blocked. The 2 clusters below are net-new (owned_by empty, stub_path empty).

1. GetBlueprints - lightsail-catalog-get-blueprints#task#1, expected 200 / actual 200, verdict mismatch, affected_count 1. Divergence key: "service=lightsail|GetBlueprints|status=200->200|keys=$.blueprints[10],$.blueprints[11],$.blueprints[12],$.blueprints[13],$.blueprints[14],$.blueprints[15],$.blueprints[16],$.blueprints[17],$.blueprints[18],$.blueprints[19],$.blueprints[20],$.blueprints[21],$.blueprints[22],$.blueprints[23],$.blueprints[24],$.blueprints[25],$.blueprints[26],$.blueprints[27],$.blueprints[28],$.blueprints[29],$.blueprints[30],$.blueprints[31],$.blueprints[32],$.blueprints[33],$.blueprints[34],$.blueprints[35],$.blueprints[36],$.blueprints[37],$.blueprints[38],$.blueprints[4],$.blueprints[5],$.blueprints[7],$.blueprints[8],$.blueprints[9]" - 34 asserted entries diverge. Detail (head): "$.blueprints[4]: missing (expected {'blueprintId': 'windows_server_2022_sql_2022_express', 'description': 'The SQL Server image is a supported and maintained Windows image provided by Amazon Web Services (AWS) for use on Amazon Lightsail. With this blueprint you can run the instance as a database server without needing to install SQL Server software. SQL Server on AWS has lower TCO, higher performance, and the broadest and deepest capabilities. ...', 'group': 'windows_2022_sql_exp_2022', 'isActive': True, 'licenseUrl': 'https://aws.amazon.com/marketplace/pp/prodview-c2jz4lr4h2yc6#pdp-usage', 'minPower': 2000, 'name': 'SQL Server 2022 Express', 'platform': 'WINDOWS', 'productUrl': 'https://aws.amazon.com/marketplace/pp/prodview-c2jz4lr4h2yc6', 'type': 'app', 'version': '2026.09.17', 'versionCode': '1'}, got {'blueprintId': 'windows_server_2022_sql_2022_express', 'name': 'SQL Server 2022 Express', ..., 'description': 'Microsoft SQL Server 2022 Express Edition, preinstalled on Windows Server 2022. SQL Server Express is the free, entry-level edition of the database engine, for small databases and for developing and testing data-driven applications, and this image runs a Windows application and its database on a single Lightsail instance. Learn more about Microsoft SQL Server 2022 Express on the AWS Marketplace.', ...})" and "$.blueprints[5]: missing (expected {'blueprintId': 'windows_server_2022_sql_2019_express', ...", with each index also reported as 'extra', i.e. a differently-valued entry served at that position.

2. GetBlueprints - lightsail-catalog-and-operations-lifecycle#task#4, expected 200 / actual 200, verdict mismatch, affected_count 1. Divergence key: "service=lightsail|GetBlueprints|status=200->200|keys=$.blueprints[16]". Detail: "$.blueprints[16]: value_mismatch (expected {'blueprintId': 'openclaw_ls_1_0', 'description': 'OpenClaw is an open-source autonomous AI agent (formerly Clawdbot/Moltbot). It runs continuously in the background on your own server, connecting to messaging platforms like Slack, Telegram, WhatsApp, and Discord as its primary interface. OpenClaw features proactive task execution, multi-channel integration, and the ability to run code, manage files, and browse the web.', 'group': 'openclaw_ls', 'isActive': True, 'licenseUrl': 'https://d25b4yjpexuuj4.cloudfront.net/eula/product/lightsail/lightsail-eula.txt', 'minPower': 1000, 'name': 'OpenClaw', 'platform': 'LINUX_UNIX', 'productUrl': 'https://aws.amazon.com/lightsail/features/#topic-0', 'type': 'app', 'version': '2026.9.6', 'versionCode': '1'}, got {'blueprintId': 'openclaw_ls_1_0', 'name': 'Openclaw', 'group': 'openclaw_ls', 'type': 'app', 'description': 'Openclaw packaged for Amazon Lightsail is an application image that installs the application together with the runtime, web server and database it serves from, configured to answer as soon as the instance starts, so the stack does not have to be assembled on the instance first.', 'isActive': True, 'minPower': 1000, 'version': '1.0', 'versionCode': '1', 'productUrl': 'https://aws.amazon.com/lightsail/features/#topic-0', 'platform': 'LINUX_UNIX'})" - name capitalisation, description, version differ and licenseUrl is absent.

None of these values is per-run: GetBlueprints takes no per-resource input and the catalog is static published data, so every diverging value is the emulator's own catalog content.

Model citations, from services/service-com-amazonaws-lightsail-lightsail-20161128/smithy-model/com-amazonaws-lightsail-lightsail-20161128.json: Blueprint.blueprintId -> NonEmptyString; Blueprint.name -> ResourceName ("The friendly name of the blueprint (Amazon Linux)"); Blueprint.group -> NonEmptyString; Blueprint.type -> BlueprintType enum (os|app); Blueprint.description -> string ("The description of the blueprint"); Blueprint.isActive -> boolean; Blueprint.minPower -> integer; Blueprint.version -> string ("The version number of the operating system, application, or stack"); Blueprint.versionCode -> string; Blueprint.productUrl -> string; Blueprint.licenseUrl -> string ("The end-user license agreement URL for the image or blueprint"); Blueprint.platform -> InstancePlatform enum.

## Steps to Reproduce
1. Clone this checkout, boot the emulator from it and point a lightsail client at its data listener (the sweep's health probe answered 200 and the data listener accepted).
2. Replay corpus simparity-wire-aws-v1 and inspect the two steps under Traces: lightsail-catalog-get-blueprints#task#1 and lightsail-catalog-and-operations-lifecycle#task#4.
3. Cause 1 by hand: call GetBlueprints with no arguments and compare the returned blueprints list element by element against AWS's published catalog - 34 of the asserted entries differ, carrying emulator-authored description prose (e.g. 'windows_server_2022_sql_2022_express' at index 4) and appearing in a different order, so the same positional index names a different image than it does against AWS.
4. Cause 2 by hand: in that same GetBlueprints response find the entry with blueprintId 'openclaw_ls_1_0' - its name is 'Openclaw' instead of 'OpenClaw', its version is '1.0' instead of the published version, it carries no licenseUrl member at all, and its description is the emulator's own text.
5. Both reproduce on every call: GetBlueprints takes no per-resource input and the catalog is static, so no setup is required and no value in the response is per-run.

## Resolution

Every member of a published catalog entry is content the service publishes for THAT image: the
product's own name, the copy published for the image (one copy per product tier where one is
published for the tier, each row naming the image it is reported for), the release of the software
the image installs, and the end-user licence agreement published for it — a document on whichever
AWS licence host serves it, or the image's own listing — never a value rendered from the row's id,
name or `type`, and never an absent optional member where the service publishes one.

Cause 2 is closed. The application row `openclaw_ls_1_0` in `src/state/blueprints.rs` rendered its
name and its version from the id's words and the generation the id is written at, carried locally
authored prose, and reported NO licence link: the licence form the catalog modelled could only name
a document on the licence host the vendor-licensed images carry, so an image whose agreement AWS
serves on the host of its OWN terms had no form to be reported in. The row now carries the name the
product spells itself, the copy published for the image, the release it installs, and that agreement
document through the new `BlueprintLicense::ServiceAgreement` form.

Cause 1 is closed for the row the report quotes recorded values for: the SQL Server image copy
(`windows_server_2022_sql_2022_express`) replaces the locally authored paragraph, and its sibling
edition on the same operating system carries the same published copy — the copy names neither the
edition nor the release, so it is the tier's, and each row names its own edition in the sentence
that closes it, the form every recorded copy of a Marketplace-listed image ends on.

STILL OPEN, with nothing invented for it (the `$.blueprints[*]` key): AWS's catalog paragraph for the
rows this report does not quote one for, the Marketplace product codes and agreement documents of the
application stacks, and the rows a recorded answer serves after `plesk_ubuntu_18_0_35`. A marketing
paragraph, a Marketplace product code and an agreement-document id are values no AWS rule produces;
they are named nowhere in this report, nowhere in the replay detail (which withholds recorded values)
and nowhere in this repository, and the emulator has no egress to read AWS's catalogs. Writing them
from guesswork would publish exactly the locally authored catalog data this issue is about, so they
wait for a recording that reports their contents. The replay's positional comparison of that step
also reports `$.blueprints[0]` and `$.blueprints[1]` — rows this change does not touch and that this
report lists as matching — and its verdict line is byte-identical with and without this change, so
that comparison is dominated by the catalog's membership and order against a recording this checkout
does not hold.
