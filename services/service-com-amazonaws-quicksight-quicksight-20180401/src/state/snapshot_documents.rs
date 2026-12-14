// SPDX-License-Identifier: CC0-1.0

//! The DOCUMENTS a dashboard snapshot job renders, one per file its request asks for.
//!
//! `StartDashboardSnapshotJob` takes one `SnapshotFile` per file group, each naming the
//! sheets of the dashboard it covers and the `SnapshotFileFormatType` it is to be written
//! in. What this module produces is that file: the ONE table the snapshot derives from the
//! dashboard record and the request's own sheet selections, rendered in the format the file
//! names — a PDF document, a CSV file or an Excel workbook — so a caller that fetches a
//! stored snapshot opens a document of the format it asked for rather than bytes shaped like
//! one.
//!
//! Each format is produced by a maintained writer for it (`pdf-writer`, `csv`,
//! `rust_xlsxwriter`) rather than by hand, and the table is the same whichever is asked for:
//! one row per sheet selection, naming the dashboard the snapshot is of, the version it was
//! taken from, the job that took it, and the sheet, the scope and the visuals the request
//! selected. Nothing here reads the store: the record and the version reach it from the
//! handler that recorded the job.

use super::*;
use crate::ops::types::SnapshotFile;

/// The columns of the table every snapshot file carries, in order.
///
/// They are the members the snapshot is derived from: the dashboard and the version it is a
/// snapshot of, the job that took it, and the `SnapshotFileSheetSelection` members the
/// request named (`SheetId`, `SelectionScope`, `VisualIds`) with the selected sheet's own
/// name from the dashboard's definition.
const SNAPSHOT_COLUMNS: &[&str] = &[
    "Dashboard",
    "Dashboard ID",
    "Version",
    "Snapshot job ID",
    "Sheet ID",
    "Sheet name",
    "Selection scope",
    "Visual IDs",
];

/// What a snapshot cell holds for a member the dashboard or the request carries no value
/// for — a sheet declared with no name, a selection that names no visual.
const UNRECORDED: &str = "";

/// The media type a PDF file is stored with.
const PDF_MEDIA_TYPE: &str = "application/pdf";

/// The media type a CSV file is stored with.
const CSV_MEDIA_TYPE: &str = "text/csv";

/// The media type an Excel workbook is stored with: the Office Open XML spreadsheet type
/// `.xlsx` files are served as.
const EXCEL_MEDIA_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

/// The media type a file in a format this module has no writer for is stored with — see
/// [`render_snapshot_file`].
const TEXT_MEDIA_TYPE: &str = "text/plain";

/// The name of the one sheet an Excel-format snapshot holds.
const EXCEL_SHEET_NAME: &str = "Snapshot";

/// What one file of a snapshot is rendered from: the stored dashboard, the version the
/// snapshot is taken from, the job taking it, and the file the request asked for.
pub struct SnapshotFileRendering<'a> {
    pub dashboard: &'a DashboardRecord,
    pub version: &'a DashboardVersionRecord,
    pub snapshot_job_id: &'a str,
    pub file: &'a SnapshotFile,
}

/// One rendered file: the document itself, the media type it is stored with, and the
/// extension its object key ends in.
pub struct RenderedSnapshotDocument {
    pub document: ::bytes::Bytes,
    pub media_type: &'static str,
    pub extension: &'static str,
}

/// The document one requested file of a snapshot job is, in the format that file names.
///
/// A format the model admits that this module has no writer for is written as the table
/// itself, under a media type that says so, rather than labelled as a format it is not: the
/// model's `SnapshotFileFormatType` declares three values today, and a value added upstream
/// is reported rather than silently mis-rendered.
pub fn render_snapshot_file(rendering: &SnapshotFileRendering<'_>) -> RenderedSnapshotDocument {
    let rows = snapshot_rows(rendering);
    match rendering.file.format_type.as_str() {
        SNAPSHOT_FILE_FORMAT_PDF => RenderedSnapshotDocument {
            document: pdf_document(&table_lines(&rows)).into(),
            media_type: PDF_MEDIA_TYPE,
            extension: "pdf",
        },
        SNAPSHOT_FILE_FORMAT_CSV => RenderedSnapshotDocument {
            document: csv_document(&rows).into(),
            media_type: CSV_MEDIA_TYPE,
            extension: "csv",
        },
        SNAPSHOT_FILE_FORMAT_EXCEL => RenderedSnapshotDocument {
            document: excel_document(&rows).into(),
            media_type: EXCEL_MEDIA_TYPE,
            extension: "xlsx",
        },
        _ => RenderedSnapshotDocument {
            document: table_lines(&rows).join("\n").into_bytes().into(),
            media_type: TEXT_MEDIA_TYPE,
            extension: "txt",
        },
    }
}

