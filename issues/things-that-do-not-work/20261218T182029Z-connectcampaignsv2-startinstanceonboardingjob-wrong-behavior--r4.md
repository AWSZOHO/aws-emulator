Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: b28f4358d2a828ad2e6690438652a2da18ff3924

# The instance-refusal-sentence census claims every instance-scoped operation and "all three classes", but it tables four classes and omits StartInstanceOnboardingJob together with the fifth sentence only that operation states

_Filed: 2026-12-18T18:20:29Z_
_Operation: StartInstanceOnboardingJob | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b28f4358d2a828ad2e6690438652a2da18ff3924`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/instance_refusal_messages.rs` is this crate's one home for the rule "a 404 `ResourceNotFoundException` about a `connectInstanceId` carries the sentence the ANSWERING operation's own wire states". Its module header and the doc over its row table each make an unqualified COMPLETENESS claim — the rows span "every instance-scoped one, across all three classes" / "Every operation that resolves a `connectInstanceId` against this service's instance-onboarding store" — and its one cross-product test is even named `every_instance_scoped_refusal_carries_its_resources_one_text`.

Two things in the same file contradict those claims.

1. The file's own `Refusal` enum declares FOUR classes, not three: `Config`, `Instance`, `NotOnboarded`, `Job` — which is also exactly what the module header's own bullet list enumerates (four bullets, one per class). So "all three classes" is false against the enum directly under it.

2. `instance_scoped_operations()` carries 10 rows and `StartInstanceOnboardingJob` appears nowhere in the file (`grep -n 'StartInstanceOnboardingJob\|instance_id_not_found' tests/all/instance_refusal_messages.rs` → no match; the only `onboarding` hits are the two onboarding-JOB rows and the `Setup::Onboarding` fixture). `StartInstanceOnboardingJob` is instance-scoped — it takes `connectInstanceId` as an `@httpLabel`, resolves it, and answers the modelled 404 `ResourceNotFoundException` — and the sentence it states, `instance_id_not_found_message` ("ConnectInstanceId not found {id}."), is a FIFTH sentence this census never states: the helper is neither imported nor named in `Refusal::message`, which spells out only the four it does cover.

The consequence is that the one suite written so that no instance-scoped 404 sentence can go unassigned assigns neither `StartInstanceOnboardingJob` nor its sentence, while announcing that it assigns all of them: the sentence of the operation that MINTS every instance configuration is outside the census that exists to keep these sentences from drifting. There is no wire divergence today — the handler composes `crate::state::instance_id_not_found_message(&input.connect_instance_id)` and `tests/all/connect_instance_registry_gate.rs` does assert that sentence for this operation in its own class table — which is why this is LOW. The fix is to add the `StartInstanceOnboardingJob` row (method `PUT`, path `{instance_path}/onboarding`, body `{"encryptionConfig": {"enabled": false}}`) with a new `Refusal::InstanceId` arm spelling `ConnectInstanceId not found {instance}.`, and to correct "all three classes" to the number of classes the enum declares; no handler, response or existing assertion changes.

## Evidence

The completeness claims — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/instance_refusal_messages.rs:29-34:

```
//! The rows differ along what the rule generalises over: the operation (every
//! instance-scoped one, across all three classes), the form of the instance id (its
//! length bounds, the punctuation its pattern admits, the uuid form a Connect instance
//! id takes) and WHY the instance cannot be served — unknown to Amazon Connect,
//! registered but never onboarded, onboarding still in progress, onboarded only in
//! another region, or its configuration deleted since.
```

restated over the table itself — instance_refusal_messages.rs:112-116:

```
/// Every operation that resolves a `connectInstanceId` against this service's
/// instance-onboarding store, with the request bodies the model requires, as
/// `smithy_query(query="operation", operation="GetConnectInstanceConfig,...")` binds
/// them.
fn instance_scoped_operations(instance: &str) -> Vec<Op> {
```

and in the test's own name — instance_refusal_messages.rs:270-271:

```
#[tokio::test]
async fn every_instance_scoped_refusal_carries_its_resources_one_text() {
```

The file's own class enum declares FOUR, not three — instance_refusal_messages.rs:54-65:

```
/// Which sentence an operation's own wire states, and so which text its 404 carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Refusal {
    /// The instance's Campaigns configuration reported as not found, naming it.
    Config,
    /// The instance reported as not usable by Campaigns.
    Instance,
    /// The instance reported as not onboarded.
    NotOnboarded,
    /// The instance's onboarding job reported as not existing.
    Job,
}
```

and the sentences it spells are those four alone — instance_refusal_messages.rs:71-84:

