Issue-Source: trace-sweep-divergence
Issue-Trace: assurance-custom-framework-draft-publish-lifecycle
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: assurance-custom-framework-draft-publish-lifecycle assurance-custom-framework-publish-pending-to-active assurance-framework-enablement-in-project
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance|GetFramework|2xx->2xx|$.framework.status
Issue-Key: assurance|GetFramework|2xx->2xx|$
Issue-Key: assurance|GetFramework|2xx->2xx|$.framework.environment
Issue-Key: assurance|GetFramework|2xx->2xx|$.framework.title
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: 45ac5e5342598784795728d1d9b3dc3cfe169110

# Framework publish leaves status PENDING instead of transitioning to ACTIVE

> _Note: this issue was identified against the code base at commit `45ac5e5342598784795728d1d9b3dc3cfe169110`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetFramework

## Description
Publishing a custom framework never reaches the terminal state in this emulator: the framework's status stays PENDING forever, so GetFramework never reports ACTIVE. 3 causes.

Cause 1 of 3 — GetFramework reports PENDING after the framework was published.
AWS: Smithy: Framework.status -> ReleaseStatus enum [ACTIVE, PENDING, PRE_PROD]; recorded behavior shows a published CUSTOM framework settling at status ACTIVE.
Emulator: GetFramework returns 200 with $.framework.status = 'PENDING' after publish.
Why: a client that publishes a framework and then gates on ACTIVE before enabling it in a project blocks forever; anything that reads the framework's status makes the wrong decision.
Fix: the publish operation's state transition (the framework store's status field must advance to ACTIVE) — GetFramework's serializer is reporting stored state faithfully.
Traces: assurance-custom-framework-draft-publish-lifecycle#task#13.

Cause 2 of 3 — the same transition under a poll: GetFramework polled for status ACTIVE never converges, 13 attempts over the 60s budget, status still PENDING; every other member of the framework body (type CUSTOM, frameworkName, environment, frameworkVersion, title, description) matches. Traces: assurance-custom-framework-publish-pending-to-active#task#7.

Cause 3 of 3 — framework enablement in a project reads a framework that is both un-published and un-updated. GetFramework returns 200 with status 'PENDING' where AWS reports 'ACTIVE', and $.framework.title still carries the pre-update value where AWS reports the title set by the preceding update ('<title> v1' form), i.e. the publish transition and the title update are both lost. The recorded expectation for $.framework.environment is the fixture's environment placeholder resolved to the environment id, so only status and title are emulator defects here. Traces: assurance-framework-enablement-in-project#task#11.

## Evidence
Representative (cause 1), fixture assurance-custom-framework-draft-publish-lifecycle step task#13, GetFramework, 200 expected and 200 received: $.framework.status value_mismatch (expected 'ACTIVE', got 'PENDING').
Cause 2, assurance-custom-framework-publish-pending-to-active#task#7: '$.framework.status: poll: not in [ACTIVE] after 13 attempt(s)', poll capped at 60s, body otherwise identical.
Cause 3, assurance-framework-enablement-in-project#task#11: $.framework.status expected 'ACTIVE' got 'PENDING'; $.framework.title expected the updated title, got the original.

## Steps to Reproduce
1. Replay fixture assurance-custom-framework-draft-publish-lifecycle up to task#13: create a draft custom framework, publish it, then GetFramework.
2. Observe $.framework.status is 'PENDING' where AWS reports 'ACTIVE'.
3. assurance-custom-framework-publish-pending-to-active#task#7 polls the same read for ACTIVE and times out after 13 attempts.
4. assurance-framework-enablement-in-project#task#11 shows the same stuck status together with a lost title update.
