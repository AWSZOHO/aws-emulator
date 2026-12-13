// SPDX-License-Identifier: CC0-1.0

//! The spelling an opaque token this service hands out is honoured in.
//!
//! A paginated search hands out a `NextToken` and a Suggest query suggestion hands
//! out a `QueryId`; both carry their payload as one opaque string, the cursor as
//! hex and the id as base64url (`QueryId` carries a whole retained query, which
//! only the denser encoding keeps inside the `len 0..500` its member is modeled
//! with). The same payload has other spellings beside the one the minter emits —
//! hex is case-insensitive, and base64 has a padded form and a second alphabet —
//! and a token stands for exactly the string a response handed out, so only that
//! one spelling names the page or the query it carries. Every other spelling is a
//! token no response of this service ever carried: the operation refuses it as a
//! cursor it did not issue (`'NextToken' must be a valid token.`) or an id it never
//! minted (`'QueryId' must be a valid ID.`), rather than resuming from it.
//!
//! Each test is a TABLE whose rows differ along what the rule generalises over —
//! the operation the token came from, the query it stands for, and WHICH of its
//! characters are re-spelled and how many — with the minted spelling itself as the
//! row that is answered, so the refusals are not a blanket one. The emulator is
//! driven as real HTTP through the same router the front door serves, reusing the
//! harness in [`crate::places_catalog`].

use serde_json::{json, Value};
use service_com_amazonaws_geoplaces_placesservice::state::decode_opaque_bytes;

use crate::places_catalog::{
    assert_member_refusal, place_ids, text, with_world_search_area, Emulator, WORLD_BOX,
};
use crate::search_text_resumed_query::minted_query;

/// The routes of the two paginated searches (this crate's `OPERATIONS.md`).
const SEARCH_TEXT: &str = "/v2/search-text";
/// See [`SEARCH_TEXT`].
const SEARCH_NEARBY: &str = "/v2/search-nearby";

/// The refusal a cursor this service cannot resume from carries, as
/// [`crate::places_catalog`] reads it too.
const INVALID_TOKEN: &str = "'NextToken' must be a valid token.";

/// The refusal an id this service never issued carries, as
/// [`crate::suggest_query_id_retained_context`] reads it too.
const INVALID_ID: &str = "'QueryId' must be a valid ID.";

/// The spellings of `token` the minter can never emit: hex is case-insensitive, so
/// each of these carries the very same payload as the minted token, while the
/// minted one is lower-case throughout.
///
/// The rows differ along which digits are re-spelled and how many — one digit, the
/// last one, every other one, all of them.
fn hex_respellings(case: &str, token: &str) -> Vec<(&'static str, String)> {
    let letters: Vec<usize> = token
        .char_indices()
        .filter(|(_, digit)| digit.is_ascii_alphabetic())
        .map(|(index, _)| index)
        .collect();
    assert!(
        !letters.is_empty(),
        "case {case}: expected the minted token {token:?} to carry a hex digit that has \
         an upper-case spelling"
    );
    let upper_at = |positions: &[usize]| -> String {
        token
            .char_indices()
            .map(|(index, digit)| {
                if positions.contains(&index) {
                    digit.to_ascii_uppercase()
                } else {
                    digit
                }
            })
            .collect()
    };
    let every_other: Vec<usize> = letters.iter().step_by(2).copied().collect();
    let spellings = vec![
        ("all-digits-upper-case", token.to_uppercase()),
        ("one-digit-upper-case", upper_at(&letters[..1])),
        (
            "last-digit-upper-case",
            upper_at(&letters[letters.len() - 1..]),
        ),
        ("every-other-digit-upper-case", upper_at(&every_other)),
    ];
    for (spelling, respelled) in &spellings {
        assert_ne!(
            respelled, token,
            "case {case}/{spelling}: expected a spelling the minter never emits, got the \
             minted token itself"
        );
        // The point of each row: it is well-formed hex carrying the SAME payload as
        // the minted token, so what the operation refuses is the spelling, not a
        // string that fails to decode at all.
        assert_eq!(
            hex::decode(respelled).ok(),
            hex::decode(token).ok(),
            "case {case}/{spelling}: expected {respelled:?} to carry the same payload as \
             the minted {token:?}"
        );
    }
    spellings
}

