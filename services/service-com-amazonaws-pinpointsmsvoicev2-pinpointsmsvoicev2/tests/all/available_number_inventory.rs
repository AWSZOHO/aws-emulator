// SPDX-License-Identifier: CC0-1.0

//! The numbers available to request, end to end over the wire.
//!
//! Every request goes through [`MultiServiceRouter::dispatch`] as `awsJson1_0` — `POST /`
//! with `X-Amz-Target: PinpointSMSVoiceV2.<Op>` — so these tests exercise routing,
//! deserialization, constraint validation, the handler and serialization, exactly as a real
//! SDK client would reach them.
//!
//! The rules under test:
//!
//! * a `NumberPreference` selects the numbers whose DIGITS match the pattern it names, in
//!   the way its `PreferenceType` names (`StartsWith`, `EndsWith`, `Contains`,
//!   `ExactMatch`), and a filter value is the same pattern written with or without its
//!   leading `+`;
//! * `ListAvailablePhoneNumbers` reports only numbers that are really available — of the
//!   country, number type and capabilities it searches, and not already leased — and a
//!   search that matches none of them answers an empty list rather than an error;
//! * `RequestPhoneNumber` leases a number the same search reports, so the number it hands
//!   back matches the preference, leaves the inventory, and comes back to it when released;
//!   a preference no available number matches leases nothing.
//!
//! Its harness is this suite's own: the sibling suites' helpers are private to their
//! modules, and a test target shares nothing it does not export.

use std::sync::Arc;

use service_com_amazonaws_pinpointsmsvoicev2_pinpointsmsvoicev2 as sms_voice;
use sms_voice::ops::types::PREFERENCE_TYPE_VALUES;
use sms_voice::state::{
    INVENTORY_ISO_COUNTRY_CODE, INVENTORY_NUMBER_CAPABILITIES, INVENTORY_NUMBER_TYPE,
};
use smithy_server_runtime::MultiServiceRouter;

/// The region these tests sign for, so the ARNs under assertion are not the default one.
const REGION: &str = "us-west-2";

/// One emulator: the shared engine plus a router with only this service mounted.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These tests assert behaviour, not signatures; the emulator verifies signatures
        // itself and a service never checks them.
        router.set_request_authentication(false);
        router.register_service(sms_voice::EmulatedService::new(engine));
        Self { router }
    }

    /// Call one operation and answer `(http status, parsed JSON body)`.
    async fn call(&self, operation: &str, body: serde_json::Value) -> (u16, serde_json::Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("PinpointSMSVoiceV2.{operation}"))
            // The SigV4 credential scope is what routes the request to this service and
            // what names the region its ARNs carry.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sms-voice/aws4_request, \
                     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(serde_json::Value::Null)
        };
        (status, parsed)
    }

    /// Call one operation and require HTTP 200, reporting the body when it is not.
    async fn ok(&self, operation: &str, body: serde_json::Value) -> serde_json::Value {
        let (status, parsed) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {parsed}"
        );
        parsed
    }

    /// Search the inventory with the request body `body`, requiring it to be answered.
    async fn search(&self, body: serde_json::Value) -> Vec<String> {
        let reported = self.ok("ListAvailablePhoneNumbers", body).await;
        available_numbers(&reported)
    }
}

/// A search of the whole searchable inventory: the country, number type and capabilities
/// every number in it carries.
fn search_request() -> serde_json::Value {
    serde_json::json!({
        "IsoCountryCode": INVENTORY_ISO_COUNTRY_CODE,
        "NumberType": INVENTORY_NUMBER_TYPE,
        "NumberCapabilities": ["SMS"],
    })
}

/// One `NumberPreference` as a request carries it.
fn preference(preference_type: &str, filters: &[&str]) -> serde_json::Value {
    serde_json::json!([{ "PreferenceType": [preference_type], "Filter": filters }])
}

/// The `AvailablePhoneNumbers` of a search, in the order it reports them.
fn available_numbers(body: &serde_json::Value) -> Vec<String> {
    body.get("AvailablePhoneNumbers")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("expected an AvailablePhoneNumbers list in {body}"))
        .iter()
        .map(|number| {
            number
                .as_str()
                .unwrap_or_else(|| panic!("expected an E.164 number in {body}"))
                .to_string()
        })
        .collect()
}

