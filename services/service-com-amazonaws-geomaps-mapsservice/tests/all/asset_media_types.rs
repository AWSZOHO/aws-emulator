// SPDX-License-Identifier: CC0-1.0

//! The media type every map asset is served with.
//!
//! The rule these cases pin, over the whole set of addresses the two asset
//! operations answer rather than over one recorded request: a response reports
//! the media type of the DOCUMENT it carries, and nothing about the request
//! other than which document it addressed enters it.
//!
//! * `GetGlyphs` serves one document — the glyph-range protobuf its modelled
//!   `FontUnicodeRange` pattern (`^[0-9]+-[0-9]+\.pbf$`) addresses — so every
//!   font stack and every range answers with the protobuf media type;
//! * `GetSprites` serves two, and `GetSpritesResponse$Blob` documents them as
//!   "image/png or application/json, depending on input", so the extension of
//!   the modelled `FileName` (`^sprites(@2x)?\.(png|json)$`) is what selects
//!   between them — the sheet is a PNG and the index is a JSON document at
//!   either pixel ratio, for every sheet the catalog publishes;
//! * an operation whose body this service COMPUTES keeps the media type of the
//!   document it built, which is the same rule read from the other side.
//!
//! Both asset operations still serve an object of the asset bucket, so the
//! object-store delivery headers are checked here too: the media type says what
//! the body is, not where it came from, so reporting the document's own type
//! cannot cost a response its delivery headers.

use service_com_amazonaws_geomaps_mapsservice::state::assets;
use service_com_amazonaws_geomaps_mapsservice::state::{
    ColorSchemeKind, MapStyleKind, VariantKind,
};

use crate::map_assets::{assert_ok, header, Emulator};

/// Every address `GetGlyphs` answers for in these cases, with the media type the
/// response must report.
///
/// Rows: a published stack, a second published stack with other metrics, a
/// comma-separated fallback LIST, a stack the catalog does not publish at all,
/// and a stack whose name needs escaping — each at a different 256-codepoint
/// range, including the first and the last range of the Basic Multilingual
/// Plane. The media type is the same in every row, which is the point: it is a
/// function of the operation, not of the stack or the range.
const GLYPH_CASES: &[&str] = &[
    "/v2/glyphs/Amazon%20Ember%20Regular/0-255.pbf",
    "/v2/glyphs/Amazon%20Ember%20Bold/256-511.pbf",
    "/v2/glyphs/Amazon%20Ember%20Condensed%20RC%20Regular/3072-3327.pbf",
    "/v2/glyphs/Amazon%20Ember%20Bold,Noto%20Sans%20Bold/7680-7935.pbf",
    "/v2/glyphs/Not%20A%20Published%20Font/65280-65535.pbf",
];

/// The two files of a sheet, at both pixel ratios the modelled `FileName`
/// pattern admits, with the media type each of them must report.
///
/// Rows: the sheet and the index, each at ratio 1 and at `@2x` — so the media
/// type is pinned to the EXTENSION and not to the pixel ratio that shares the
/// name with it.
const SPRITE_FILE_CASES: &[(&str, &str)] = &[
    ("sprites.png", "image/png"),
    ("sprites@2x.png", "image/png"),
    ("sprites.json", "application/json"),
    ("sprites@2x.json", "application/json"),
];

/// The media type of a glyph range, as the catalog spells it. Written out here
/// rather than read from the constant the handler uses, so this case pins the
/// spelling a client reads off the wire.
const GLYPH_MEDIA_TYPE: &str = "application/protobuf";

#[tokio::test]
async fn every_glyph_range_reports_the_glyph_protobuf_media_type() {
    let emulator = Emulator::new();
    for path in GLYPH_CASES {
        let response = emulator.get(path).await;
        assert_ok(path, &response);
        let actual = header(&response, "content-type");
        assert_eq!(
            actual, GLYPH_MEDIA_TYPE,
            "case {path:?}: a glyph range is a protobuf, expected {GLYPH_MEDIA_TYPE}, got {actual:?}"
        );
        // The same response is still an object of the asset bucket.
        assert!(
            !header(&response, "x-amz-version-id").is_empty(),
            "case {path:?}: a glyph range must still report the object version it came from"
        );
        assert!(
            !header(&response, "x-amz-server-side-encryption").is_empty(),
            "case {path:?}: a glyph range must still report how the bucket encrypts it"
        );
    }
}

#[tokio::test]
async fn each_sprite_file_reports_the_media_type_of_the_document_it_is() {
    let emulator = Emulator::new();
    for style in MapStyleKind::ALL {
        for scheme in ColorSchemeKind::ALL {
            for variant in VariantKind::ALL {
                for (file, expected) in SPRITE_FILE_CASES {
                    let path = format!(
                        "/v2/styles/{}/{}/{}/sprites/{file}",
                        style.as_wire(),
                        scheme.as_wire(),
                        variant.as_wire()
                    );
                    let response = emulator.get(&path).await;
                    assert_ok(&path, &response);
                    let actual = header(&response, "content-type");
                    assert_eq!(
                        &actual, expected,
                        "case {path:?}: expected {expected}, got {actual:?}"
                    );
                    assert!(
                        !header(&response, "x-amz-version-id").is_empty(),
                        "case {path:?}: a sprite file must still report the object version it \
                         came from"
                    );
                    assert!(
                        !header(&response, "x-amz-server-side-encryption").is_empty(),
                        "case {path:?}: a sprite file must still report how the bucket encrypts it"
                    );
                }
            }
        }
    }
}

/// The two media types the sprite files report are DIFFERENT from each other and
/// from the glyph range's: a client that fetches the pair picks an image decoder
/// for one and a JSON parser for the other, which it cannot do if one type is
/// served for every asset.
#[tokio::test]
async fn the_three_asset_media_types_are_distinct() {
    let emulator = Emulator::new();
    let glyphs = emulator.get(GLYPH_CASES[0]).await;
    let sheet = emulator
        .get("/v2/styles/Standard/Light/Default/sprites/sprites.png")
        .await;
    let index = emulator
        .get("/v2/styles/Standard/Light/Default/sprites/sprites.json")
        .await;
    for (case, response) in [("glyphs", &glyphs), ("sheet", &sheet), ("index", &index)] {
        assert_ok(case, response);
    }
    let types = [
        ("glyphs", header(&glyphs, "content-type")),
        ("sheet", header(&sheet, "content-type")),
        ("index", header(&index, "content-type")),
    ];
    for (left, right) in [(0, 1), (0, 2), (1, 2)] {
        assert_ne!(
            types[left].1, types[right].1,
            "case {:?} vs {:?}: two different documents must not report one media type, got {:?}",
            types[left].0, types[right].0, types[left].1
        );
    }
    // And each of them is the type the catalog names for that document, so the
    // three spellings above are the service's own and not this suite's.
    assert_eq!(
        types[0].1, assets::GLYPH_CONTENT_TYPE,
        "the glyph range must report the glyph media type"
    );
    assert_eq!(
        types[1].1, assets::SPRITE_SHEET_CONTENT_TYPE,
        "the sheet must report the sheet media type"
    );
    assert_eq!(
        types[2].1, assets::SPRITE_INDEX_CONTENT_TYPE,
        "the index must report the index media type"
    );
}