/// Only the `NextToken` a response handed out resumes its page: a re-spelling of
/// the same hex payload is refused as a cursor this service did not issue, on
/// either paginated search.
#[tokio::test]
async fn only_the_minted_spelling_of_a_next_token_resumes_a_page() {
    let emulator = Emulator::new();
    let anchor = emulator
        .catalog()
        .into_iter()
        .find(|place| place.name == "Seattle" && place.place_type == "Locality")
        .expect("the catalog seeds the locality of Seattle")
        .position;

    let searches: Vec<(&str, &str, Value)> = vec![
        (
            "search-nearby",
            SEARCH_NEARBY,
            json!({"QueryPosition": anchor, "QueryRadius": 20_000}),
        ),
        (
            "search-text",
            SEARCH_TEXT,
            json!({"QueryText": "Seattle", "Filter": {"BoundingBox": WORLD_BOX}}),
        ),
    ];

    for (case, path, body) in searches {
        // One result per page, so the first page hands out a cursor into the rest.
        let mut paged = body.clone();
        paged["MaxResults"] = json!(1);
        let first = emulator.post_ok(case, path, &paged).await;
        let token = text(&first, "NextToken");
        assert!(
            !token.is_empty(),
            "case {case}: expected a capped page to hand out a NextToken, got {first}"
        );
        assert_eq!(
            token,
            token.to_lowercase(),
            "case {case}: expected the minted token to be lower-case hex, got {token:?}"
        );

        // The minted spelling resumes: the page behind the cursor, not the one the
        // cursor was handed out with.
        let mut resumed = paged.clone();
        resumed["NextToken"] = json!(token.clone());
        let answered = emulator
            .post_ok(&format!("{case}/minted-spelling"), path, &resumed)
            .await;
        assert!(
            !place_ids(&answered).is_empty() && place_ids(&answered) != place_ids(&first),
            "case {case}/minted-spelling: expected the cursor to resume at the page after \
             {:?}, got {:?}",
            place_ids(&first),
            place_ids(&answered)
        );

        for (spelling, respelled) in hex_respellings(case, &token) {
            let mut request = paged.clone();
            request["NextToken"] = json!(respelled);
            let call = emulator
                .post(path, &with_world_search_area(path, request))
                .await;
            assert_member_refusal(
                &format!("{case}/{spelling}"),
                &call,
                "NextToken",
                INVALID_TOKEN,
            );
        }
    }
}

/// The spellings of a minted `QueryId` the minter can never emit.
///
/// Two kinds, and the rows cover both. base64 writes the SAME payload bytes in
/// more than one shape — padded with `=`, and over the alphabet whose last two
/// characters are `+` and `/` — and the minter emits neither; and base64url is
/// case-SENSITIVE, so a re-cased character spells other bytes than the ones the id
/// carries, which in the id's leading characters are the ones that say what the id
/// IS (the layout it carries and the length of the kind of term it names), so no
/// id this service mints spells them.
///
/// The re-spelled rows differ along which of those leading characters are
/// re-cased and how many — one, the last one, all of them.
fn query_id_respellings(case: &str, query_id: &str) -> Vec<(&'static str, String)> {
    let payload = decode_opaque_bytes(query_id).unwrap_or_else(|| {
        panic!("case {case}: expected the minted id {query_id:?} to read back as its payload")
    });
    // The leading bytes of the payload, which the token's first base64 group
    // spells: a re-cased character of that group spells a different one.
    let leading: Vec<usize> = query_id
        .char_indices()
        .take(4)
        .filter(|(_, character)| character.is_ascii_alphabetic())
        .map(|(index, _)| index)
        .collect();
    assert!(
        !leading.is_empty(),
        "case {case}: expected the minted id {query_id:?} to open with a character that \
         has another case"
    );
    let recased = |positions: &[usize]| -> String {
        query_id
            .char_indices()
            .map(|(index, character)| {
                if positions.contains(&index) {
                    if character.is_ascii_uppercase() {
                        character.to_ascii_lowercase()
                    } else {
                        character.to_ascii_uppercase()
                    }
                } else {
                    character
                }
            })
            .collect()
    };
    let standard = ::aws_smithy_types::base64::encode(&payload);
    let mut spellings = vec![
        ("all-leading-characters-recased", recased(&leading)),
        ("one-leading-character-recased", recased(&leading[..1])),
        (
            "last-leading-character-recased",
            recased(&leading[leading.len() - 1..]),
        ),
        ("standard-alphabet-and-padding", standard.clone()),
        (
            "base64url-with-padding",
            standard.replace('+', "-").replace('/', "_"),
        ),
    ];
    // Whether the padded and the `+`/`/` forms differ from the minted spelling at
    // all depends on the payload, so only the ones that do are rows.
    spellings.retain(|(_, respelled)| respelled != query_id);
    for (spelling, respelled) in &spellings {
        assert_ne!(
            respelled, query_id,
            "case {case}/{spelling}: expected a spelling the minter never emits, got the \
             minted id itself"
        );
    }
    assert!(
        spellings.len() >= 3,
        "case {case}: expected the re-cased spellings of {query_id:?} to be rows, got {}",
        spellings.len()
    );
    spellings
}

/// Only the `QueryId` a Suggest response handed out resumes the query it stands
/// for: a spelling the minter never emits is refused as an id this service never
/// minted.
#[tokio::test]
async fn only_the_minted_spelling_of_a_query_id_resumes_its_query() {
    let emulator = Emulator::new();

    // The rows differ along the query the id was minted for.
    for case in ["coffee shop", "coffee"] {
        let (query_id, term) = minted_query(&emulator, case).await;
        assert!(
            query_id
                .chars()
                .all(|character| character.is_ascii_alphanumeric()
                    || character == '-'
                    || character == '_'),
            "case {case}: expected the minted id to be an unpadded base64url token, got \
             {query_id:?}"
        );

        let answered = emulator
            .post_ok(
                &format!("{case}/minted-spelling"),
                SEARCH_TEXT,
                &json!({"QueryId": query_id.clone()}),
            )
            .await;
        assert!(
            !place_ids(&answered).is_empty(),
            "case {case}/minted-spelling: expected the id to resume the query {term:?}, \
             got {answered}"
        );

        for (spelling, respelled) in query_id_respellings(case, &query_id) {
            let request =
                with_world_search_area(SEARCH_TEXT, json!({"QueryId": respelled.clone()}));
            let call = emulator.post(SEARCH_TEXT, &request).await;
            assert_member_refusal(&format!("{case}/{spelling}"), &call, "QueryId", INVALID_ID);
        }
    }
}