/// One string member of a response body.
fn member(body: &serde_json::Value, name: &str) -> String {
    body.get(name)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("expected a string member {name} in {body}"))
        .to_string()
}

/// The wire error code of a failed call (`__type`, with any namespace prefix dropped).
fn error_code(body: &serde_json::Value) -> String {
    let raw = body
        .get("__type")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("<no __type>");
    raw.rsplit('#').next().unwrap_or(raw).to_string()
}

/// The digits of a number or of a filter value: both may be written with a leading `+`.
fn digits(value: &str) -> &str {
    value.strip_prefix('+').unwrap_or(value)
}

/// Whether `number` is one the preference `(preference_type, filter)` selects, stated here
/// as the model documents each `PreferenceType` rather than read back from the service.
fn selected_by(preference_type: &str, filter: &str, number: &str) -> bool {
    let (number, filter) = (digits(number), digits(filter));
    match preference_type {
        "StartsWith" => number.starts_with(filter),
        "EndsWith" => number.ends_with(filter),
        "Contains" => number.contains(filter),
        "ExactMatch" => number == filter,
        other => panic!("case {other:?}: not a PreferenceType the model declares"),
    }
}

/// Each `PreferenceType` reports exactly the available numbers whose digits its filter
/// value describes, whether or not the filter is written with its leading `+`.
#[tokio::test]
async fn a_preference_reports_only_the_numbers_its_pattern_describes() {
    let emulator = Emulator::new();
    let whole_inventory = emulator.search(search_request()).await;
    assert!(
        !whole_inventory.is_empty(),
        "case \"the whole inventory\": expected numbers available to request, got none"
    );

    // (case, preference type, filter value, any number expected to match?)
    let cases: &[(&str, &str, &str, bool)] = &[
        ("an area code the inventory holds", "StartsWith", "+1512", true),
        ("the same area code without the plus", "StartsWith", "1512", true),
        ("an area code the inventory does not hold", "StartsWith", "+1999", false),
        ("a line number every area code holds", "EndsWith", "0100", true),
        ("a line number outside the reserved block", "EndsWith", "9999", false),
        ("a sequence inside the number", "Contains", "5550", true),
        ("a sequence no number carries", "Contains", "4321", false),
        ("one number of the inventory", "ExactMatch", "+12025550100", true),
        ("a number outside the inventory", "ExactMatch", "+19995550123", false),
    ];
    for (case, preference_type, filter, expected_any) in cases {
        let mut body = search_request();
        body["NumberPreference"] = preference(preference_type, &[filter]);
        let reported = emulator.search(body).await;
        assert_eq!(
            !reported.is_empty(),
            *expected_any,
            "case {case:?}: expected {preference_type} {filter:?} to match any number = \
             {expected_any}, got {reported:?}"
        );
        for number in &reported {
            assert!(
                selected_by(preference_type, filter, number),
                "case {case:?}: {number:?} does not match {preference_type} {filter:?}"
            );
            assert!(
                !number.is_empty() && digits(number).chars().all(|digit| digit.is_ascii_digit()),
                "case {case:?}: expected an E.164 number, got {number:?}"
            );
        }
        // One page reports each number at most once, in the one ascending order the whole
        // inventory is walked in.
        let mut ascending = reported.clone();
        ascending.sort();
        ascending.dedup();
        assert_eq!(
            reported, ascending,
            "case {case:?}: expected one ascending order with no number twice, got {reported:?}"
        );
    }

    // Every `PreferenceType` the model declares is one the search narrows by: the number
    // the filter names is reported for each of them.
    let one = whole_inventory[0].clone();
    for preference_type in PREFERENCE_TYPE_VALUES {
        let filter = match *preference_type {
            "StartsWith" => one[..6].to_string(),
            "EndsWith" => one[one.len() - 4..].to_string(),
            "Contains" => one[4..9].to_string(),
            _ => one.clone(),
        };
        let mut body = search_request();
        body["NumberPreference"] = preference(preference_type, &[filter.as_str()]);
        let reported = emulator.search(body).await;
        assert!(
            reported.contains(&one),
            "case {preference_type:?}: expected {one:?} to be reported for filter {filter:?}, \
             got {reported:?}"
        );
    }
}

