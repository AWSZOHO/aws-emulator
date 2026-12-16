Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: 2cbb68d55584e75c964ede10e8eb522ccafe0bce

# The tagging routes skip the namespace-existence lookup every dataset route applies, so a dataset ARN under a namespace the data lake does not hold answers the dataset sentence instead of the crate's single namespace not-found sentence

_Filed: 2026-12-16T05:44:03Z_
_Operation: TagResource | Class: error-response_

> _Note: this issue was identified against the code base at commit `2cbb68d55584e75c964ede10e8eb522ccafe0bce`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`resource_not_found_message` — the one sentence the three tagging operations refuse an unheld resource with — documents its own contract as: "The sentence is the one this service answers a read of THAT KIND of resource with, so a tag call and a read of the same resource report one not-found rather than two". For a DATASET ARN it breaks that contract whenever the namespace in the ARN is one the instance's data lake does not hold.

The five data-lake dataset routes (`CreateDataLakeDataset`, `GetDataLakeDataset`, `UpdateDataLakeDataset`, `DeleteDataLakeDataset`, `ListDataLakeDatasets`) all ask `store.namespace_refusal(instanceId, namespace)` BEFORE they look the dataset up, so a dataset addressed inside an absent namespace is answered `"Namespace <namespace> not exist"`. `TagResource` (and the same way `UntagResource` and `ListTagsForResource`) resolves the ARN straight to the dataset key through `resource_tags_mut` / `resource_tags`, which consult only `self.datasets`; finding nothing, the handler words the refusal with `resource_not_found_message`, which maps a dataset ARN unconditionally to `dataset_not_found_message(name, namespace)` = `"Dataset <name> not exist in namespace <namespace>"`.

So for one condition — a namespace this data lake has none of — the tag call and the read of the very same dataset report two different bodies, which is exactly what `namespace_refusal`'s own doc says must not happen ("A route that resolved only the resource INSIDE the namespace would answer about THAT resource for a namespace that does not exist, which is one data lake giving two bodies for one condition"). It is also the same omission a FIXED issue already removed from the three per-dataset routes (20261210T145703Z-supplychain-getdatalakedataset-error-response--r2); the tagging routes are the remaining callers that resolve only the resource inside the namespace.

The gateway instance step is not what is missing here: `arn_instance_refusal` is asked and passes, because the instance in the ARN does exist. What is missing is the next step the crate already has a single predicate for.

## Evidence

The contract the tagging refusal states for itself, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state.rs:1709-1719:
```
/// How a tagging operation refuses a `resourceArn` that is well formed for this service
/// but names a resource the store does not hold (`ResourceNotFoundException`, HTTP 404).
///
/// The sentence is the one this service answers a read of THAT KIND of resource with, so a
/// tag call and a read of the same resource report one not-found rather than two: an
/// instance ARN gets [`INSTANCE_NOT_FOUND_MESSAGE`], a namespace ARN
/// [`namespace_not_found_message`], a dataset ARN [`dataset_not_found_message`], a flow ARN
/// [`flow_not_found_message`].
```
and the mapping it performs, src/state.rs:1728-1740:
```
pub fn resource_not_found_message(arn: &str) -> String {
    match tagged_resource(arn) {
        Some(TaggedResource::Instance(_)) => INSTANCE_NOT_FOUND_MESSAGE.to_string(),
        Some(TaggedResource::Namespace((_, name))) => namespace_not_found_message(&name),
        Some(TaggedResource::Dataset((_, namespace, name))) => {
            dataset_not_found_message(&name, &namespace)
        }
```

