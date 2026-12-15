Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: 4c7f6e58d4a1f2f6836b8b9acb1a53834c78ac2a

# An expired AppInstanceUser is deleted on entry to every handler, so its expiration settings can never be updated

_Filed: 2026-12-15T20:11:48Z_
_Operation: PutAppInstanceUserExpirationSettings | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4c7f6e58d4a1f2f6836b8b9acb1a53834c78ac2a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model documents that an `AppInstanceUser` whose expiration period has elapsed is NOT gone the instant it falls due: it stays visible ("appear as active") until a background process removes it, and a caller may call `PutAppInstanceUserExpirationSettings` on it in the meantime, which the service honours.

This crate makes that state unreachable. Every operation of the service reaches its store through `crate::state::service_state`, and that function materialises the deletion of every user whose period has elapsed BEFORE the handler body runs, using `due <= now` as the test. `PutAppInstanceUserExpirationSettings` itself calls `service_state` as its first statement, so by the time its handler body executes the user it was addressed to has already been removed from the store, from `users_by_arn`, from the shared tag directory (withdrawn), from the identity-name directory and from the admin directory. The put therefore cannot resolve the user and answers the unresolved-ARN refusal (`BadRequestException` / `Code: NotFound`), and `DescribeAppInstanceUser` answers the same.

The net effect is that the "expired but not yet deleted" state the model describes has zero extent in this emulator, so:
  * an expired user never "appears as active" to any read, and
  * no put can lengthen (or clear) the settings of an expired user to retain it — the one case the model calls out explicitly.

The handler's own comment claims the opposite of what the code does for this case: it says the settings are honoured "whether they bring the user's deletion forward or PUSH IT OUT", but a user already past its due instant is deleted by `service_state` before the handler can push anything out.

## Evidence

Model (smithy_query query="doc" shape="PutAppInstanceUserExpirationSettings"), mirrored VERBATIM into the handler's own module doc at services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/put_app_instance_user_expiration_settings.rs:43-47:

    //! Sets the number of days before the AppInstanceUser is automatically deleted. A
    //! background process deletes expired AppInstanceUsers within 6 hours of expiration. Actual
    //! deletion times may vary. Expired AppInstanceUsers that have not yet been deleted appear
    //! as active, and you can update their expiration settings. The system honors the new
    //! settings.

The code that makes that unreachable — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state.rs:783-789 (`service_state`, the one entry every handler uses):

    pub fn service_state<Eng: Send + Sync + 'static>(
        engine: &Eng,
    ) -> Option<::engine::ServiceState<ComAmazonawsChimesdkidentityChimeidentityserviceState>> {
        let engine = (engine as &dyn ::std::any::Any).downcast_ref::<::engine::InMemoryEngine>()?;
        user_expiration::collect_expired_app_instance_users(engine, SystemTime::now());
        Some(engine.state::<ComAmazonawsChimesdkidentityChimeidentityserviceState>())
    }

The due test and the removal — src/state/user_expiration.rs:76-78 and :120-123:

    pub fn is_expired_at(record: &AppInstanceUserRecord, now: SystemTime) -> bool {
        expires_at(record).is_some_and(|due| due <= now)
    }
    ...
    for arn in expired {
        if store.remove_user(&arn).is_none() {
            continue;
        }

The put calls `service_state` first, so the collection runs before its body — src/ops/put_app_instance_user_expiration_settings.rs:156:

            let state = crate::state::service_state(&*self.engine).ok_or_else(|| {

and then refuses, because the user it was addressed to is already gone — src/ops/put_app_instance_user_expiration_settings.rs:176:

            let Some(record) = state.user_mut(&input.app_instance_user_arn) else {

The handler comment the code under it breaks — src/ops/put_app_instance_user_expiration_settings.rs:203-208:

            // The settings are honoured from the moment they are written, whether they bring
            // the user's deletion forward or push it out: the deletion itself is materialised
            // by the crate's ONE collection of users whose period has elapsed
            // ([`crate::state::user_expiration`]), which runs before any operation of this
            // service is served, so nothing is deleted inside this handler — not even a user
            // these very settings have just made due.

Test coverage: no existing test exercises a put against an ALREADY-expired user. In tests/all/user_expiration_settings.rs:658-757 (`the_settings_in_effect_are_the_ones_the_deletion_honours`) the put at line 726 (`put_expiration(&emulator, &user, row.written.clone()).await`) always runs BEFORE the ageing at line 732 (`age_user(&emulator, &user, row.age);`), so every row writes its settings while the user is still inside its period. tests/all/user_expiration_settings.rs:524-528 pins the opposite side of the gap:

    /// RULE: a user whose `ExpirationDays` have elapsed since the instant its
    /// `ExpirationCriterion` names has been deleted by the service — every later call addressed
    /// to it is answered exactly as a call addressed to a user this service does not hold

## Steps to Reproduce

1. Start the emulator and point a chime-sdk-identity client at it.
2. POST /app-instances with Name="demo", ClientRequestToken="tok-1" -> 201, note AppInstanceArn.
3. POST /app-instance-users with that AppInstanceArn, AppInstanceUserId="u1", Name="U One", ClientRequestToken="tok-2" and ExpirationSettings {ExpirationDays: 1, ExpirationCriterion: "CREATED_TIMESTAMP"} -> 201, note AppInstanceUserArn.
4. Put the user past its due instant: let a day elapse, or age its stored created_timestamp the way tests/all/user_expiration_settings.rs:473 `age_user` does (record.created_timestamp -= 2 days).
5. GET /app-instance-users/{AppInstanceUserArn}. Expected per the model sentence quoted above: the expired user still "appears as active" because the background deletion has not run yet. Actual: 400 with Code "NotFound" and Message "AppInstanceUser <arn> does not exist" — `service_state` deleted it on entry.
6. PUT /app-instance-users/{AppInstanceUserArn}/expiration-settings with ExpirationSettings {ExpirationDays: 5475, ExpirationCriterion: "CREATED_TIMESTAMP"}. Expected per the model: 200, the new settings honoured and the user retained. Actual: 400 Code "NotFound" — the user was deleted before the handler body ran, so an expired user's settings can never be updated.