/// A search for a country, a number type or a capability the inventory holds nothing for
/// answers an empty list rather than an error.
#[tokio::test]
async fn a_search_the_inventory_holds_nothing_for_reports_no_numbers() {
    let emulator = Emulator::new();

    // (case, the member to change, the value to search for)
    let cases: &[(&str, &str, serde_json::Value)] = &[
        (
            "a country the inventory holds no numbers in",
            "IsoCountryCode",
            serde_json::json!("GB"),
        ),
        (
            "a capability a 10DLC number does not carry",
            "NumberCapabilities",
            serde_json::json!(["RCS"]),
        ),
        (
            "a capability set one of whose entries is not carried",
            "NumberCapabilities",
            serde_json::json!(["SMS", "RCS"]),
        ),
    ];
    for (case, member_name, value) in cases {
        let mut body = search_request();
        body[*member_name] = value.clone();
        let (status, reported) = emulator.call("ListAvailablePhoneNumbers", body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected an empty list rather than an error, got {status} with \
             {reported}"
        );
        let numbers = available_numbers(&reported);
        assert!(
            numbers.is_empty(),
            "case {case:?}: expected no numbers, got {numbers:?}"
        );
        assert!(
            reported.get("NextToken").is_none(),
            "case {case:?}: an empty result set has no next page, got {reported}"
        );
    }

    // The capabilities the inventory does carry are reported for, so the filter above
    // narrows rather than refusing everything.
    for capability in INVENTORY_NUMBER_CAPABILITIES {
        let mut body = search_request();
        body["NumberCapabilities"] = serde_json::json!([capability]);
        let reported = emulator.search(body).await;
        assert!(
            !reported.is_empty(),
            "case {capability:?}: expected the inventory to offer numbers with this \
             capability, got none"
        );
    }
}

/// One search walks the inventory in one ascending order, a page at a time, and a cursor
/// this service did not issue is refused.
#[tokio::test]
async fn the_search_pages_through_the_inventory_in_one_order() {
    let emulator = Emulator::new();
    let whole_inventory = emulator.search(search_request()).await;
    // The modelled `AvailablePhoneNumberList` holds at most ten numbers, which is also the
    // documented default page size.
    assert_eq!(
        whole_inventory.len(),
        10,
        "case \"the default page\": expected the documented default of 10 numbers, got {}",
        whole_inventory.len()
    );

    let mut walked: Vec<String> = Vec::new();
    let mut next_token: Option<String> = None;
    // Three pages of three is enough to cross two page boundaries; the walk stops there so
    // the assertion is about paging, not about the size of the inventory.
    for page_number in 0..3 {
        let mut body = search_request();
        body["MaxResults"] = serde_json::json!(3);
        if let Some(token) = next_token.clone() {
            body["NextToken"] = serde_json::json!(token);
        }
        let reported = emulator.ok("ListAvailablePhoneNumbers", body).await;
        let page = available_numbers(&reported);
        assert_eq!(
            page.len(),
            3,
            "case \"page {page_number}\": expected a page of 3 numbers, got {page:?}"
        );
        walked.extend(page);
        next_token = reported
            .get("NextToken")
            .and_then(serde_json::Value::as_str)
            .map(ToString::to_string);
        assert!(
            next_token.is_some(),
            "case \"page {page_number}\": expected a cursor onto the next page, got {reported}"
        );
    }
    let mut ascending = walked.clone();
    ascending.sort();
    ascending.dedup();
    assert_eq!(
        walked, ascending,
        "case \"the walk\": expected one ascending order with no number twice, got {walked:?}"
    );

    let mut body = search_request();
    body["NextToken"] = serde_json::json!("not-a-cursor-this-service-issued");
    let (status, refused) = emulator.call("ListAvailablePhoneNumbers", body).await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "ValidationException"),
        "case \"a made-up cursor\": expected the modelled refusal, got {status} with {refused}"
    );
}

