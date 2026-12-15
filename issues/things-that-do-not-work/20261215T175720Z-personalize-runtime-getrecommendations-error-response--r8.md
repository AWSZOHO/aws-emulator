Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Commit: b06cbcddff6206750eb2f9d0067bbbc3f4d966a5

# The personalization-input presence refusal (userId/itemId) is a bespoke sentence, not the one constraint clause this crate states for a handler-required absent member

_Filed: 2026-12-15T17:57:20Z_
_Operation: GetRecommendations | Class: error-response_

> _Note: this issue was identified against the code base at commit `b06cbcddff6206750eb2f9d0067bbbc3f4d966a5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states ONE dialect for "a member a HANDLER requires the request to carry and the request left out": `Denied::absent` -> `Denied::constraint`, i.e. `Value at '<member path>' failed to satisfy constraint: Member must not be null`, produced from one place so that "a member whose modelled constraint the boundary refuses and whose presence a handler requires comes back in ONE dialect either way" (src/state.rs:823-845).

The personalization-input gate is the remaining exception. `userId` / `itemId` are read through this crate's one presence rule, which reads an empty string as "the member not being supplied" (src/state.rs:1308-1324), and then `RequiredInput::missing_input` answers with the MEMBER the resolved resource requires and the request did not supply — exactly the class `Denied::absent` words. All three handlers nevertheless answer it with free text that carries no clause at all:

* `GetRecommendations`: `"{member} is required to get recommendations from {description}."` (src/ops/get_recommendations.rs:300-305)
* `GetPersonalizedRanking`: `"{member} is required: it is the user the campaign provides a personalized ranking for."` (src/ops/get_personalized_ranking.rs:267-275)
* `GetActionRecommendations`: `"{member} is required to get action recommendations from campaign {arn} ({recipe})."` (src/ops/get_action_recommendations.rs:258-264)

The same handler file that diverges also uses the clause for the same class two hundred lines later: the three `Promotion` members (none of them `@required` either) go through `Denied::absent` and name `promotions.1.member.<member>` (src/ops/get_recommendations.rs:622-627). One crate, one class of requirement, two dialects.

The sharpest case is `GetPersonalizedRanking$userId`, which the model DOES mark `@required`: omitting it earns the boundary's clause, while sending it empty — admitted, because its `@length` starts at 0 — reaches the handler and earns the bespoke sentence. That is precisely the drift `Denied::absent`'s doc says cannot happen for a member "whose modelled constraint the boundary refuses and whose presence a handler requires".

Nothing in the crate states a reason for the exception. `Denied::constraint`'s own doc already covers a requirement the model does not express ("for a documented rule no constraint class expresses, this service's own sentence for that rule" goes in the requirement half of the clause), which is how every other handler-checked requirement of this crate — `numResults` past its documented maximum, the `metadataColumns` map key, the 10-column cap, the metadata-not-enabled rule, the column-not-in-dataset rule, and the three absent promotion members — is now stated.

## Evidence

The rule, with its own statement that one member cannot come back two ways — `services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/state.rs:823-845`:
```
    /// The refusal for a member a HANDLER requires the request to carry and the request
    /// left out.
    ///
    /// Being present is one more requirement this plane measures a request member against,
    /// so it is the same statement about the same member as every other handler-checked
    /// requirement and goes through the same clause ([`Denied::constraint`]): the member
    /// path, and the requirement half the framework words for an absent member — the very
    /// sentence the BOUNDARY answers for a member the model marks `@required`. So a member
    /// whose modelled constraint the boundary refuses and whose presence a handler requires
    /// comes back in ONE dialect either way.
    pub fn absent(member_path: &str) -> Self {
        Self::constraint(
            member_path,
            &::service_common::validation_message::requirement(
                ViolationKind::MissingRequiredMember,
            ),
        )
    }
```

That the gate refuses a member read as NOT SUPPLIED — `src/state.rs:1308-1324`:
```
/// A request member that is present and not empty, as a `&str`.
///
/// `userId` and `itemId` are bounded only by a `@length` that starts at 0, so the
/// boundary validator accepts an empty string for either; an empty string identifies no
/// user and no item, so every handler reads it as the member not being supplied.
```
and `src/state.rs:287-303` (`missing_input`): "The request member a resource that needs `self` requires and the request did NOT supply ... it reads an empty string as the member not being supplied".

The side that diverges — `src/ops/get_recommendations.rs:298-305`:
```
        let user_id = registry::present(input.user_id.as_deref()).unwrap_or_default();
        let item_id = registry::present(input.item_id.as_deref()).unwrap_or_default();
        if let Some(member) = resolved.required_input.missing_input(user_id, item_id) {
            return Err(invalid(format!(
                "{member} is required to get recommendations from {}.",
                resolved.description
            )));
        }
```
(`invalid` is the plain-message channel, `src/ops/get_recommendations.rs:709-716`.)

The SAME file using the clause for the same class — `src/ops/get_recommendations.rs:622-627`:
```
/// The refusal for a member of the request's promotion the request left out: the one
/// constraint clause this service states for a requirement a handler measured a request
/// member against ([`Denied::absent`]), naming that member by the path above.
fn absent_promotion_member(member: &str) -> GetRecommendationsError {
    deny(Denied::absent(&promotion_member_path(member)))
}
```

The two sibling copies — `src/ops/get_personalized_ranking.rs:267-275`:
```
        if let Some(member) = RecipeType::PersonalizedRanking
            .required_input()
            .missing_input(user_id, "")
        {
            return Err(invalid(format!(
                "{member} is required: it is the user the campaign provides a personalized \
                 ranking for."
            )));
        }
