// SPDX-License-Identifier: CC0-1.0

//! What an ANALYZE LENDING job reports for the packet of documents it was pointed at, read
//! off the same text every other read path of this service reads.
//!
//! `StartLendingAnalysis` "initiates the classification and analysis of a packet of lending
//! documents", and `GetLendingAnalysis` reports one `LendingResult` per page — "the
//! detections for each page analyzed through the Analyze Lending API", each carrying the
//! page's own number "with regard to whole submission" (`LendingResult$Page`). So this
//! module adds exactly two derivations over the document text [`super::read_content`]
//! produced, one per page, and invents nothing a page does not say:
//!
//! * the CLASSIFICATION of the page ([`PageClassification`]) — "[t]he class, or document
//!   type, assigned to a detected Page object". The class is the document type the page's
//!   own text names ([`LENDING_PAGE_TYPES`]), read off the first line that names one, and a
//!   page whose text names none of them is [`UNCLASSIFIED_PAGE_TYPE`]. Each prediction
//!   states the confidence the text it was read from was read with, never a figure nothing
//!   measured: the line that named the type for a classified page, and the mean over the
//!   page's own characters for a page that named none;
//! * the EXTRACTION the page yields ([`Extraction`], "information extracted by an analysis
//!   operation after using StartLendingAnalysis"), which is the one of that structure's
//!   three members the page's class calls for: a page classified as an invoice or a receipt
//!   ([`EXPENSE_PAGE_TYPES`]) carries the `ExpenseDocument` `AnalyzeExpense` reports for
//!   that same page ([`super::expense_documents`]), and every other page carries a
//!   `LendingDocument`, which "[h]olds the structured data returned by AnalyzeDocument for
//!   lending documents" — the labelled key/value pairs of the page, read through
//!   [`super::labelled_split`], the ONE reader of a labelled line this service's `FORMS`
//!   analysis, query index and expense summary fields all go through.
//!
//! An `IdentityDocument` extraction is not derived here: the normalized identity fields are
//! `AnalyzeID`'s reading of a submitted PAGE ([`super::identity`]), reported per entry of
//! that operation's own `DocumentPages`, and nothing in a lending packet's text is read as
//! one. A page of an identity document is therefore classified from what it says like any
//! other page, and no identity extraction is claimed for it.
//!
//! No signature is reported for any page: a signature is ink this emulator's recogniser
//! measures nothing for — the modelled `SIGNATURES` feature derives no blocks either
//! ([`super::parse_features`]) — so a page carries an empty `SignatureDetections` rather
//! than a detection nothing made.

use crate::ops::types::{
    Extraction, LendingDetection, LendingDocument, LendingField, LendingResult, PageClassification,
    Prediction,
};

use super::{DocumentContent, LineLayout, Region};

/// The value Textract reports as `AnalyzeLendingModelVersion`.
///
/// Beside the other model versions this service reports
/// (`super::DETECT_DOCUMENT_TEXT_MODEL_VERSION`, `super::ANALYZE_DOCUMENT_MODEL_VERSION`,
/// `super::identity::ANALYZE_ID_MODEL_VERSION`): the version of the model that read the
/// document, which is this emulator's one reader.
pub const ANALYZE_LENDING_MODEL_VERSION: &str = "1.0";

/// The class reported for a page whose text names no document type at all.
///
/// Source: the document types AWS's Textract documentation lists for Analyze Lending
/// (the "Analyze Lending Response Objects" page the modelled `DocumentGroup$Type` links to
/// for "a list of all types returned by Textract"), which is also where
/// [`LENDING_PAGE_TYPES`] comes from. A page is classified from what it says, so a page
/// that says nothing a type can be read from is reported as classified into none.
pub const UNCLASSIFIED_PAGE_TYPE: &str = "UNCLASSIFIED";

