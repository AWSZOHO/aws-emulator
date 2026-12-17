Issue-Source: trace-sweep-divergence
Issue-Trace: rtbfabric-built-in-module-discovery-reads
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rtbfabric-built-in-module-discovery-reads
Issue-Shape-Id: com.amazonaws.rtbfabric#RTBFabric
Issue-Key: rtbfabric|ListAvailableModules|2xx->2xx|$.modules[*]
Issue-Key: rtbfabric|GetAvailableModule|2xx->4xx|$.createdAt
Issue-Key: rtbfabric|GetAvailableModule|2xx->4xx|$.description
Issue-Key: rtbfabric|GetAvailableModule|2xx->4xx|$.moduleArn
Issue-Key: rtbfabric|GetAvailableModule|2xx->4xx|$.moduleId
Issue-Key: rtbfabric|GetAvailableModule|2xx->4xx|$.moduleName
Issue-Key: rtbfabric|GetAvailableModule|2xx->4xx|$.subscriptionStatus
Issue-Key: rtbfabric|GetAvailableModule|2xx->4xx|$.subscriptionType
Issue-Key: rtbfabric|GetAvailableModule|2xx->4xx|status
Issue-Key: rtbfabric|ListAvailableModuleVersions|2xx->4xx|$.moduleId
Issue-Key: rtbfabric|ListAvailableModuleVersions|2xx->4xx|$.versions
Issue-Key: rtbfabric|ListAvailableModuleVersions|2xx->4xx|status
Issue-Key: rtbfabric|GetAvailableModule|4xx->4xx|$.message
Issue-Key: rtbfabric|GetAvailableModuleVersion|4xx->4xx|$.message
Issue-Key: rtbfabric|GetAvailableModuleVersion|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: rtbfabric|GetAvailableModuleVersion|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.rtbfabric#RTBFabric
Issue-Trace-Services: com.amazonaws.rtbfabric#RTBFabric
Issue-Commit: 7335d759b0cd7c46e60a488b9da5cbefdc40143e

# Module-catalog wire reads serve an invented built-in catalog, unnamed not-found messages, and no version range validation

