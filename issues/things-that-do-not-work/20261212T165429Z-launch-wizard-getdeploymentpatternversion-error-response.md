Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.launchwizard#LaunchWizard
Issue-Commit: 7a54634ff61a41f8f4979187be8ef52764d73382

# Boundary refusals on GetDeploymentPatternVersion answer ValidationException, an error that operation does not declare

_Filed: 2026-12-12T16:54:29Z_
_Operation: GetDeploymentPatternVersion | Class: error-response_

> _Note: this issue was identified against the code base at commit `7a54634ff61a41f8f4979187be8ef52764d73382`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`EmulatedService::override_refusal` rewords EVERY framework-level constraint refusal of this service with the wire code `ValidationException` (HTTP 400). It is applied unconditionally, on the stated premise that the model declares that error on every operation of this service that takes constrained input.

That premise is false for exactly one operation: `GetDeploymentPatternVersion`. Its modelled error list holds only `InternalServerException` (500) and `ResourceNotFoundException` (404) — no `ValidationException` — yet all three of its input members are `@required` and constrained (`workloadName` len 1..100 + `@pattern`, `deploymentPatternName` len 1..256 + `@pattern`, `deploymentPatternVersionName` len 5..30 + `@pattern`). So a request to `POST /getDeploymentPatternVersion` that breaks one of those bounds (e.g. `deploymentPatternVersionName: "1.0"`, four characters, below the declared floor of five) never reaches the handler and is answered with a 400 `ValidationException` — an error shape this operation does not declare, which a generated SDK client cannot map onto any of the operation's modelled errors.

The defect is twofold and both halves are in this crate: (a) the comment that justifies the blanket override states a rule about this service's own model that the model contradicts for this operation, and (b) the override therefore emits an undeclared error code for it. No test in the crate exercises a boundary refusal on this path, so nothing pins the current answer.

## Evidence

The override and its stated justification — `services/service-com-amazonaws-launchwizard-launchwizard/src/service.rs:117-136`:

```
        // This service's model declares `ValidationException` (HTTP 400) on every
        // operation that takes constrained input, which is also the code the
        // framework names by default — so the code is restated here deliberately,
        // because the message is replaced and a client branches on the pair.
...
            Refusal::Invalid(violations) if !violations.is_empty() => Some(Refused {
                code: "ValidationException".to_string(),
                message: crate::state::validation_report(violations),
            }),
```

The model contradicts that premise for this one operation — `services/service-com-amazonaws-launchwizard-launchwizard/OPERATIONS.md:128-134` (generated from `smithy-model/com-amazonaws-launchwizard-launchwizard.json`, "re-rendered from the Smithy model every time the service is scaffolded"):

```
## GetDeploymentPatternVersion

- **Route:** `POST /getDeploymentPatternVersion -> 200`
- **Traits:** @readonly
- **Input:** `workloadName` (string, len 1..100, pattern ^[A-Za-z][a-zA-Z0-9-_]*$, required), `deploymentPatternName` (string, len 1..256, pattern ^[A-Za-z0-9][a-zA-Z0-9-]*$, required), `deploymentPatternVersionName` (string, len 5..30, pattern ^(([A-Za-z0-9][a-zA-Z0-9-]*)|(\d+\.\d+\.\d+))$, required)
- **Output:** `deploymentPatternVersion` (DeploymentPatternVersionDataSummary)
- **Errors:** `InternalServerException (HTTP 500)`, `ResourceNotFoundException (HTTP 404)`
```

`smithy_query(query="operation", operation="GetDeploymentPatternVersion")` agrees: `"errors": [{"shape": "InternalServerException", ... 500}, {"shape": "ResourceNotFoundException", ... 404}]`. Every other operation on the checklist does list `ValidationException` (OPERATIONS.md:32, 39, 47, 54, 62, 70, 78, 86, 94, 102, 110, 118, 126, 142).

The handler itself only ever builds the two errors the model gives it — `src/ops/get_deployment_pattern_version.rs:92-97`:

```
pub enum GetDeploymentPatternVersionErrorModeled {
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
}
```

Test coverage: no test drives an out-of-bounds input at this path. `tests/all/not_found_resource_kind.rs:60-74` deliberately keeps every probe inside the shape so the answer stays a 404 — "`DeploymentPatternVersionName` is @length(min: 5, max: 30) with @pattern ... so the rows span both forms it allows and each published length bound" — and `refusal_message` (line 100-109) asserts `.refused(case, path, body, 404, "ResourceNotFoundException")`. `tests/all/deployment_pattern_versions.rs`, `catalogue_resolution_single_source.rs`, `catalogue_published_urls.rs`, `catalogue_entry_identity.rs` and `catalogue_aws_deployment_patterns.rs` are the other suites touching `/getDeploymentPatternVersion`; none asserts a 400.

## Steps to Reproduce

1. Start the emulator with the launchwizard service mounted.
2. POST /getDeploymentPatternVersion with body {"workloadName": "SAP", "deploymentPatternName": "SapHanaSingle", "deploymentPatternVersionName": "1.0"} — the version name is 4 characters, below the modelled @length(min: 5).
3. Observe HTTP 400 with wire error code `ValidationException` (from src/service.rs:131-134).
4. Compare against the operation's modelled error list in OPERATIONS.md:134 / smithy_query(query="operation", operation="GetDeploymentPatternVersion"): only InternalServerException (500) and ResourceNotFoundException (404) are declared, so the answered code belongs to no error this operation declares.