/// A preferred number is leased out of the inventory the search reports: the lease hands
/// back that number, a later read reports it, it is no longer available, and releasing it
/// puts it back.
#[tokio::test]
async fn a_preferred_number_is_leased_out_of_the_searched_inventory() {
    let emulator = Emulator::new();
    let mut search = search_request();
    search["NumberPreference"] = preference("StartsWith", &["+1512"]);
    let available = emulator.search(search.clone()).await;
    let wanted = available
        .first()
        .cloned()
        .expect("the inventory offers a number in that area code");

    let mut request = serde_json::json!({
        "IsoCountryCode": INVENTORY_ISO_COUNTRY_CODE,
        "MessageType": "TRANSACTIONAL",
        "NumberCapabilities": ["SMS"],
        "NumberType": INVENTORY_NUMBER_TYPE,
    });
    request["NumberPreference"] = preference("ExactMatch", &[wanted.as_str()]);
    let leased = emulator.ok("RequestPhoneNumber", request.clone()).await;
    assert_eq!(
        member(&leased, "PhoneNumber"),
        wanted,
        "RequestPhoneNumber: expected the number the preference named, got {leased}"
    );
    let phone_number_id = member(&leased, "PhoneNumberId");

    // The lease is persisted: a read of the account reports the same number under the id
    // the lease minted.
    let described = emulator
        .ok(
            "DescribePhoneNumbers",
            serde_json::json!({"PhoneNumberIds": [phone_number_id.clone()]}),
        )
        .await;
    let reported = described
        .get("PhoneNumbers")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("expected a PhoneNumbers list in {described}"));
    assert_eq!(
        reported.len(),
        1,
        "DescribePhoneNumbers: expected the one leased number, got {described}"
    );
    assert_eq!(
        member(&reported[0], "PhoneNumber"),
        wanted,
        "DescribePhoneNumbers: expected the leased number, got {described}"
    );

    // What the account holds is no longer available to request.
    let after = emulator.search(search.clone()).await;
    assert!(
        !after.contains(&wanted),
        "ListAvailablePhoneNumbers: expected {wanted:?} to leave the inventory, got {after:?}"
    );

    // Requesting it again finds no number: the preference names exactly one and the
    // account already holds it.
    let (status, refused) = emulator.call("RequestPhoneNumber", request).await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "ResourceNotFoundException"),
        "RequestPhoneNumber: expected the modelled not-found for a number that is no longer \
         available, got {status} with {refused}"
    );

    // Releasing the lease puts the number back into the inventory.
    emulator
        .ok(
            "ReleasePhoneNumber",
            serde_json::json!({"PhoneNumberId": phone_number_id}),
        )
        .await;
    let released = emulator.search(search).await;
    assert!(
        released.contains(&wanted),
        "ListAvailablePhoneNumbers: expected {wanted:?} to be available again, got {released:?}"
    );
}

/// One row of the unmatched-preference table: the kind of number the request asks for, and
/// the preference it names.
struct Unmatched {
    case: &'static str,
    iso_country_code: &'static str,
    number_type: &'static str,
    number_capabilities: &'static [&'static str],
    preference_type: &'static str,
    filters: &'static [&'static str],
}