/// The document type each recognised heading names, as `PageClassification$PageType`
/// reports it.
///
/// Source: as [`UNCLASSIFIED_PAGE_TYPE`] — the document types the Developer Guide lists for
/// Analyze Lending. The left column is the heading AS WRITTEN ON THE PAGE, put through
/// [`super::normalize_label`] (the same reading of a label the identity and expense catalogs
/// use, so a heading spelled with punctuation, in lower case or across several words names
/// the same entry); the right column is the type a page stating it is classified as. Listed
/// alphabetically for readability; the lookup is a scan, so the order carries no meaning —
/// where a line states two of them, the LONGER heading is the one it is read as, being the
/// more specific statement of what the page is.
///
/// A heading is matched as a whole run of a line's own words, so a page headed
/// `CHECKING ACCOUNT STATEMENT` states `ACCOUNT_STATEMENT` and not `CHECK`.
pub const LENDING_PAGE_TYPES: &[(&str, &str)] = &[
    ("ACCOUNT_STATEMENT", "BANK_STATEMENT"),
    ("BANK_STATEMENT", "BANK_STATEMENT"),
    ("CHECK", "CHECK"),
    ("EARNINGS_STATEMENT", "PAYSLIP"),
    ("INVOICE", "INVOICE"),
    ("MORTGAGE_NOTE", "MORTGAGE_NOTE"),
    ("PAYSLIP", "PAYSLIP"),
    ("PAY_STATEMENT", "PAYSLIP"),
    ("PROMISSORY_NOTE", "MORTGAGE_NOTE"),
    ("RECEIPT", "RECEIPT"),
    ("UNIFORM_RESIDENTIAL_LOAN_APPLICATION", "1003"),
    ("UNIFORM_UNDERWRITING_AND_TRANSMITTAL_SUMMARY", "1008"),
    ("UTILITY_BILL", "UTILITY_BILL"),
    ("VERIFICATION_OF_EMPLOYMENT", "1005"),
    ("WAGE_AND_TAX_STATEMENT", "W2"),
    ("W_2", "W2"),
];

/// The classes whose extraction is an `ExpenseDocument` rather than a `LendingDocument`:
/// the invoices and receipts `AnalyzeExpense` is the reading of.
pub const EXPENSE_PAGE_TYPES: &[&str] = &["INVOICE", "RECEIPT"];

/// How many results one page of a `GetLendingAnalysis` read holds, at most and by default.
///
/// The figure AWS documents for `GetLendingAnalysis$MaxResults`: "The maximum number of
/// results to return per paginated call. The largest value that you can specify is 30. If
/// you specify a value greater than 30, a maximum of 30 results is returned. The default
/// value is 30." So a read that asks for more is served 30, and a read that asks for
/// nothing is served 30.
pub const MAX_RESULTS_PER_PAGE: i32 = 30;

/// The `Prediction$Confidence` stated for a page no characters were read off.
///
/// `Confidence` targets `Percent`, whose `@range` is `min 0, max 100`
/// (`smithy_query(query="shape", shape="Percent")`). A page with no text was classified
/// from nothing, so its prediction states the FLOOR of that range: no confidence at all,
/// as a number inside the modelled range rather than as an absent member.
pub const NO_TEXT_CONFIDENCE: f32 = 0.0;

/// What a page's own text said about its class: the type it names, and the confidence the
/// characters that said so were read with.
struct Detected {
    page_type: &'static str,
    confidence: f32,
}

/// The document type `text` names, or `None` when it names none of them.
///
/// The ONE reader of a heading for this catalog, so the classification of a page and a test
/// of the catalog cannot drift apart.
#[must_use]
pub fn page_type_named(text: &str) -> Option<&'static str> {
    let normalized = super::normalize_label(text);
    LENDING_PAGE_TYPES
        .iter()
        .filter(|(heading, _)| states_heading(&normalized, heading))
        .max_by_key(|(heading, _)| heading.len())
        .map(|(_, page_type)| *page_type)
}

/// Whether `normalized` states `heading` as a whole run of its own `_`-separated words.
///
/// Matching inside a word would read a page headed `CHECKING ACCOUNT` as a `CHECK`, so a
/// heading counts only where a word boundary stands on both sides of it.
fn states_heading(normalized: &str, heading: &str) -> bool {
    normalized.match_indices(heading).any(|(at, matched)| {
        // Read with total accessors: the bounds come from the match itself, so neither
        // half can leave the value, and neither half is written as an index into it.
        let opens = normalized
            .get(..at)
            .is_none_or(|before| before.is_empty() || before.ends_with('_'));
        let closes = normalized
            .get(at.saturating_add(matched.len())..)
            .is_none_or(|after| after.is_empty() || after.starts_with('_'));
        opens && closes
    })
}