/// The table one file carries: one row per sheet selection the file names, each row holding
/// [`SNAPSHOT_COLUMNS`] in order.
fn snapshot_rows(rendering: &SnapshotFileRendering<'_>) -> Vec<Vec<String>> {
    let sheets = rendering.version.sheets().unwrap_or_default();
    rendering
        .file
        .sheet_selections
        .iter()
        .map(|selection| {
            let name = sheets
                .iter()
                .find(|sheet| sheet.sheet_id.as_deref() == Some(selection.sheet_id.as_str()))
                .and_then(|sheet| sheet.name.clone())
                .unwrap_or_else(|| UNRECORDED.to_string());
            vec![
                rendering.dashboard.name.clone(),
                rendering.dashboard.dashboard_id.clone(),
                rendering.version.version_number.to_string(),
                rendering.snapshot_job_id.to_string(),
                selection.sheet_id.clone(),
                name,
                selection.selection_scope.clone(),
                selection
                    .visual_ids
                    .as_ref()
                    .map(|ids| ids.join(" "))
                    .unwrap_or_else(|| UNRECORDED.to_string()),
            ]
        })
        .collect()
}

/// The table as the LINES a document shows: the heading row, then one line per row, each
/// one its cells separated by the column separator a reader sees.
fn table_lines(rows: &[Vec<String>]) -> Vec<String> {
    std::iter::once(SNAPSHOT_COLUMNS.join(" | "))
        .chain(rows.iter().map(|row| row.join(" | ")))
        .collect()
}

/// The table as a CSV file, written by the `csv` crate so the quoting and the line endings
/// are the format's own rather than this service's.
fn csv_document(rows: &[Vec<String>]) -> Vec<u8> {
    let mut writer = ::csv::Writer::from_writer(Vec::new());
    // A write into a `Vec` cannot fail on I/O, and every record below holds as many fields
    // as the heading: a failure here would be this module's own bug, so the file it would
    // have carried is reported as the lines instead of panicking in a request.
    let written = writer
        .write_record(SNAPSHOT_COLUMNS)
        .and_then(|()| {
            rows.iter()
                .try_for_each(|row| writer.write_record(row))
        })
        .and_then(|()| writer.flush().map_err(::csv::Error::from));
    if let Err(error) = written {
        ::tracing::warn!(%error, "a snapshot CSV file could not be written");
        return table_lines(rows).join("\n").into_bytes();
    }
    writer.into_inner().unwrap_or_else(|error| {
        ::tracing::warn!(%error, "a snapshot CSV file could not be finished");
        Vec::new()
    })
}

/// The table as an Excel 2007 workbook of one sheet, written by the `rust_xlsxwriter` crate
/// so the bytes really are the format `EXCEL` names.
fn excel_document(rows: &[Vec<String>]) -> Vec<u8> {
    let mut workbook = ::rust_xlsxwriter::Workbook::new();
    let written = write_workbook(&mut workbook, rows).and_then(|()| workbook.save_to_buffer());
    match written {
        Ok(document) => document,
        Err(error) => {
            ::tracing::warn!(%error, "a snapshot workbook could not be written");
            Vec::new()
        }
    }
}

/// Fill `workbook`'s one sheet with the heading row and `rows`.
fn write_workbook(
    workbook: &mut ::rust_xlsxwriter::Workbook,
    rows: &[Vec<String>],
) -> Result<(), ::rust_xlsxwriter::XlsxError> {
    let sheet = workbook.add_worksheet();
    sheet.set_name(EXCEL_SHEET_NAME)?;
    for (column, heading) in SNAPSHOT_COLUMNS.iter().enumerate() {
        sheet.write_string(0, column as u16, *heading)?;
    }
    for (index, row) in rows.iter().enumerate() {
        // Row 0 is the heading, so the first selection is row 1. A file names at most five
        // sheet selections (the model's `SnapshotFileSheetSelectionList`, length 1..5), so
        // the index below is within the sheet's own row space.
        let line = u32::try_from(index + 1).unwrap_or(u32::MAX);
        for (column, value) in row.iter().enumerate() {
            sheet.write_string(line, column as u16, value)?;
        }
    }
    Ok(())
}