/// The preferences no available number matches: a pattern the inventory's numbers do not
/// carry, and a pattern one of them does carry asked for a KIND of number the inventory
/// holds none of.
const UNMATCHED: &[Unmatched] = &[
    Unmatched {
        case: "an area code the inventory does not hold",
        iso_country_code: "US",
        number_type: "TEN_DLC",
        number_capabilities: &["SMS"],
        preference_type: "StartsWith",
        filters: &["+1999"],
    },
    Unmatched {
        case: "a line number outside the reserved block",
        iso_country_code: "US",
        number_type: "TEN_DLC",
        number_capabilities: &["SMS"],
        preference_type: "EndsWith",
        filters: &["9999"],
    },
    Unmatched {
        case: "a sequence no number carries",
        iso_country_code: "US",
        number_type: "TEN_DLC",
        number_capabilities: &["SMS"],
        preference_type: "Contains",
        filters: &["4321"],
    },
    Unmatched {
        case: "a number the inventory does not hold",
        iso_country_code: "US",
        number_type: "TEN_DLC",
        number_capabilities: &["SMS"],
        preference_type: "ExactMatch",
        filters: &["+19995550123"],
    },
    Unmatched {
        case: "several numbers the inventory does not hold",
        iso_country_code: "US",
        number_type: "TEN_DLC",
        number_capabilities: &["SMS"],
        preference_type: "ExactMatch",
        filters: &["+19995550123", "+19995550124"],
    },
    Unmatched {
        case: "a country the inventory holds no numbers in",
        iso_country_code: "GB",
        number_type: "TOLL_FREE",
        number_capabilities: &["SMS"],
        preference_type: "StartsWith",
        filters: &["+1202"],
    },
    Unmatched {
        case: "a number type the inventory holds none of",
        iso_country_code: "US",
        number_type: "TOLL_FREE",
        number_capabilities: &["SMS"],
        preference_type: "ExactMatch",
        filters: &["+12025550100"],
    },
    Unmatched {
        case: "a capability a 10DLC number does not carry",
        iso_country_code: "US",
        number_type: "TEN_DLC",
        number_capabilities: &["SMS", "RCS"],
        preference_type: "ExactMatch",
        filters: &["+12025550100"],
    },
];

/// A preference no available number matches leases nothing, whatever shape the preference
/// takes and whatever kind of number is asked for.
#[tokio::test]
async fn a_preference_no_available_number_matches_leases_nothing() {
    let emulator = Emulator::new();

    for row in UNMATCHED {
        let case = row.case;
        let mut request = serde_json::json!({
            "IsoCountryCode": row.iso_country_code,
            "MessageType": "TRANSACTIONAL",
            "NumberCapabilities": row.number_capabilities,
            "NumberType": row.number_type,
        });
        request["NumberPreference"] = preference(row.preference_type, row.filters);
        let (status, refused) = emulator.call("RequestPhoneNumber", request).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ResourceNotFoundException"),
            "case {case:?}: expected the modelled not-found, got {status} with {refused}"
        );
    }

    // Nothing was leased for any of them.
    let described = emulator
        .ok("DescribePhoneNumbers", serde_json::json!({}))
        .await;
    let reported = described
        .get("PhoneNumbers")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("expected a PhoneNumbers list in {described}"));
    assert!(
        reported.is_empty(),
        "case \"after the refusals\": expected the account to hold no number, got {described}"
    );
}

/// A lease that names no preference takes the first available number of the kind it asks
/// for when the inventory holds that kind, and a number of its own when it does not — so
/// the inventory the search reports is the one a plain lease draws from too.
#[tokio::test]
async fn a_lease_without_a_preference_takes_an_available_number_of_its_kind() {
    let emulator = Emulator::new();
    let available = emulator.search(search_request()).await;
    let expected = available
        .first()
        .cloned()
        .expect("the inventory offers a number");

    let of_the_inventorys_kind = serde_json::json!({
        "IsoCountryCode": INVENTORY_ISO_COUNTRY_CODE,
        "MessageType": "TRANSACTIONAL",
        "NumberCapabilities": ["SMS"],
        "NumberType": INVENTORY_NUMBER_TYPE,
    });
    let leased = emulator
        .ok("RequestPhoneNumber", of_the_inventorys_kind)
        .await;
    assert_eq!(
        member(&leased, "PhoneNumber"),
        expected,
        "RequestPhoneNumber: expected the first available number of the inventory, got {leased}"
    );
    let after = emulator.search(search_request()).await;
    assert!(
        !after.contains(&expected),
        "ListAvailablePhoneNumbers: expected {expected:?} to leave the inventory, got {after:?}"
    );

    // A kind of number the inventory holds none of is leased one of its own, and the
    // inventory is untouched by it.
    let before = emulator.search(search_request()).await;
    let elsewhere = emulator
        .ok(
            "RequestPhoneNumber",
            serde_json::json!({
                "IsoCountryCode": "GB",
                "MessageType": "TRANSACTIONAL",
                "NumberCapabilities": ["SMS"],
                "NumberType": "TOLL_FREE",
            }),
        )
        .await;
    let minted = member(&elsewhere, "PhoneNumber");
    assert!(
        !before.contains(&minted) && digits(&minted).chars().all(|digit| digit.is_ascii_digit()),
        "RequestPhoneNumber: expected a number of its own rather than one of the inventory, got \
         {minted:?}"
    );
    assert_eq!(
        emulator.search(search_request()).await,
        before,
        "ListAvailablePhoneNumbers: a lease of another kind of number leaves the inventory as it \
         was"
    );
}