The rule the crate states for every route addressed to a namespace, src/state.rs:1963-1983 (`namespace_refusal`):
```
    /// The ONE predicate for that condition, so every operation whose URI addresses a
    /// namespace — the namespace itself, a listing of its datasets, or one dataset inside it
    /// — asks the same question of the store and answers it with the same sentence
    /// ([`namespace_not_found_message`]). A route that resolved only the resource INSIDE the
    /// namespace would answer about THAT resource for a namespace that does not exist, which
    /// is one data lake giving two bodies for one condition.
    pub fn namespace_refusal(&self, instance_id: &str, name: &str) -> Option<String> {
        self.namespace(instance_id, name)
            .is_none()
            .then(|| namespace_not_found_message(name))
    }
```

A dataset ROUTE applying it, src/ops/get_data_lake_dataset.rs:216-230:
```
        // A dataset is addressed INSIDE a namespace of this instance's data lake, so the
        // namespace the URI names is resolved before the dataset is looked up inside it —
        // the one predicate every operation addressed to a namespace asks
        // ([`crate::state::DataLakeStore::namespace_refusal`]), carrying the crate's single
        // sentence for a namespace the data lake does not hold. ...
        if let Some(message) = store.namespace_refusal(&input.instance_id, &input.namespace) {
            return Err(GetDataLakeDatasetErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: Some(message),
```

The tagging route that skips it — no `namespace_refusal` / `store.namespace(...)` call anywhere in the handler, src/ops/tag_resource.rs:191-209:
```
        if let Some(refusal) = crate::service::instance_authorization::arn_instance_refusal(
            &store,
            input.resource_arn.as_str(),
        ) { ... }

        let not_found = crate::state::resource_not_found_message(input.resource_arn.as_str());
        let Some(tags) = store.resource_tags_mut(input.resource_arn.as_str()) else {
            return Err(TagResourceErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: Some(not_found),
                },
            )
            .into());
        };
```
with the resolution it uses reading only the dataset map, src/state.rs:2713-2728:
```
    pub fn resource_tags_mut(&mut self, arn: &str) -> Option<&mut BTreeMap<String, String>> {
        match tagged_resource(arn)? {
            ...
            TaggedResource::Dataset(key) => {
                self.datasets.get_mut(&key).map(|record| &mut record.tags)
            }
```
The two sibling tagging handlers do the same: src/ops/untag_resource.rs:204-212 and src/ops/list_tags_for_resource.rs:202-217 both go from `arn_instance_refusal` straight to `resource_tags(_mut)` + `resource_not_found_message`.

Test coverage: tests/all/resource_tagging.rs:750-794 (`an_arn_naming_no_stored_resource_is_a_not_found`) exercises the dataset row only inside a namespace the lake DOES hold — `("a dataset that was never created", format!("{}/namespaces/default/datasets/never_created", instance_arn(&instance_id)), "Dataset never_created not exist in namespace default".to_string())` — and the namespace row only for a namespace ARN, so nothing pins what a dataset ARN under an absent namespace answers. tests/all/data_lake_dataset_refusal_wording.rs:808-885 pins the one-sentence rule for the dataset ROUTES ("a call addressed to a namespace the instance's data lake does not hold is refused ... ONE sentence"), which is the rule the tagging routes break.

## Steps to Reproduce

1. POST /api/instance and poll GET /api/instance/{instanceId} until `state` is `Active`. Do not create the namespace `shipments`.
2. GET /api/datalake/instance/{instanceId}/namespaces/shipments/datasets/lines — 404 ResourceNotFoundException "Namespace shipments not exist" (the dataset route asks `namespace_refusal` first).
3. POST /api/tags/arn%3Aaws%3Ascn%3A{region}%3A{account}%3Ainstance%2F{instanceId}%2Fnamespaces%2Fshipments%2Fdatasets%2Flines with {"tags":{"team":"sim2real"}} — 404 ResourceNotFoundException "Dataset lines not exist in namespace shipments", a different body for the same condition the read named the namespace for.
4. GET and DELETE the same /api/tags/{resourceArn} (ListTagsForResource and UntagResource) — both answer the same "Dataset lines not exist in namespace shipments", so the tag call and the read of the same resource report two not-founds, which `resource_not_found_message`'s own doc says they must not.