```
    fn message(self, instance: &str) -> String {
        match self {
            Refusal::Config => format!("ConnectInstanceConfig not found {instance}."),
            Refusal::Instance => {
                "Connect Instance does not exist or is not enabled to use Campaigns.".to_string()
            }
            Refusal::NotOnboarded => "Instance is not onboarded".to_string(),
            Refusal::Job => format!(
                "Instance onboarding record does not exist for aws account id {} and \
                 instance id {instance}",
                ::engine::emulator_account_id()
            ),
        }
    }
```

The ten rows the table holds, in order: `GetConnectInstanceConfig` (:119-125), `DeleteConnectInstanceConfig` (:126-132), `GetInstanceCommunicationLimits` (:133-139), `PutInstanceCommunicationLimits` (:140-150), `ListConnectInstanceIntegrations` (:151-157), `PutConnectInstanceIntegration` (:158-166), `DeleteConnectInstanceIntegration` (:167-175), `CreateCampaign` (:176-191), `GetInstanceOnboardingJobStatus` (:192-198), `DeleteInstanceOnboardingJob` (:199-205). `StartInstanceOnboardingJob` is not among them, and `grep -n 'StartInstanceOnboardingJob\|instance_id_not_found' tests/all/instance_refusal_messages.rs` returns no match — the import list at :39-41 names only `instance_config_not_found_message, onboarding_job_not_found_message`.

The omitted operation really is instance-scoped and really does answer this class — src/ops/start_instance_onboarding_job.rs:280-303:

```
        match crate::state::connect_instance_registry_refusal(
            &*self.engine,
            &input.connect_instance_id,
        ) {
            None => {}
            Some(crate::state::ConnectInstanceRefusal::NoSuchInstance) => {
                ...
                return Err(StartInstanceOnboardingJobErrorModeled::ResourceNotFoundException(
                    ResourceNotFoundException {
                        // The instance id itself is reported unresolved, naming it:
                        // the sentence this service's onboarding plane states (see
                        // `crate::state::instance_id_not_found_message`).
                        message: crate::state::instance_id_not_found_message(
                            &input.connect_instance_id,
                        ),
```

with a sentence of its own that the crate documents as a per-operation instance-scoped 404 text beside the four the census tables — src/state.rs:2608-2621:

```
/// What `StartInstanceOnboardingJob` answers when the account's Amazon Connect registry
/// holds no instance under the id a request names: the instance id itself is reported
/// unresolved, naming it.
...
pub fn instance_id_not_found_message(connect_instance_id: &str) -> String {
    format!("ConnectInstanceId not found {connect_instance_id}.")
}
```

The model binds the operation on the instance label the census says it spans — OPERATIONS.md:218-222:

```
## StartInstanceOnboardingJob

- **Route:** `PUT /v2/connect-instance/{connectInstanceId}/onboarding`
- **Traits:** @idempotent
- **Input:** `connectInstanceId` (string, len 1..256, pattern ^[-_.a-zA-Z0-9]+$, @httpLabel, required), `encryptionConfig` (EncryptionConfig, required)
```

Test coverage surveyed (why this is LOW, not HIGH): the sentence itself IS asserted for this operation elsewhere — tests/all/connect_instance_registry_gate.rs:151-156:

```
        (
            "StartInstanceOnboardingJob",
            ("PUT", onboarding.clone(), onboarding_body.clone()),
            ("PUT", onboarding.clone(), onboarding_body),
            instance_id_not_found_message,
        ),
```

so what is missing is the census row and the class count, not the behaviour.

## Steps to Reproduce

1. Read `tests/all/instance_refusal_messages.rs:29-34` and `:112-116`: both state the rows span EVERY instance-scoped operation, "across all three classes"; the test at `:271` is named `every_instance_scoped_refusal_carries_its_resources_one_text`.
2. Read the `Refusal` enum at `tests/all/instance_refusal_messages.rs:54-65` and count the variants: four (`Config`, `Instance`, `NotOnboarded`, `Job`) — which is also the number of bullets the module header lists at `:12-24`. "all three classes" contradicts the enum in the same file.
3. Count the rows of `instance_scoped_operations()` at `tests/all/instance_refusal_messages.rs:118-206`: ten, listed in the evidence above.
4. Run `grep -n 'StartInstanceOnboardingJob\|instance_id_not_found' services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/instance_refusal_messages.rs` — no match: the operation is driven nowhere in the census and its sentence helper is neither imported (`:39-41`) nor spelled in `Refusal::message` (`:71-84`).
5. Read `src/ops/start_instance_onboarding_job.rs:280-303`: the operation resolves its `connectInstanceId` and answers the modelled 404 `ResourceNotFoundException` with `crate::state::instance_id_not_found_message(&input.connect_instance_id)` — a fifth instance-scoped sentence the census never states.
6. Read `tests/all/connect_instance_registry_gate.rs:151-156`: that suite does assert the sentence for this operation, confirming the gap is the census's false completeness claim and wrong class count rather than a mis-served refusal.
