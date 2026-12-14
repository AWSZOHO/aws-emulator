Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: a7c027b099843adbff3873b1cd1968f9323e9a13

# UpdateApplicationSettings stores a DatabaseArn that names no SAP HANA database, destroying the application's existing connection and reporting success

_Filed: 2026-12-14T05:15:54Z_
_Operation: UpdateApplicationSettings | Class: validation_

> _Note: this issue was identified against the code base at commit `a7c027b099843adbff3873b1cd1968f9323e9a13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateApplicationSettings$DatabaseArn` is stored verbatim onto the application with no resolution against the store. The crate already owns exactly one resolver for "does this ARN name a SAP HANA database of this Region" — `RegionState::holds_database` / `arn_names_a_database` — and three sibling handlers in this same crate (`PutResourcePermission`, `GetResourcePermission`, `DeleteResourcePermission`) call it to refuse such an ARN with a `ValidationException`, explicitly because "an ARN naming anything else — a registered application, a component of one ... — is an input to correct". `UpdateApplicationSettings` skips that helper entirely.

The consequence is not a harmless no-op. `StoredApplication::databases` applies `arn_names_a_database` as a SILENT FILTER, so for an ARN the resolver rejects (an `ssm-sap` ARN of resource type `application` or `component`, or any ARN embedding another Region) the stored value derives no database at all. Meanwhile `settle` has already replaced the application's previous SAP HANA connection with it, so:

- the previously connected database stops being derived, its ARN is collected into `destroyed` by `settle_application` and `forget_destroyed`/`forget_resource` then DELETE the tags and the resource permissions held on it;
- nothing is derived in its place, so `ListDatabases`, `GetDatabase` and `Application$AssociatedApplicationArns` report no replacement;
- yet the call answers 200 with `Message` = "Your request to update the SAP HANA database connection of application <id> has been submitted." and an `OperationId` whose record reaches `SUCCESS`.

So input the model admits (any value matching `SsmSapArn`'s `@pattern`) silently loses stored state and turns a request the crate's own resolver calls "an input to correct" into a reported success. `RegisterApplication$DatabaseArn` skips the same helper, but a registration loses nothing by it; the destructive path is this one.

## Evidence

The helper this handler skips, and the crate's own statement that it is the single resolution for an ARN-named database — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:2622-2638:
```
    /// Whether `arn` names a SAP HANA DATABASE this Region holds.
    ///
    /// Narrower than [`Self::holds_resource`] on purpose: the resource-permission calls
    /// are database-scoped, so the ARN they take has to name one of the databases the
    /// registrations of this Region named ([`Self::resolve_database`], the one resolution
    /// this crate does for a database named by ARN, which is also what `GetDatabase`
    /// reads and `ListDatabases` reports) — an application's own ARN or a component's
    /// resolves nothing here even though this Region holds that resource.
    pub fn holds_database(&self, region: &str, arn: &str) -> bool {
```

The sibling handler that DOES call it, refusing exactly this input — services/service-com-amazonaws-ssmsap-ssmsap/src/ops/put_resource_permission.rs:189-215:
```
        // `ActionType`, `ResourceArn` and `SourceResourceArn` are all modelled
        // ... the ARN has to name a SAP HANA database of one of this Region's registrations
        // ([`crate::state::RegionState::holds_database`], the one resolution this crate
        // does for a database named by ARN), and an ARN naming anything else — a
        // registered application, a component of one, another service's resource — is an
        // input to correct rather than a resource that has gone, so it is refused as the
        // `ValidationException` this operation declares, tagged with the input member it
        // is about.
        if !state
            .region(&region)
            .holds_database(&region, &input.resource_arn)
        {
            return Err(PutResourcePermissionErrorModeled::ValidationException(
                crate::state::invalid_database_arn(
                    Some(RESOURCE_ARN_MEMBER),
                    &input.resource_arn,
                ),
            )
            .into());
        }
```

The same crate states that `UpdateApplicationSettings$DatabaseArn` carries the identical documented meaning that resolver is about — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:3362-3367:
```
/// Whether `arn` names a SAP HANA DATABASE of the Region `region`, which is what the
/// members that carry one are documented to name — "The Amazon Resource Name of the SAP
/// HANA database"
/// (`smithy_query(query="doc", shape="com.amazonaws.ssmsap#RegisterApplicationInput",
/// member="DatabaseArn")`, the same prose `UpdateApplicationSettings$DatabaseArn`
/// carries).
```

The handler stores it with no such check — services/service-com-amazonaws-ssmsap-ssmsap/src/ops/update_application_settings.rs:341-348:
```
        application.file_pending(
            now,
            crate::state::PendingChange::Settings(crate::state::PendingSettings {
                credentials,
                backint: input.backint,
                database_arn: input.database_arn,
            }),
        );
```
…and reports it as a change that was taken — update_application_settings.rs:292-295:
```
        if input.database_arn.is_some() {
            changes.push(crate::state::SettingsChange::DatabaseConnection);
        }
        let message = crate::state::settings_update_message(&application.id, &changes);
```

Where the stored value is silently dropped instead of refused — services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:1342-1346:
```
        let named_by_arn = self
            .database_arn
            .as_deref()
            .filter(|arn| arn_names_a_database(region, arn))
            .and_then(|arn| database_name_from_arn(arn).map(|name| (arn, name)));
```

And where the previously connected database's tags and grants are then destroyed — state.rs:2229-2243 (`settle_application` diffs `resource_arns` across the settling `PendingChange::Settings` into `destroyed`) feeding state.rs:2372-2375:
```
    fn forget_resource(&mut self, arn: &str) {
        self.tags_by_arn.remove(arn);
        self.resource_permissions.remove(arn);
    }
```

Test coverage: `tests/all/settings_destroyed_databases.rs` and `tests/all/update_application_settings.rs` exercise the settings path; `tests/all/permission_target_scope.rs` and `tests/all/resource_permissions.rs` pin the sibling refusal through `holds_database`. No test in the crate pins acceptance of an `UpdateApplicationSettings$DatabaseArn` that `arn_names_a_database` rejects, and no comment in the crate states a reason for the divergence.

## Steps to Reproduce

1. Register a HANA application `app-a` in us-east-1 with a credential naming database `HDB`, so `ListDatabases` reports one database with ARN `arn:aws:ssm-sap:us-east-1:<acct>:database/app-a/HDB`.
2. Wait out TRANSITION_SPAN so the registration settles ACTIVATED/SUCCESS.
3. TagResource on that database ARN with `{"env":"prod"}`, and PutResourcePermission granting RESTORE on it; confirm ListTagsForResource and GetResourcePermission report them.
4. Call UpdateApplicationSettings with ApplicationId=`app-a` and DatabaseArn set to the application's OWN ARN (`arn:aws:ssm-sap:us-east-1:<acct>:application/app-a`) — a value the `SsmSapArn` @pattern admits and that `holds_database` rejects.
5. Observe HTTP 200 with Message "Your request to update the SAP HANA database connection of application app-a has been submitted." and an OperationId; GetOperation on it reaches SUCCESS after TRANSITION_SPAN.
6. Call PutResourcePermission with that same ARN as ResourceArn and observe it is refused with ValidationException "Database ARN '...' is not valid" — the same value one handler stores and another calls an input to correct.
7. After the settings settle, call ListDatabases for `app-a`: the connection names no database. Call ListTagsForResource and GetResourcePermission on the original database ARN: the tags and the grant are gone.
