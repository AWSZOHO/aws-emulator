Issue-Source: trace-sweep-divergence
Issue-Trace: assurance-environment-lookup-and-paging-refusals
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: assurance-environment-lookup-and-paging-refusals assurance-custom-framework-draft-create-and-delete assurance-custom-framework-draft-publish-lifecycle
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance|GetEnvironment|4xx->4xx|$.__type
Issue-Key: assurance|GetEnvironment|4xx->4xx|status
Issue-Key: assurance|CreateFramework|4xx->4xx|$.__type
Issue-Key: assurance|CreateFramework|4xx->4xx|status
Issue-Related: 20261218T135005Z-assurance-resourcenotfound-and-conflict-messages-use-emulator-prose-not.md
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: 45ac5e5342598784795728d1d9b3dc3cfe169110

# Environment lookup refusals return the wrong exception type and unqualified __type

> _Note: this issue was identified against the code base at commit `45ac5e5342598784795728d1d9b3dc3cfe169110`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEnvironment

## Description
Where AWS Assurance refuses a malformed identifier up front, this emulator either leaks an internal deserializer message, classifies the refusal as the wrong error (404 vs 400 and vice versa), or emits an unqualified `__type`. All three causes also show the emulator serializing `__type` as the bare shape name where AWS sends the namespace-qualified `com.amazon.truenorthfrontendservice#<Shape>`. 3 causes.

Cause 1 of 3 — GetEnvironment with both union members set reports a deserializer internal.
AWS: Smithy: GetEnvironment.lookup -> EnvironmentLookup, a union of environmentArn | domain documented "Provide exactly one of environmentArn or domain"; error ValidationException (httpError 400). Recorded message: `Exactly one of 'environmentArn' or 'domain' must be provided` — entirely fixed text.
Emulator: 400 with `union 'EnvironmentLookup' had more than one member set`, the generic union-deserialization message naming the internal shape.
Why: the client is told about the emulator's parser instead of the API rule, and anything matching AWS's message does not match.
Fix: GetEnvironment's input validation (raise the modelled ValidationException with AWS's text instead of surfacing the union deserializer's error).
Traces: assurance-environment-lookup-and-paging-refusals#task#3.

Cause 2 of 3 — GetEnvironment with a malformed domain returns 404 instead of 400.
AWS: Smithy: EnvironmentLookup.domain -> DomainIdentifier @length 3..64 @pattern ^[a-z][a-z0-9-]{1,62}[a-z0-9]$|^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$. A value that does not match (e.g. one containing an underscore and uppercase letters) is refused with 400, __type `com.amazon.truenorthfrontendservice#ValidationException` and message `The domain must be 3-64 characters: lowercase letters, digits and hyphens, starting with a letter and ending with a letter or digit, or the environment's UUID.` — fixed text, no variable parts.
Emulator: 404 with __type `ResourceNotFoundException` (also unqualified) and message `Environment <domain> not found.` — it skips the constraint check and goes straight to a lookup miss.
Why: a client cannot distinguish a malformed request from a missing environment; retry/creation logic keyed on 404 misfires on input it should have been told to fix.
Fix: GetEnvironment's input validation must apply the domain pattern/length before the state lookup; the error serializer must emit the qualified __type.
Traces: assurance-environment-lookup-and-paging-refusals#task#4.

Cause 3 of 3 — CreateFramework with the reserved `AWS:` prefix returns 400 ValidationException instead of 404 ResourceNotFoundException.
AWS: Smithy: FrameworkName @pattern ^[a-zA-Z0-9][a-zA-Z0-9._:-]*$, documented "Names that begin with AWS: are reserved for AWS managed frameworks"; CreateFramework errors include ResourceNotFoundException (404). Recorded: creating `AWS:<name>` returns 404 with __type `com.amazon.truenorthfrontendservice#ResourceNotFoundException` and message `Framework not found: AWS:<frameworkName>` — fixed text "Framework not found: " plus the requested name, i.e. AWS resolves the reserved prefix to the managed-framework namespace and reports the managed framework as missing.
Emulator: 400 with __type `ValidationException` (unqualified) and message `The framework name AWS:<frameworkName> must not start with AWS: because that prefix is reserved for AWS managed frameworks.`
Why: the status class is wrong (400 vs 404), so a client's not-found handling never runs and its validation handling runs instead.
Fix: CreateFramework's handler/validation — route a reserved-prefix name to the managed-framework lookup and report ResourceNotFoundException.
Traces: assurance-custom-framework-draft-create-and-delete#task#7; assurance-custom-framework-draft-publish-lifecycle#task#3.

## Evidence
Representative (cause 1), fixture assurance-environment-lookup-and-paging-refusals step task#3, GetEnvironment, 400 expected and 400 received: $.message expected "Exactly one of 'environmentArn' or 'domain' must be provided", got "union 'EnvironmentLookup' had more than one member set".
Cause 2, same fixture task#4: status expected 400, got 404; $.__type expected 'com.amazon.truenorthfrontendservice#ValidationException', got 'ResourceNotFoundException'; $.message expected "The domain must be 3-64 characters: lowercase letters, digits and hyphens, starting with a letter and ending with a letter or digit, or the environment's UUID.", got 'Environment <domain> not found.'
Cause 3, assurance-custom-framework-draft-create-and-delete#task#7: status expected 404, got 400; $.__type expected 'com.amazon.truenorthfrontendservice#ResourceNotFoundException', got 'ValidationException'; $.message expected 'Framework not found: AWS:<name>', got 'The framework name AWS:<name> must not start with AWS: because that prefix is reserved for AWS managed frameworks.'
4 fixture steps across 3 clusters.

## Steps to Reproduce
1. Replay fixture assurance-environment-lookup-and-paging-refusals step task#3: GetEnvironment with both lookup.environmentArn and lookup.domain set; observe the union deserializer message.
2. Same fixture task#4: GetEnvironment with a domain that violates the DomainIdentifier pattern; observe 404 ResourceNotFoundException instead of 400 ValidationException.
3. assurance-custom-framework-draft-create-and-delete#task#7: CreateFramework with a framework name prefixed 'AWS:'; observe 400 ValidationException instead of 404 'Framework not found: AWS:<name>'.
4. In all three, note __type is the bare shape name rather than 'com.amazon.truenorthfrontendservice#<Shape>'.
