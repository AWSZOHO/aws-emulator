Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.personalizeevents#AmazonPersonalizeEvents
Issue-Commit: f47debdc6182b2fc7044f7279ee946aa42a62dbc

# The metadata-put failure rendering (in-use sentence + batch assembly) is written out three times, once per metadata handler

_Filed: 2026-12-13T00:12:07Z_
_Operation: PutActions | Class: maintainability_

> _Note: this issue was identified against the code base at commit `f47debdc6182b2fc7044f7279ee946aa42a62dbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`PutItems`, `PutUsers` and `PutActions` share one implementation of their behaviour (`crate::state::put_metadata_records`) and one failure type (`crate::state::MetadataPutError`), and `state.rs` says so explicitly: the error type's doc states that each handler renders it as "the same triple for all three", and the module header says this module holds the rules the handlers share "so the operation files agree on one implementation of each instead of carrying five copies that can drift apart".

The rendering itself, however, is not in that module: each of the three handlers carries its own copy of the same three-step pass — build `Vec<(&str, Option<&str>)>` from the batch, call `put_metadata_records`, then `match` the failure into `InUse -> ResourceInUseException` carrying the sentence `"The dataset with the ARN {} is in use."` and `InvalidInput(message) -> InvalidInputException`. The three copies differ only in the input list field, the `MetadataKind`, the `properties` member label and the error enum's name; the branch structure and the in-use sentence are character-for-character identical.

That is one rule with three copies, and nothing pins the part most likely to drift: no test in the crate asserts the in-use sentence at all (`grep -n 'is in use' tests/` finds nothing; the in-use test asserts only status 409 and the error code), so a change to one copy's wording — or a copy that forgets the 409 branch and renders the fault as a 400 — would leave the three operations answering differently for the same fault with every test still green.

The crate already shows the shape of the fix for its other shared rule: the two event-stream handlers do not inline their refusal construction, they each call a one-line `invalid_input(...)` helper, and the retention/ingestion rules were moved into `state.rs`/`state/event_stream.rs` for exactly this reason. Giving `MetadataPutError` (or `MetadataKind`) the in-use sentence and the batch assembly, and leaving each handler only the lift into its own modelled variant, states the rule once. Every response byte and every existing test stays unchanged, because the behaviour is unchanged.

## Evidence

The crate's own statement that this rendering is one rule, not three:
- `services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/state.rs:580-581` — "/// Why a `Put{Items,Users,Actions}` batch was not ingested. Each handler renders it as\n/// the modelled error of its own operation, which is the same triple for all three."
- `src/state.rs:10-16` — "it also holds the few rules the five handlers share — the registry lookups, the `properties` JSON rule, the server-generated event id and the whole ingestion pass of each kind of put ([`put_metadata_records`] for the three metadata puts, [`ingest_event_stream_records`] for the two event streams) — so the operation files agree on one implementation of each instead of carrying five copies that can drift apart."

Copy 1 — `src/ops/put_items.rs:188-215`:
```
        let records: Vec<(&str, Option<&str>)> = input
            .items
            .iter()
            .map(|item| (item.item_id.as_str(), item.properties.as_deref()))
            .collect();

        crate::state::put_metadata_records(
            &mut state.lock(),
            &input.dataset_arn,
            crate::state::MetadataKind::Items,
            "Item.properties",
            &records,
        )
        .map_err(|failure| match failure {
            crate::state::MetadataPutError::InUse => {
                PutItemsErrorModeled::ResourceInUseException(ResourceInUseException {
                    message: Some(format!(
                        "The dataset with the ARN {} is in use.",
                        input.dataset_arn
                    )),
                })
            }
            crate::state::MetadataPutError::InvalidInput(message) => {
                PutItemsErrorModeled::InvalidInputException(InvalidInputException {
                    message: Some(message),
                })
            }
        })?;
```

Copy 2 — `src/ops/put_users.rs:187-214`: the same block with `.users` / `user.user_id` / `MetadataKind::Users` / `"User.properties"` / `PutUsersErrorModeled`, including the identical `message: Some(format!("The dataset with the ARN {} is in use.", input.dataset_arn))` at `put_users.rs:203-207`.

Copy 3 — `src/ops/put_actions.rs:190-217`: the same block with `.actions` / `action.action_id` / `MetadataKind::Actions` / `"Action.properties"` / `PutActionsErrorModeled`, including the identical in-use sentence at `put_actions.rs:206-210`.

The same store-unavailable refusal is also inlined three times (`put_items.rs:182-186`, `put_users.rs:181-185`, `put_actions.rs:184-188`), while the two event-stream handlers state it once each through a helper — `src/ops/put_events.rs:255-260` `fn invalid_input(message: impl Into<String>) -> PutEventsError` and `src/ops/put_action_interactions.rs:251-256` — so the crate already has the one-line-lift pattern this would use.

Tests that cover the duplicated branches and must stay unchanged:
- `tests/all/ingestion.rs:745-781 an_in_use_dataset_refuses_every_metadata_put` — drives `/items`, `/users` and `/actions` against an in-use dataset and asserts `assert_refused(&case, &reply, 409, "ResourceInUseException")` (ingestion.rs:774) plus "a refused call must persist nothing" (ingestion.rs:775-779). It asserts no message text — a `grep` for `is in use` across `tests/` returns no match — which is why the three copies of the sentence can drift unnoticed.
- `tests/all/ingestion.rs:2142+ the refusals a metadata put states as the field-level refusal of its input member` and `tests/all/ingestion.rs:2297+ the_actions_put_refuses_a_dataset_of_another_type_by_naming_it_and_the_type_it_needs` cover the `InvalidInput` branch of all three copies.
- `tests/all/constraint_refusal_messages.rs:351-373 a_request_carrying_every_required_member_reaches_the_handler` pins the success path of all three.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/ops/put_items.rs` at lines 188-215, `src/ops/put_users.rs` at lines 187-214 and `src/ops/put_actions.rs` at lines 190-217: the same build-records / call `put_metadata_records` / `match MetadataPutError` pass appears three times, differing only in the list field, the `MetadataKind`, the member label and the error enum name.
2. Compare the three in-use arms (`put_items.rs:204-208`, `put_users.rs:203-207`, `put_actions.rs:206-210`): the sentence `"The dataset with the ARN {} is in use."` and the choice of `ResourceInUseException` are repeated verbatim in each.
3. Read `src/state.rs:580-581`, which states that the failure is "the same triple for all three", and `src/state.rs:10-16`, which states that a rule the handlers share lives in `state.rs` so the operation files do not carry copies that drift.
4. Grep the suite for the wording the three copies produce: `grep -rn 'is in use' services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/tests/` returns nothing, while `tests/all/ingestion.rs:774` asserts only the 409 status and the error code — so a drifted copy's message is caught by no test.
5. Contrast with the event-stream handlers, which state the same kind of lift once each: `src/ops/put_events.rs:255-260` and `src/ops/put_action_interactions.rs:251-256`.
