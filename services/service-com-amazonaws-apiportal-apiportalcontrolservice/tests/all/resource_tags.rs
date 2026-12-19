// SPDX-License-Identifier: CC0-1.0

//! `ListTagsForResource` end to end over HTTP, against the tags a create persisted.
//!
//! The rule under test: the operation reports the tag set persisted on the resource its
//! `resourceArn` names — read from that resource's own record, so the answer is exactly
//! what the create or the tag write stored and what `GetProduct` reports — and refuses
//! an ARN this store holds no record of with the `ResourceNotFoundException` the model
//! declares, resolving that ARN exactly as `TagResource` resolves it.
//!
//! The tables span the class rather than one request: the tag sets differ in count
//! (none, one, several, both published `Tags` bounds), in key and value length (both
//! published `TagKey` / `TagValue` bounds) and in value emptiness; the refusals differ
//! in which part of the ARN names nothing — the service namespace, the account, the
//! resource type, the product id and the page id; and a page's own tag set is read
//! beside its product's, because both are resources the tagging surface addresses.

use serde_json::{json, Value};

use crate::product_harness::{string_of_length, Emulator, ACCOUNT_ID, REGION};

/// `Tags`' modelled `@length`, from `smithy_query(query="shape", shape="Tags")`.
const TAGS_MIN: usize = 1;
const TAGS_MAX: usize = 50;

/// `TagKey`'s modelled `@length`, from the same shape's `key` member.
const TAG_KEY_MAX: usize = 128;

/// `TagValue`'s modelled `@length`, from the same shape's `value` member.
const TAG_VALUE_MAX: usize = 256;

/// One create whose tags a later `ListTagsForResource` must report unchanged.
struct TagCase {
    case: &'static str,
    /// The `tags` member of the `CreateProduct` request, or `Value::Null` for a create
    /// that supplies none.
    tags: Value,
    /// What `ListTagsForResource` must report: the same map, or `Value::Null` for a
    /// resource carrying no tags, since `Tags` is `@length(min: 1)` and so admits no
    /// empty map.
    expected: Value,
}

/// A map of `count` distinct tags, for a row that sits on a published `Tags` bound.
fn tag_map(count: usize) -> Value {
    let mut map = serde_json::Map::new();
    for index in 0..count {
        map.insert(format!("key{index}"), Value::String(format!("value{index}")));
    }
    Value::Object(map)
}

/// A map of exactly one tag, for a row whose key or value sits on a published bound.
fn one_tag(key: &str, value: &str) -> Value {
    let mut map = serde_json::Map::new();
    map.insert(key.to_string(), Value::String(value.to_string()));
    Value::Object(map)
}

fn tag_cases() -> Vec<TagCase> {
    let longest_key = string_of_length(TAG_KEY_MAX);
    let longest_value = string_of_length(TAG_VALUE_MAX);
    vec![
        TagCase {
            case: "a create that supplies no tags",
            tags: Value::Null,
            expected: Value::Null,
        },
        TagCase {
            case: "the fewest tags the Tags bound admits",
            tags: tag_map(TAGS_MIN),
            expected: tag_map(TAGS_MIN),
        },
        TagCase {
            case: "several tags",
            tags: json!({"team": "payments", "tier": "gold", "env": "staging"}),
            expected: json!({"team": "payments", "tier": "gold", "env": "staging"}),
        },
        TagCase {
            case: "a tag whose value is empty, which TagValue's @length(min: 0) admits",
            tags: one_tag("owner", ""),
            expected: one_tag("owner", ""),
        },
        TagCase {
            case: "the longest key and value the TagKey and TagValue bounds admit",
            tags: one_tag(&longest_key, &longest_value),
            expected: one_tag(&longest_key, &longest_value),
        },
        TagCase {
            case: "the most tags the Tags bound admits",
            tags: tag_map(TAGS_MAX),
            expected: tag_map(TAGS_MAX),
        },
    ]
}