```
and `src/ops/get_action_recommendations.rs:258-264`:
```
        if let Some(member) = campaign.required_input().missing_input(user_id, "") {
            return Err(invalid(format!(
                "{member} is required to get action recommendations from campaign {} ({}).",
                campaign.arn,
                campaign.recipe_type.as_str()
            )));
        }
```

TWO dialects for ONE member on ONE operation: `GetPersonalizedRankingRequest$userId` is `required: true` with `length {min 0, max 256}` (`smithy_query(query="shape", shape="GetPersonalizedRankingRequest")`), so the boundary refuses its ABSENCE in the clause while the handler refuses the EMPTY string in free text. The crate's own test table records exactly that split — `tests/all/empty_string_member_constraints.rs:399-408`:
```
        LengthOnlyMember {
            case: "GetPersonalizedRanking userId",
            route: PERSONALIZE_RANKING,
            member: "userId",
            base: json!({ "campaignArn": CAMPAIGN_RANKING, "inputList": ["item-1"] }),
            expected: "userId is required: it is the user the campaign provides a personalized \
                       ranking for."
                .to_string(),
            required: true,
        },
```
asserted at `tests/all/empty_string_member_constraints.rs:475-479` (`assert_eq!(refusal.message, row.expected, ...)`), and the `required` flag's own doc at `:382-384` notes only that "leaving it out is the boundary's refusal rather than the handler's" — it states no reason for the two refusals being worded in two dialects.

The rule-owning suite, which claims the dialect for the whole service but covers the promotion members only — `tests/all/absent_member_constraint_clause.rs:3-12` and `:21-25`:
```
//! How this service states a member a HANDLER requires the request to carry and the
//! request left out.
//!
//! Being present is one more requirement this service measures a request member against,
//! so it is stated the way every other handler-checked requirement of this crate is stated
//! (`constraint_clause_value_withholding.rs` owns that dialect): the one constraint clause
//! `Value at '<member path>' failed to satisfy constraint: <requirement>`, with the
//! requirement the framework words for an absent member ...
//! The members under test are the three a `Promotion` has to carry for a promoted subset to
//! be defined at all (`Promotion$name`, `Promotion$percentPromotedItems`,
//! `Promotion$filterArn` ...
```

Test coverage of the bespoke sentences (all of which would change to the clause): `tests/all/required_personalization_input.rs:269-273` asserts only the opening
```
    let opening = format!("{member} is required");
    assert!(
        refusal.message.starts_with(&opening),
```
with the suite's stated reason at `:6-11` being merely "is refused with `InvalidInputException` (HTTP 400) naming the member" — which the constraint clause also does. The exact strings are additionally pinned at `tests/all/empty_string_member_constraints.rs:404-406,414-417,426-429,437-440,448-450`, `tests/all/optional_input_refusal_order.rs:189,231,243,264` and `tests/all/request_only_refusal_order.rs:281,442`.

## Steps to Reproduce

1. Read `src/state.rs:823-845` and `tests/all/absent_member_constraint_clause.rs:3-12`: a member a HANDLER requires and the request left out is refused through `Denied::absent` — `Value at '<member path>' failed to satisfy constraint: Member must not be null` — and "a member whose modelled constraint the boundary refuses and whose presence a handler requires comes back in ONE dialect either way".
2. Read `src/state.rs:1308-1324` and `src/state.rs:287-303`: an empty `userId`/`itemId` is read as the member NOT being supplied, and `missing_input` answers with that member — the same class.
3. Register an ACTIVE `USER_PERSONALIZATION` campaign through `registry::register_campaign`.
4. POST `/recommendations` with `{"campaignArn": "<that campaign>"}` (no `userId`). Observe HTTP 400 `InvalidInputException` with `userId is required to get recommendations from campaign <arn> (USER_PERSONALIZATION).` — no `Value at 'userId' failed to satisfy constraint:` clause (src/ops/get_recommendations.rs:300-305).
5. POST `/recommendations` with that campaign, a `userId`, and `"promotions": [{"percentPromotedItems": 50, "filterArn": "<an ACTIVE filter>"}]` (promotion `name` omitted). The SAME handler answers `Value at 'promotions.1.member.name' failed to satisfy constraint: Member must not be null` (src/ops/get_recommendations.rs:622-627) — one crate, one class of requirement, two dialects.
6. Register an ACTIVE `PERSONALIZED_RANKING` campaign. POST `/personalize-ranking` with `{"campaignArn": "<it>", "inputList": ["item-1"]}` and NO `userId`: the boundary answers the clause for the `@required` member. POST the same body with `"userId": ""`: the handler answers `userId is required: it is the user the campaign provides a personalized ranking for.` — the same member, two dialects on one operation (src/ops/get_personalized_ranking.rs:267-275, pinned at tests/all/empty_string_member_constraints.rs:399-408).
7. Repeat step 4 against `/action-recommendations` on a `PERSONALIZED_ACTIONS` campaign with no `userId` for the third copy (src/ops/get_action_recommendations.rs:258-264).