/// Every `LendingResult` for a document's stored text: one per page, in page order.
///
/// Derived from the SAME stored text and the SAME line layout every other read path uses,
/// so a lending result only ever describes text that was really read out of the document;
/// bounded by [`super::MAX_BLOCKS_PER_DOCUMENT`], which `read_content` already enforced.
#[must_use]
pub fn lending_results(key: &str, content: &DocumentContent) -> Vec<LendingResult> {
    // Each page is laid out ONCE: its lines carry both the heading the page is classified
    // from and the labelled fields its extraction is read out of.
    let pages: Vec<Vec<LineLayout>> = content
        .pages
        .iter()
        .enumerate()
        .map(|(page_index, page_text)| super::layout_page(key, page_index, page_text, content))
        .collect();
    let detected: Vec<Detected> = pages.iter().map(|lines| detected_class(lines)).collect();
    // The expense documents of the whole submission are derived ONCE, and only where a page
    // was classified as an invoice or a receipt: a packet of no such page needs none.
    let expenses = if detected
        .iter()
        .any(|detected| EXPENSE_PAGE_TYPES.contains(&detected.page_type))
    {
        super::expense_documents(key, content)
    } else {
        Vec::new()
    };
    // Which logical document of the packet each page belongs to, counted from the page the
    // run of pages sharing its class opened with.
    let within = numbered_within_documents(&detected);

    pages
        .iter()
        .zip(detected.iter())
        .zip(within)
        .enumerate()
        .map(|(page_index, ((lines, detected), within))| {
            let page_number = i32::try_from(page_index + 1).unwrap_or(i32::MAX);
            let expense = EXPENSE_PAGE_TYPES
                .contains(&detected.page_type)
                .then(|| expenses.get(page_index).cloned())
                .flatten();
            let extraction = match expense {
                Some(expense_document) => Extraction {
                    expense_document: Some(expense_document),
                    ..Extraction::default()
                },
                None => Extraction {
                    lending_document: Some(lending_document(detected.page_type, lines)),
                    ..Extraction::default()
                },
            };
            LendingResult {
                // "The page number for a page, with regard to whole submission."
                page: Some(page_number),
                page_classification: Some(PageClassification {
                    page_type: vec![prediction(detected.page_type, detected.confidence)],
                    // "The page number the value was detected on, relative to Amazon
                    // Textract's starting position": the page's place in the document the
                    // packet was split into at it, which is its own number in the whole
                    // submission only while the submission holds one document.
                    page_number: vec![prediction(&within.to_string(), detected.confidence)],
                }),
                extractions: Some(vec![extraction]),
            }
        })
        .collect()
}

/// The class each page states, in page order.
fn detected_class(lines: &[LineLayout]) -> Detected {
    for line in lines {
        if let Some(page_type) = page_type_named(&line.text) {
            return Detected {
                page_type,
                // The confidence of the characters the class was read from: the line that
                // named it.
                confidence: line.confidence,
            };
        }
    }
    Detected {
        page_type: UNCLASSIFIED_PAGE_TYPE,
        // Nothing named a type, so what the classification rests on is the page's own text
        // as a whole, and the confidence stated is the confidence that text was read with.
        confidence: page_confidence(lines),
    }
}

/// The confidence a page's own characters were read with: the mean over its lines, weighted
/// by how many characters each contributed.
fn page_confidence(lines: &[LineLayout]) -> f32 {
    let characters: usize = lines.iter().map(|line| line.text.chars().count()).sum();
    if characters == 0 {
        return NO_TEXT_CONFIDENCE;
    }
    let total: f32 = lines
        .iter()
        .map(|line| line.confidence * line.text.chars().count() as f32)
        .sum();
    (total / characters as f32).clamp(0.0, 100.0)
}

/// Each page's number within the document the packet splits into at it: a run of
/// consecutive pages of ONE class is one document, so the count restarts where the class
/// changes.
fn numbered_within_documents(detected: &[Detected]) -> Vec<i32> {
    let mut within = Vec::with_capacity(detected.len());
    let mut opened_at = 0usize;
    for (index, page) in detected.iter().enumerate() {
        if index > 0 && page.page_type != detected[index - 1].page_type {
            opened_at = index;
        }
        within.push(i32::try_from(index - opened_at + 1).unwrap_or(i32::MAX));
    }
    within
}