> _Note: this issue was identified against the code base at commit `7335d759b0cd7c46e60a488b9da5cbefdc40143e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAvailableModules

## Description
Three net-new root causes in the rtbfabric module-discovery surface (ListAvailableModules, GetAvailableModule, ListAvailableModuleVersions, GetAvailableModuleVersion), found by replaying the wire corpus; six fixture steps of fixture rtbfabric-built-in-module-discovery-reads diverge. None of the clusters was reported as owned by an open issue. The open behavioral issue 20261216T221259Z-rtbfabric-rtb-fabric-module-catalog-holds-invented-built-ins.md describes the same first two faults from the behavioral corpus but carries no replay key for these wire steps, so the wire bindings are filed here; the other open rtbfabric/cloudformation issues (20261207T212905Z-rtbfabric-updatelinkroutingrule-wrong-behavior.md, 20261208T210415Z-rtbfabric-listupdates-wrong-behavior.md, 20261209T124555Z-cloudformation-rtbfabric-cloudformation-registers-no-aws-rtbfabric-resource-type-so.md) concern UpdateLinkRoutingRule, ListUpdates and CloudFormation resource-type registration and do not cover any of these causes.

Cause 1 of 3: the AWS_BUILT_IN module catalog contains none of the modules AWS publishes, so every read addressed to a documented built-in 404s. Fixture rtbfabric-built-in-module-discovery-reads, steps task#1 (ListAvailableModules), task#2 (GetAvailableModule) and task#3 (ListAvailableModuleVersions).
AWS: ListAvailableModules (Smithy: GET /available-modules, output member modules: AvailableModuleSummaryList required, subscriptionType query filter over the SubscriptionType enum) returns the AWS built-in modules with subscriptionType=AWS_BUILT_IN and subscriptionStatus=ACTIVE. The model does not enumerate catalog membership, so the membership itself is recorded behavior only: the recording shows the built-in catalog as module-noBid (NoBidModule), module-openrtbAttributeFilter (OpenRtbAttributeModule) and module-rateLimiter (RateLimiterModule), each with moduleArn of the modelled ModuleArn form ^arn:aws[a-zA-Z-]*:rtbfabric:[a-z0-9-]+::modules/module-[a-zA-Z0-9]{1,25}$. GetAvailableModule (GET /available-modules/{moduleId}, 200) must then answer for each of those ids with the required moduleId/moduleArn/moduleName/subscriptionType/subscriptionStatus/createdAt plus the module's description, and ListAvailableModuleVersions (GET /available-modules/{moduleId}/versions, 200, output moduleId + versions required) must list that module's versions.
Emulator: ListAvailableModules(subscriptionType=AWS_BUILT_IN) returns an entirely different, invented catalog — module-observe (Observe), module-enrichheaders (Enrich-Request-Headers), module-enrichext (Enrich-Request-Ext) and siblings, one per member of the modelled ConfigurableAction enum. Because the documented ids are absent from the catalog's backing table, GetAvailableModule(moduleId=module-noBid) and ListAvailableModuleVersions(moduleId=module-noBid) answer HTTP 404 ResourceNotFoundException where AWS answers 200 with the module body / version list.
Why: a client that attaches a built-in module by the id AWS documents — the only id it can know — gets not-found for every module AWS actually offers, while discovering ids that exist on no real account. Every downstream flow-configuration path that names a module id is unreachable with real-world input.
Fix: the catalog data behind the four module reads — the static available-modules table in the service's module-catalog state, read by the listing and lookup helpers the four read handlers call. The documented built-ins must be the AWS_BUILT_IN entries; the per-ConfigurableAction inventions are not AWS's.

Cause 2 of 3: the catalog reads' not-found refusals name neither the module nor the version. Fixture rtbfabric-built-in-module-discovery-reads, steps task#5 (GetAvailableModule on an absent module id) and task#6 (GetAvailableModuleVersion on a version the catalog does not list).
AWS: GetAvailableModule, ListAvailableModuleVersions and GetAvailableModuleVersion all model ResourceNotFoundException (Smithy: errorKind client, httpError 404), and the recorded responses word it so the message names the resource. For an unknown module id the message is "Module <moduleId> not found." — fixed text "Module " and " not found.", with <moduleId> taken verbatim from the request's moduleId path label. For a version of a known module that the catalog does not list the message is "Version <version> of module <moduleId> not found." — fixed text "Version ", " of module " and " not found.", with <version> and <moduleId> taken from the request's path labels. The ids in the recording (module-absenta0b4e0b24036, 2147483647.0.0, module-noBid) are values from that one request, not part of the template.
Emulator: both refusals answer 404 with code ResourceNotFoundException and the single shared constant message "The requested resource was not found.", naming neither the module nor the version. The status and error code are right; only the message diverges.
Why: an unknown module id and an unlisted version of a known module are indistinguishable to the caller, so diagnostics and tests that surface or assert the message lose the resource identity AWS reports.
Fix: the not-found arms of the module-catalog read handlers (GetAvailableModule, ListAvailableModuleVersions, GetAvailableModuleVersion), which must build a message naming the requested moduleId and, for the version read, the requested version, instead of reusing the service-wide generic not-found constant.

Cause 3 of 3: GetAvailableModuleVersion does not range-validate the version path label, so an out-of-range component is treated as a lookup miss instead of a validation failure. Fixture rtbfabric-built-in-module-discovery-reads, step task#7.
AWS: GetAvailableModuleVersion models ValidationException (Smithy: errorKind client, httpError 400) alongside ResourceNotFoundException, and its version member targets SemanticVersion with pattern ^(0|[1-9]\d{0,9})\.(0|[1-9]\d{0,9})\.(0|[1-9]\d{0,9})$ — ten digits, so the pattern alone admits values above the signed-32-bit maximum. The recording shows AWS rejecting such a value before any lookup: HTTP 400 with message "Invalid version: <version>. Each number is at most 2147483647." — fixed text "Invalid version: ", ". Each number is at most 2147483647.", with <version> the version path label from the request (2147483648.0.0 in this recording). The companion step task#6 shows the boundary is inclusive: 2147483647.0.0 is a syntactically valid version and gets a 404 not-found instead.
Emulator: the request is answered 404 ResourceNotFoundException (x-amzn-errortype: ResourceNotFoundException) with "The requested resource was not found." — a client-input error reported as a missing resource, with the wrong status, wrong error code and wrong message.
Why: a client cannot distinguish a malformed version from an absent one; retry/fallback logic keyed on 404 will treat an unfixable bad request as a transient absence, and SDK error-type dispatch routes to the wrong exception class.
Fix: input validation in the GetAvailableModuleVersion handler, ahead of the catalog lookup — parse each dotted component of the version label and raise ValidationException (400) when any exceeds 2147483647, with the message above.

Traces: rtbfabric-built-in-module-discovery-reads#task#1, #task#2, #task#3 (cause 1); #task#5, #task#6 (cause 2); #task#7 (cause 3).

## Evidence
Replay of fixture rtbfabric-built-in-module-discovery-reads (trace set simparity-wire-aws-v1), 6 mismatched steps:

Cause 1 — task#1 ListAvailableModules: expected 200 with modules[0..2] = module-noBid/NoBidModule, module-openrtbAttributeFilter/OpenRtbAttributeModule, module-rateLimiter/RateLimiterModule (each subscriptionType=AWS_BUILT_IN, subscriptionStatus=ACTIVE, moduleArn arn:aws:rtbfabric:<region>::modules/<moduleId>); actual 200 with module-observe/Observe, module-enrichheaders/Enrich-Request-Headers, module-enrichext/Enrich-Request-Ext.
  task#2 GetAvailableModule(moduleId=module-noBid): expected 200 with moduleId/moduleArn/moduleName/description/subscriptionType/subscriptionStatus/createdAt populated; actual 404, body carrying none of them.
  task#3 ListAvailableModuleVersions(moduleId=module-noBid): expected 200 with moduleId=module-noBid and versions=[{version, moduleVersionArn, status=ACTIVE, createdAt}]; actual 404, moduleId and versions absent.

Cause 2 — task#5 GetAvailableModule(moduleId=<absent module, module-absenta0b4e0b24036 in the recording>): expected 404 message "Module module-absenta0b4e0b24036 not found."; actual 404 message "The requested resource was not found.".
  task#6 GetAvailableModuleVersion(moduleId=module-noBid, version=2147483647.0.0): expected 404 message "Version 2147483647.0.0 of module module-noBid not found."; actual 404 message "The requested resource was not found.".

Cause 3 — task#7 GetAvailableModuleVersion(version=2147483648.0.0): expected HTTP 400 with message "Invalid version: 2147483648.0.0. Each number is at most 2147483647." and a ValidationException error type; actual HTTP 404, x-amzn-errortype: ResourceNotFoundException, message "The requested resource was not found.".

## Steps to Reproduce
1. Boot the emulator from this checkout and point an rtbfabric client (or the wire replay) at its data listener.
2. Cause 1: GET /available-modules?subscriptionType=AWS_BUILT_IN and observe module-noBid, module-openrtbAttributeFilter and module-rateLimiter are absent, replaced by per-ConfigurableAction inventions. Then GET /available-modules/module-noBid and GET /available-modules/module-noBid/versions and observe 404 where AWS returns 200 with the module body and its version list.
3. Cause 2: GET /available-modules/<module id that does not exist> and observe 404 with "The requested resource was not found." instead of "Module <that id> not found."; GET /available-modules/<a module the emulator does list>/versions/<a syntactically valid version it does not list> and observe the same generic message instead of "Version <that version> of module <that module> not found.".
4. Cause 3: GET /available-modules/<any module>/versions/2147483648.0.0 and observe 404 ResourceNotFoundException instead of 400 ValidationException with "Invalid version: 2147483648.0.0. Each number is at most 2147483647.". Compare with .../versions/2147483647.0.0, which must stay a 404 not-found.
5. Re-replay fixture rtbfabric-built-in-module-discovery-reads steps task#1, task#2, task#3, task#5, task#6 and task#7 to confirm all three causes are closed.