/// Create one product per row, then read every row's tags back by ARN.
#[tokio::test]
async fn list_tags_for_resource_reports_the_tags_the_create_persisted() {
    let emulator = Emulator::new();
    let cases = tag_cases();
    let mut created: Vec<(&'static str, String, Value)> = Vec::new();

    for case in &cases {
        let mut request = json!({"displayName": case.case});
        if !case.tags.is_null() {
            request["tags"] = case.tags.clone();
        }
        let create = emulator.create_product(&request).await;
        assert_eq!(
            create.status, 201,
            "case {:?}: CreateProduct must succeed, got {} {:?}",
            case.case, create.status, create.body
        );
        let arn = create.string("productArn").to_string();
        created.push((case.case, arn, case.expected.clone()));
    }

    // Read them back only once every product exists, so a row that reported another
    // row's tags — or the tags of whichever product was created last — fails here.
    for (case, arn, expected) in &created {
        let answer = emulator.list_tags_for_resource(arn).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: ListTagsForResource must answer 200, got {} {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.body["tags"], *expected,
            "case {case:?}: ListTagsForResource must report the stored tags, got {:?}",
            answer.body["tags"]
        );

        // A read changes nothing a later caller sees: the same call answers the same
        // tags, and `GetProduct` still reports them too.
        let again = emulator.list_tags_for_resource(arn).await;
        assert_eq!(
            again.body["tags"], *expected,
            "case {case:?}: a second ListTagsForResource must report the same tags, got {:?}",
            again.body["tags"]
        );
        let product_id = product_id_of(arn);
        let read = emulator.get_product(product_id).await;
        assert_eq!(
            read.body["tags"], *expected,
            "case {case:?}: GetProduct must report the same tag set, got {:?}",
            read.body["tags"]
        );
    }
}

/// An ARN the request may carry, the refusal it earns, and the whole message that
/// refusal states — written out here rather than imported, so an assertion cannot agree
/// with a constant that is wrong.
struct RefusalCase {
    case: &'static str,
    /// Built from the ARN of a product that EXISTS, so each row differs from a
    /// resolvable ARN in exactly the part named.
    resource_arn: fn(&str) -> String,
    message: fn(&str) -> String,
}

/// The sentence this service states for an ARN that names no resource kind it holds.
const RESOURCE_NOT_FOUND: &str = "Resource not found";

/// The sentence it states for a page of a product it holds no such page of.
const PRODUCT_PAGE_NOT_FOUND: &str = "ProductPage not found";

/// The sentence it states for a product it does not hold — fixed text, in the same form
/// as the two above.
const PRODUCT_NOT_FOUND: &str = "Product not found";

/// The `productId` a product ARN ends in.
fn product_id_of(arn: &str) -> &str {
    arn.rsplit('/')
        .next()
        .expect("a productArn ends in /<productId>")
}

fn refusal_cases() -> Vec<RefusalCase> {
    vec![
        RefusalCase {
            case: "an ARN of another service entirely",
            resource_arn: |_| "arn:aws:s3:::an-example-bucket-name".to_string(),
            message: |_| RESOURCE_NOT_FOUND.to_string(),
        },
        RefusalCase {
            case: "an ARN of another service in this account and region",
            resource_arn: |_| {
                format!("arn:aws:apigateway:{REGION}:{ACCOUNT_ID}:/restapis/abcdefghij")
            },
            message: |_| RESOURCE_NOT_FOUND.to_string(),
        },
        RefusalCase {
            case: "an API Portal ARN naming a product id the store does not hold",
            resource_arn: |_| {
                format!("arn:aws:apiportal:{REGION}:{ACCOUNT_ID}:products/zzzzzzzzzz")
            },
            // A product ARN names the product resource as missing, in the same fixed
            // sentence every product read of this service states.
            message: |_| PRODUCT_NOT_FOUND.to_string(),
        },
        RefusalCase {
            case: "the ARN of an existing product under another account",
            resource_arn: |arn| arn.replace(ACCOUNT_ID, "123456789012"),
            message: |_| RESOURCE_NOT_FOUND.to_string(),
        },
        RefusalCase {
            case: "an API Portal ARN naming a resource type the store holds none of",
            resource_arn: |_| format!("arn:aws:apiportal:{REGION}:{ACCOUNT_ID}:portals/abcdefghij"),
            message: |_| RESOURCE_NOT_FOUND.to_string(),
        },
        RefusalCase {
            case: "a page ARN under an existing product that holds no such page",
            resource_arn: |arn| format!("{arn}/productpages/pg00000099"),
            message: |_| PRODUCT_PAGE_NOT_FOUND.to_string(),
        },
        RefusalCase {
            case: "a page ARN under a product the store does not hold",
            resource_arn: |_| {
                format!(
                    "arn:aws:apiportal:{REGION}:{ACCOUNT_ID}:products/zzzzzzzzzz/productpages/pg00000099"
                )
            },
            message: |_| PRODUCT_PAGE_NOT_FOUND.to_string(),
        },
    ]
}

#[tokio::test]
async fn list_tags_for_resource_refuses_an_arn_that_names_no_resource() {
    let emulator = Emulator::new();
    let create = emulator
        .create_product(&json!({"displayName": "tagged", "tags": {"team": "payments"}}))
        .await;
    assert_eq!(
        create.status, 201,
        "CreateProduct must succeed, got {} {:?}",
        create.status, create.body
    );
    let existing_arn = create.string("productArn").to_string();

    // The product's own ARN resolves, so every row below differs from a resolvable ARN
    // in exactly the part its case names.
    let resolvable = emulator.list_tags_for_resource(&existing_arn).await;
    assert_eq!(
        resolvable.status, 200,
        "the product's own ARN must resolve, got {} {:?}",
        resolvable.status, resolvable.body
    );

    for case in refusal_cases() {
        let resource_arn = (case.resource_arn)(&existing_arn);
        let answer = emulator.list_tags_for_resource(&resource_arn).await;
        assert_eq!(
            (answer.status, answer.error_code(), answer.message()),
            (
                404,
                "ResourceNotFoundException",
                (case.message)(&resource_arn).as_str()
            ),
            "case {:?}: {resource_arn} must be refused as a resource this store holds no \
             record of, got {} {:?}",
            case.case,
            answer.status,
            answer.body
        );
    }
}

/// A page carries its own tag set, so a tag written on a page is reported for the page
/// and not for the product that owns it.
#[tokio::test]
async fn list_tags_for_resource_reports_a_pages_own_tags() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("page owner").await;
    let (_page_id, page_arn) = emulator.page_with_title(&product_id, "Overview").await;

    let untagged = emulator.list_tags_for_resource(&page_arn).await;
    assert_eq!(
        (untagged.status, &untagged.body["tags"]),
        (200, &Value::Null),
        "a page created with no tags must report none, got {} {:?}",
        untagged.status,
        untagged.body
    );

    let tagged = emulator
        .tag_resource(&page_arn, &json!({"tier": "gold", "team": "docs"}))
        .await;
    assert_eq!(
        tagged.status, 204,
        "TagResource on the page must succeed, got {} {:?}",
        tagged.status, tagged.body
    );

    let page_tags = emulator.list_tags_for_resource(&page_arn).await;
    assert_eq!(
        page_tags.body["tags"],
        json!({"tier": "gold", "team": "docs"}),
        "the page must report the tags written on it, got {:?}",
        page_tags.body
    );

    // The product that owns the page carries its own tag set, untouched by that write.
    let product_arn = format!(
        "arn:aws:apiportal:{REGION}:{ACCOUNT_ID}:products/{product_id}"
    );
    let product_tags = emulator.list_tags_for_resource(&product_arn).await;
    assert_eq!(
        (product_tags.status, &product_tags.body["tags"]),
        (200, &Value::Null),
        "the owning product must report its own tags, got {} {:?}",
        product_tags.status,
        product_tags.body
    );
}

/// A deleted product's ARN names no resource any more, so its tags are gone with it.
#[tokio::test]
async fn list_tags_for_resource_stops_reporting_a_deleted_product() {
    let emulator = Emulator::new();
    let create = emulator
        .create_product(&json!({"displayName": "short-lived", "tags": {"tier": "gold"}}))
        .await;
    let product_id = create.string("productId").to_string();
    let arn = create.string("productArn").to_string();

    let before = emulator.list_tags_for_resource(&arn).await;
    assert_eq!(
        before.body["tags"],
        json!({"tier": "gold"}),
        "before the delete the tags must be reported, got {:?}",
        before.body
    );

    let deleted = emulator.delete_product(&product_id).await;
    assert_eq!(
        deleted.status, 204,
        "DeleteProduct must succeed, got {} {:?}",
        deleted.status, deleted.body
    );

    let after = emulator.list_tags_for_resource(&arn).await;
    assert_eq!(
        after.status, 404,
        "a deleted product's ARN must answer 404, got {} {:?}",
        after.status, after.body
    );
    assert_eq!(
        after.error_code(),
        "ResourceNotFoundException",
        "a deleted product's ARN must answer the modelled error, got {:?}",
        after.body
    );
}
