Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: 51071c5486b60f52a18b3e809d6bc841174187d8

# The clientToken replay comparison weighs sourceViews as an ORDERED list although the crate states that field is a SET and that "the set is ... what a replay's parameters are compared as", so a retry that reorders the same sources is refused 409

_Filed: 2026-12-21T23:18:12Z_
_Operation: CreateBillingView | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `51071c5486b60f52a18b3e809d6bc841174187d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateBillingView` decides whether a request carrying an already-spent `clientToken` is a RETRY (answer the first view's ARN) or a REUSE (refuse 409 `ConflictException`) by comparing the recorded request against the new one in `BillingViewCreation::was_made_by`. Four of the five compared members are compared exactly as the crate's own collecting rules normalise them — the tag set through a `BTreeMap`, so arrival order is erased; the source list through `crate::state::add_source_views`, so a source named twice is one entry. The fifth comparison, the source list itself, is a plain `Vec == Vec`: it is ORDER-sensitive.

`add_source_views` appends in arrival order, so two requests naming the same SET of source views in a different order produce two differently-ordered vectors. A retry of `CreateBillingView` under the same `clientToken` that lists `[A, B]` where the first call listed `[B, A]` therefore fails `was_made_by` and is answered HTTP 409 `ConflictException` "The clientToken in the request was already used to create a different billing view." — although the handler's own comment states that it collects the list into a set precisely so that "the set is also what a replay's parameters are compared as", and the stored field is documented as "The source views the request named, as the SET the create stores".

The crate treats this field as a set everywhere else: `add_source_views` erases duplicates ("one view is associated with another once however many times a request names it"), `remove_source_views` is a set difference, and `AssociateSourceViews` re-associating a held source changes nothing. Only the replay comparison treats it as a sequence, so the one place the crate calls the field a set in the very sentence about this comparison is the place that does not compare it as one.

This is NOT a request to drop the parameter comparison that issue 20261202T074002Z-billing-createbillingview-wrong-behavior--r2 introduced: a token reused for genuinely different parameters must still be refused. What is wrong is that the member the crate normalises into a set before the comparison is then compared as an ordered vector, so two spellings the crate itself calls one set are treated as two requests.

## Evidence

The handler collects the list as a set and states that the set is what a replay is compared as — services/service-com-amazonaws-billing-awsbilling/src/ops/create_billing_view.rs:330-340:
```
        // A view's source list is the SET of views it draws from, so the
        // request's list is collected through the one rule every writer of that
        // field shares (`crate::state::add_source_views`): a source named twice
        // is one association, exactly as it is for the association that adds a
        // source later. Otherwise the stored record would hold the same ARN
        // twice and every read derived from it — `sourceViewCount`, the paged
        // source listing, the per-view source bound — would report one
        // association as two. Collected here, before the token is consulted, so
        // the set is also what a replay's parameters are compared as.
        let mut source_views: Vec<String> = Vec::with_capacity(input.source_views.len());
        crate::state::add_source_views(&mut source_views, input.source_views);
```

The comparison that "the set" is supposedly made by — services/service-com-amazonaws-billing-awsbilling/src/state/view_creations.rs:51-52 and 73-93:
```
    /// The source views the request named, as the SET the create stores.
    pub source_views: Vec<String>,
```
```
    pub fn was_made_by(
        &self,
        name: &str,
        description: Option<&str>,
        source_views: &[String],
        data_filter_expression: Option<&Expression>,
        tags: &BTreeMap<String, Option<String>>,
    ) -> bool {
        self.name == name
            && self.description.as_deref() == description
            && self.source_views == source_views
            && &self.tags == tags
```
`self.source_views == source_views` is `Vec<String>` equality — element-by-element in index order — while the sibling member on the next line (`&self.tags == tags`) is a `BTreeMap` comparison, which is exactly why "a `resourceTags` list in another arrival order ... asks for the same view and is the same request" (same file, lines 63-68).

The collector that fixes the arrival order into the stored vector — services/service-com-amazonaws-billing-awsbilling/src/state.rs:2382-2399:
```
/// A view's source list is the SET of billing views it draws its data from:
/// `BillingViewElement$sourceViewCount` is "the number of source views
/// associated with this billing view", and one view is associated with another
/// once however many times a request names it.
...
pub fn add_source_views(held: &mut Vec<String>, requested: impl IntoIterator<Item = String>) {
    for source in requested {
        if !held.contains(&source) {
            held.push(source);
        }
    }
}
```

What the refusal is — services/service-com-amazonaws-billing-awsbilling/src/ops/create_billing_view.rs:358-370 and 214-215:
```
        if let Some(made) = client_token
            .as_deref()
            .and_then(|token| state.billing_view_creation_of_token(token))
        {
            if !made.was_made_by(
                &input.name,
                input.description.as_deref(),
                &source_views,
                input.data_filter_expression.as_ref(),
                &tags,
            ) {
                return Err(client_token_made_another_view(&made.arn));
            }
```
```
const CLIENT_TOKEN_REUSED_MESSAGE: &str =
    "The clientToken in the request was already used to create a different billing view.";
```

The modelled contract the refusal contradicts — `smithy_query(query="doc", shape="CreateBillingViewRequest", member="clientToken")`: "A unique, case-sensitive identifier you specify to ensure idempotency of the request. Idempotency ensures that an API request completes no more than one time. If the original request completes successfully, any subsequent retries complete successfully without performing any further actions with an idempotent request."

Test coverage: the replay suite enumerates the equivalences the crate claims and does NOT include a reordered `sourceViews` list, so nothing pins the current answer — services/service-com-amazonaws-billing-awsbilling/tests/all/client_token_parameter_match.rs:257-283:
```
/// Every request that asks for the very same view as `base` does, in a form the
/// service's own collecting rules make identical: the same body, its tags in
/// another arrival order, a source view named twice.
fn equivalent_requests(base: &Value) -> Vec<(String, Value)> {
    let mut cases: Vec<(String, Value)> = vec![("the identical body".to_string(), base.clone())];

    let mut repeated = sources_of(base);
    repeated.push(repeated[0].clone());
    cases.push((
        "the first source view named twice".to_string(),
        with_member(base, "sourceViews", Some(Value::Array(repeated))),
    ));

    if let Some(tags) = base["resourceTags"]
        .as_array()
        .filter(|tags| tags.len() > 1)
    {
        let mut reordered = tags.clone();
        reordered.reverse();
        cases.push((
            "the tags in another arrival order".to_string(),
            with_member(base, "resourceTags", Some(Value::Array(reordered))),
        ));
    }
```

## Steps to Reproduce

1. Boot the emulator with this service mounted and a caller that is the organization management account (the harness in tests/all/client_token_parameter_match.rs), and point an awsJson1_0 `billing` client at it.
2. Pick two billing-view ARNs this account has, A and B (e.g. the PRIMARY view ARN and a source view created by the harness).
3. POST / with `X-Amz-Target: AWSBilling.CreateBillingView` and body {"name":"set-order","sourceViews":[A, B],"clientToken":"tok-order"} — observe HTTP 200 and note the returned `arn`.
4. Retry the SAME logical request under the same token with the two sources swapped: {"name":"set-order","sourceViews":[B, A],"clientToken":"tok-order"}.
5. Observe HTTP 409 ConflictException "The clientToken in the request was already used to create a different billing view." — although both requests name the same SET of sources, which create_billing_view.rs:337-338 says is "what a replay's parameters are compared as" and view_creations.rs:51 calls "the SET the create stores".
6. Contrast with the two equivalences the crate does erase for the same comparison: {"name":"set-order","sourceViews":[A, B, A],"clientToken":"tok-order"} (a source named twice) and the same body with `resourceTags` reversed both answer HTTP 200 with the first view's ARN.