/// Point size of the body text of a PDF snapshot, and the baseline-to-baseline distance that
/// goes with it.
const FONT_SIZE: f32 = 11.0;

/// See [`FONT_SIZE`].
const LEADING: f32 = 15.0;

/// The ISO 216 A4 page box in PDF points (1/72 inch).
const PAGE_WIDTH: f32 = 595.28;

/// See [`PAGE_WIDTH`].
const PAGE_HEIGHT: f32 = 841.89;

/// Where the first line of a page sits: the left margin, and the baseline of the top line.
const TEXT_LEFT: f32 = 56.0;

/// See [`TEXT_LEFT`].
const TEXT_TOP: f32 = 785.0;

/// How many lines fit on one page: the body runs from [`TEXT_TOP`] down to the bottom
/// margin, one [`LEADING`] apart.
const LINES_PER_PAGE: usize = 48;

/// The object id of the first page; the fixed objects (the catalog, the page tree and the
/// font) take the ids before it, and each page takes two — itself and its content stream.
const FIRST_PAGE_ID: i32 = 4;

/// A PDF document showing `lines`, one per line, in the Base-14 Helvetica face every PDF
/// reader carries (so nothing is embedded and the document stands alone), broken over as
/// many pages as the lines take.
fn pdf_document(lines: &[String]) -> Vec<u8> {
    use ::pdf_writer::{Finish, Name, Pdf, Rect, Ref};

    let catalog_id = Ref::new(1);
    let page_tree_id = Ref::new(2);
    let font_id = Ref::new(3);
    let font_name = Name(b"F1");
    let page_box = Rect::new(0.0, 0.0, PAGE_WIDTH, PAGE_HEIGHT);

    // A document has at least one page, so a snapshot of a file that selected nothing is
    // still a document a reader opens.
    let pages: Vec<&[String]> = if lines.is_empty() {
        vec![&[]]
    } else {
        lines.chunks(LINES_PER_PAGE).collect()
    };
    let page_ids: Vec<Ref> = (0..pages.len())
        .map(|index| Ref::new(FIRST_PAGE_ID + 2 * index as i32))
        .collect();

    let mut pdf = Pdf::new();
    pdf.catalog(catalog_id).pages(page_tree_id);
    pdf.pages(page_tree_id)
        .kids(page_ids.iter().copied())
        .count(page_ids.len() as i32);
    for (page_id, shown) in page_ids.iter().zip(&pages) {
        let content_id = Ref::new(page_id.get() + 1);
        let mut page = pdf.page(*page_id);
        page.parent(page_tree_id);
        page.media_box(page_box);
        page.contents(content_id);
        page.resources().fonts().pair(font_name, font_id);
        page.finish();
        pdf.stream(content_id, &page_content(shown, font_name));
    }
    pdf.type1_font(font_id).base_font(Name(b"Helvetica"));
    pdf.finish()
}

/// One page's content stream: `lines` set from the top margin down, one [`LEADING`] apart.
fn page_content(lines: &[String], font_name: ::pdf_writer::Name<'_>) -> ::pdf_writer::Buf {
    use ::pdf_writer::{Content, Str};

    let mut content = Content::new();
    content.begin_text();
    content.set_font(font_name, FONT_SIZE);
    // The first move is from the page origin to the top-left text start; every later one
    // steps down one line.
    content.next_line(TEXT_LEFT, TEXT_TOP);
    for line in lines {
        content.show(Str(&shown(line)));
        content.next_line(0.0, -LEADING);
    }
    content.end_text();
    content.finish()
}

/// One line as the page can SHOW it.
///
/// The Base-14 face the document names is encoded one byte per glyph, so a character outside
/// printable US-ASCII has no glyph in it; such a character is shown as `?` rather than
/// written as a byte that would render as an unrelated glyph. Every value a snapshot derives
/// from stored state is readable this way, and a dashboard or sheet name carrying anything
/// else still produces a document a reader opens.
fn shown(line: &str) -> Vec<u8> {
    line.chars()
        .map(|character| match character {
            ' '..='~' => character as u8,
            _ => b'?',
        })
        .collect()
}
