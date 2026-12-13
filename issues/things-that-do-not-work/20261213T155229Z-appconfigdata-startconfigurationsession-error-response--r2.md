Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.appconfigdata#AppConfigData
Issue-Commit: 93bd08d24361267240476dd158af51b9a5040506

# StartConfigurationSession silently discards the Configuration refusal its own resolution computed, minting a 201 session bound to nothing

_Filed: 2026-12-13T15:52:29Z_
_Operation: StartConfigurationSession | Class: error-response_

> _Note: this issue was identified against the code base at commit `93bd08d24361267240476dd158af51b9a5040506`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`resolve_deployed_triple` resolves the triple, confirms a deployment stands, and then reads what that triple has IN FORCE through exactly the same two steps a poll uses — `served_in` under the AppConfig guard, then `source_content` once the guard is released. Both of those steps can hand back a modelled refusal (`UnresolvedResource::configuration`, which the poll path turns into `ResourceNotFoundException` with `ResourceType: "Configuration"`): `served_in` for a hosted configuration version the profile no longer holds (`configuration_version_not_hosted`) and for a triple with nothing in force for this session's rollout position (`no_deployed_configuration`), and `source_content` for an external source that holds no such version.

On the START path both refusals are thrown away with `Result::ok` / `.ok()`, collapsing three distinct outcomes into the single `None` binding. The crate's own comments beside that code assert the opposite — that a `None` binding has exactly ONE cause, "nothing in force" — so the code under those comments is doing something they rule out. The sibling read in the same file, `served_configuration`, propagates both refusals.

Two consequences follow from the collapse:

1. `StartConfigurationSession` answers 201 and persists a session for a triple whose deployed configuration cannot be read at all (hosted version deleted after the deployment, or the deployment's source version gone), handing the client a token whose very first `GetLatestConfiguration` is refused 404 — the refusal the start call had already computed and dropped.
2. The session minted that way carries `bound_configuration: None` for the rest of its life, so it permanently loses the withdrawal grace the crate implements: `Session::binding_in_force` returns `None` for a session "bound to no configuration at all", so once the triple is withdrawn such a session is refused immediately instead of being served from its binding for one `WITHDRAWAL_SPAN`, which is the documented behaviour of every other session.

Nothing in the crate pins this: no test touches `bound_configuration`, `configuration_version_not_hosted`, or a deleted hosted version (grep for `DeleteHostedConfigurationVersion|not_hosted|bound_configuration` over `tests/` returns no matches), so the two sides are free to drift further.

## Evidence

CODE — the START path discards the refusal, services/service-com-amazonaws-appconfigdata-appconfigdata/src/state.rs:1180-1203:
```
    let pending = served_in(
        &store,
        &resolved,
        application_identifier,
        environment_identifier,
        configuration_profile_identifier,
        target,
        now,
    )
    .and_then(Result::ok);
    // The AppConfig guard is released before an EXTERNAL source is read, so the two stores
    // are taken one at a time, never nested.
    drop(store);
    let configuration = pending
        .and_then(|pending| {
            source_content(
                engine,
                region,
                configuration_profile_identifier,
                pending,
            )
            .ok()
        })
        .map(Arc::new);
```

REPO SELF-CONTRADICTION (1) — the comment immediately above that code states ONE cause for a `None` binding, src/state.rs:1177-1179:
"// What the triple has in force right now is what the session is bound to. A triple
// that has been deployed into but has nothing in force binds no configuration, and
// that is the one session a poll has nothing to serve for."

REPO SELF-CONTRADICTION (2) — the field doc repeats the same single cause, src/state.rs:1088-1091:
```
    /// The configuration the triple serves at this instant, as
    /// [`Session::bound_configuration`] carries it — `None` when the profile has been
    /// deployed into the environment but has nothing in force there.
    pub configuration: Option<Arc<ServedConfiguration>>,
```

SIBLING PATH — the poll's read of the SAME two steps propagates both refusals, src/state.rs:1275-1295:
```
    let pending = match served_in(
        &store,
        resolved,
        ...
    )? {
        Err(unresolved) => return Some(Err(unresolved)),
        Ok(pending) => pending,
    };
    ...
    drop(store);
    Some(source_content(
        engine,
        region,
        configuration_profile_identifier,
        pending,
    ))
```
and the refusal it carries is a modelled 404 — src/state.rs:1459-1466 (`served_in`):
```
    let Some(version) = profile.resolve_hosted_version(&deployment.configuration_version) else {
        return Some(Err(UnresolvedResource::configuration(
            configuration_version_not_hosted(
                configuration_profile_identifier,
                &deployment.configuration_version,
            ),
        )));
    };
```
which src/ops/get_latest_configuration.rs:522-529 answers as `ResourceNotFoundException`:
```
                        return Err(GetLatestConfigurationErrorModeled::ResourceNotFoundException(
                            ResourceNotFoundException {
                                message: Some(unresolved.message.clone()),
                                resource_type: Some(unresolved.resource_type.to_string()),
                                referenced_by: unresolved.referenced_by(),
                            },
                        )
                        .into());
```

CODE — the grace a `None` binding permanently forfeits, src/state.rs:288-292:
```
    pub fn binding_in_force(&self, now: SystemTime) -> Option<&Arc<ServedConfiguration>> {
        self.bound_configuration
            .as_ref()
            .filter(|_| self.withdrawal_due_at.is_none_or(|due| now < due))
    }
```
with its doc at src/state.rs:283-284: "`None` from [`Session::withdrawal_due_at`] onwards, and `None` for a session bound to no configuration at all".

TEST COVERAGE — none. `grep -E 'DeleteHostedConfigurationVersion|not_hosted|configuration_version_not_hosted|bound_configuration' services/service-com-amazonaws-appconfigdata-appconfigdata/tests` reports "No matches.", so neither the swallowed `served_in` refusal nor the swallowed `source_content` refusal is exercised end to end.

## Steps to Reproduce

1. Boot the emulator with AppConfigData and the AppConfig control plane over one shared engine (as tests/all/configuration_session_poll.rs::Emulator does).
2. Create an application, an environment, and a `hosted` configuration profile; create a hosted configuration version (version 1) and StartDeployment it into the environment with a strategy that completes immediately, so `deployed_configuration_of` reports a standing rollout.
3. Call AppConfig's DeleteHostedConfigurationVersion for version 1, leaving the completed deployment in place and still naming version 1.
4. Call StartConfigurationSession over that triple. Observed: 201 with an InitialConfigurationToken — state.rs:1189 discarded the `UnresolvedResource::configuration(configuration_version_not_hosted(..))` that state.rs:1459-1466 had just produced, and the session is stored with `bound_configuration: None` (state.rs:1204-1209 -> start_session).
5. Call GetLatestConfiguration with that token. Observed: 404 ResourceNotFoundException with ResourceType "Configuration" — the very refusal the start call computed and dropped. So a start that answered 201 can never be followed by a serveable poll.
6. To see the second consequence, repeat steps 2-4 but, after the 201, re-create a hosted version and redeploy so polls succeed, then delete the environment. Compare with a session minted while the version WAS readable: the latter is served from `Session::bound_configuration` for one WITHDRAWAL_SPAN (state.rs:288-292, tests/all/deletion_does_not_break_a_bound_session.rs), while a session minted through the swallowed-refusal path has `bound_configuration: None` and is refused 404 on its very first withdrawn poll.