/// A pattern preference describes ONE shape of number, so it takes one filter value; an
/// exact match may name each of the numbers it would accept.
#[tokio::test]
async fn a_pattern_preference_takes_one_filter_value() {
    let emulator = Emulator::new();
    let available = emulator.search(search_request()).await;
    let two: Vec<&str> = available
        .iter()
        .take(2)
        .map(String::as_str)
        .collect();
    assert_eq!(
        two.len(),
        2,
        "case \"the inventory\": expected at least two available numbers, got {available:?}"
    );

    for preference_type in PREFERENCE_TYPE_VALUES {
        let mut body = search_request();
        body["NumberPreference"] = preference(preference_type, &two);
        let (status, answered) = emulator
            .call("ListAvailablePhoneNumbers", body.clone())
            .await;
        if *preference_type == "ExactMatch" {
            assert_eq!(
                (status, available_numbers(&answered)),
                (
                    200,
                    two.iter().map(ToString::to_string).collect::<Vec<String>>()
                ),
                "case {preference_type:?}: an exact match may name several numbers, got {status} \
                 with {answered}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {preference_type:?}: a pattern preference takes one filter value, got {status} \
             with {answered}"
        );
        let fields = answered
            .get("Fields")
            .and_then(serde_json::Value::as_array)
            .unwrap_or_else(|| panic!("case {preference_type:?}: expected Fields in {answered}"));
        assert_eq!(
            fields.iter().map(|field| member(field, "Name")).collect::<Vec<String>>(),
            vec!["NumberPreference".to_string()],
            "case {preference_type:?}: expected the refusal to name NumberPreference, got \
             {answered}"
        );

        // The lease refuses the same preference the same way, so neither path accepts a
        // preference the other does not.
        let mut request = serde_json::json!({
            "IsoCountryCode": INVENTORY_ISO_COUNTRY_CODE,
            "MessageType": "TRANSACTIONAL",
            "NumberCapabilities": ["SMS"],
            "NumberType": INVENTORY_NUMBER_TYPE,
        });
        request["NumberPreference"] = preference(preference_type, &two);
        let (lease_status, lease_refused) = emulator.call("RequestPhoneNumber", request).await;
        assert_eq!(
            (lease_status, error_code(&lease_refused).as_str()),
            (400, "ValidationException"),
            "case {preference_type:?}: the lease refuses it too, got {lease_status} with \
             {lease_refused}"
        );
    }
}

/// `RegistrationId` names the registration the request is associated with, so one this
/// account holds no registration under is the modelled not-found.
#[tokio::test]
async fn a_search_naming_an_unknown_registration_is_not_found() {
    let emulator = Emulator::new();
    let mut body = search_request();
    body["RegistrationId"] = serde_json::json!("reg-00000000000000000000000000000000");
    let (status, refused) = emulator.call("ListAvailablePhoneNumbers", body).await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "ResourceNotFoundException"),
        "case \"an unknown registration\": expected the modelled not-found, got {status} with \
         {refused}"
    );

    // A registration this account does hold narrows nothing: the search is answered.
    let created = emulator
        .ok(
            "CreateRegistration",
            serde_json::json!({"RegistrationType": "US_TEN_DLC_BRAND_REGISTRATION"}),
        )
        .await;
    let registration_id = member(&created, "RegistrationId");
    let mut body = search_request();
    body["RegistrationId"] = serde_json::json!(registration_id);
    let reported = emulator.search(body).await;
    assert!(
        !reported.is_empty(),
        "case \"a registration the account holds\": expected the search to be answered, got \
         {reported:?}"
    );
}