/// The `LendingDocument` of one page: the labelled key/value pairs that page writes.
///
/// Every field states the TYPE of the lending document it was read from
/// (`LendingField$Type`: "The type of the lending document"), the key as the page writes it
/// and the value it labels, each with the extent and the confidence its own characters were
/// read with. A page that labels nothing carries no field at all: nothing is invented for
/// it.
fn lending_document(page_type: &str, lines: &[LineLayout]) -> LendingDocument {
    let mut fields = Vec::new();
    for line in lines {
        let Some(labelled) = super::labelled_split(line) else {
            continue;
        };
        fields.push(LendingField {
            r#type: Some(page_type.to_string()),
            key_detection: Some(detection(
                &labelled.label_text,
                &super::words_region(line, &labelled.label),
                super::words_confidence(line, &labelled.label),
            )),
            // One labelled line carries one value, read whole from where that value begins
            // to the end of the line.
            value_detections: Some(vec![detection(
                &labelled.value_text,
                &super::words_region(line, &labelled.value),
                super::words_confidence(line, &labelled.value),
            )]),
        });
    }
    LendingDocument {
        lending_fields: Some(fields),
        // No signature is detected on any page, for the reason the module docs give.
        signature_detections: Some(Vec::new()),
    }
}

/// A `LendingDetection` for text that was really read in `region`, with the confidence it
/// was read with.
fn detection(text: &str, region: &Region, confidence: f32) -> LendingDetection {
    LendingDetection {
        text: Some(text.to_string()),
        // `SelectionStatus` is "[t]he selection status of a selection element, such as an
        // option button or check box": a labelled line carries characters rather than a
        // selection element, so none is reported.
        selection_status: None,
        geometry: Some(region.geometry()),
        confidence: Some(confidence),
    }
}

/// A `Prediction` of `value`, stated with the confidence the text it was read from was read
/// with.
fn prediction(value: &str, confidence: f32) -> Prediction {
    Prediction {
        value: Some(value.to_string()),
        confidence: Some(confidence.clamp(0.0, 100.0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a heading is read as the document type it names, however the page spells it,
    /// and a heading the catalog does not name is read as no type at all.
    #[test]
    fn a_heading_names_the_document_type_of_the_catalog() {
        // (the heading as written on the page, the type it names)
        let rows: &[(&str, Option<&str>)] = &[
            ("BANK STATEMENT", Some("BANK_STATEMENT")),
            ("Monthly Bank Statement", Some("BANK_STATEMENT")),
            ("CHECKING ACCOUNT STATEMENT", Some("BANK_STATEMENT")),
            ("Earnings Statement", Some("PAYSLIP")),
            ("pay statement", Some("PAYSLIP")),
            ("W-2", Some("W2")),
            ("Wage and Tax Statement", Some("W2")),
            ("Uniform Residential Loan Application", Some("1003")),
            // Entries the issue cited no example of, from the same catalog.
            ("VERIFICATION OF EMPLOYMENT", Some("1005")),
            ("Promissory Note", Some("MORTGAGE_NOTE")),
            ("UTILITY BILL", Some("UTILITY_BILL")),
            ("INVOICE 7781", Some("INVOICE")),
            ("Check", Some("CHECK")),
            // A word that only CONTAINS a heading states none of them.
            ("CHECKING", None),
            ("Receipts and Payments Ledger", None),
            ("SIMPARITY LEDGER", None),
            ("Account Number: 48213", None),
            ("", None),
        ];
        for (heading, expected) in rows {
            let read = page_type_named(heading);
            assert_eq!(
                read, *expected,
                "case {heading:?}: expected the heading to name {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: a run of consecutive pages of one class is ONE document of the packet, so a
    /// page's number within its document restarts where the class changes, while its number
    /// in the whole submission does not.
    #[test]
    fn a_page_is_numbered_within_the_document_its_run_opened() {
        // (the classes the packet's pages state, the number each page carries within its
        // own document)
        let rows: &[(&[&str], &[i32])] = &[
            (&["UNCLASSIFIED"], &[1]),
            (&["BANK_STATEMENT", "BANK_STATEMENT", "BANK_STATEMENT"], &[1, 2, 3]),
            (&["W2", "PAYSLIP"], &[1, 1]),
            (
                &["BANK_STATEMENT", "BANK_STATEMENT", "W2", "PAYSLIP", "PAYSLIP"],
                &[1, 2, 1, 1, 2],
            ),
            (&[], &[]),
        ];
        for (classes, expected) in rows {
            let detected: Vec<Detected> = classes
                .iter()
                .map(|page_type| Detected {
                    page_type,
                    confidence: NO_TEXT_CONFIDENCE,
                })
                .collect();
            let numbered = numbered_within_documents(&detected);
            assert_eq!(
                numbered, *expected,
                "case {classes:?}: expected the pages numbered {expected:?}, got {numbered:?}"
            );
        }
    }
}
