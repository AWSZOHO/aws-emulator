// SPDX-License-Identifier: CC0-1.0

//! WHERE the characters a PDF page STATES sit on that page.
//!
//! A page of a text-bearing PDF carries its characters itself, and it carries WHERE each of
//! them is drawn with them: a text object states the matrix that maps the glyph onto the page,
//! the size the face is set at and the advance every glyph takes
//! (`super::read_pages` parses all three through `pdf-extract`). So a block derived from such
//! a page has a position to report that was read off the document, exactly as a block of a
//! page read off PIXELS reports the extent of the ink it was measured over
//! (`super::super::ocr`):
//!
//! * `Geometry$BoundingBox` is "an axis-aligned coarse representation of the location of the
//!   recognized item on the document page", whose Left/Top/Width/Height are "a ratio of
//!   overall document page" width and height with the upper-left corner of the page as the
//!   origin — so a glyph's box is its own place on the page's own `/MediaBox`, as a fraction
//!   of that box;
//! * a `WORD` is "one or more ISO basic Latin script characters that aren't separated by
//!   spaces" and a `LINE` "a string of space-delimited, contiguous words", so a word's box
//!   is the box around the glyphs of exactly that word and a line's the box around its words.
//!
//! What the document states and what it does not: the glyph's ORIGIN, its ADVANCE and the SIZE
//! the face is set at are all stated by the page, so the horizontal extent of a word and the
//! baseline every line sits on are the document's own numbers. How far a glyph reaches ABOVE
//! and BELOW that baseline is a property of the FACE, whose metrics a PDF only carries for an
//! embedded font — so the vertical extent is taken as the standard typographic share of the
//! stated size ([`ASCENT_SHARE`], [`DESCENT_SHARE`]), which is what makes the box the "coarse
//! representation" the member is documented as.
//!
//! Nothing here reconstructs the page's text: the characters, the words and the lines are the
//! ones the parse already reported (`super::page_text`), and this only says where each of them
//! was drawn. The two readings are CHECKED against each other character for character
//! ([`measured_lines`]), and a page whose glyph stream does not spell the text that was
//! extracted from it is reported with no measurement at all rather than with boxes that might
//! belong to other characters — such a page's blocks are then laid out as an unmeasured
//! document's are.

use crate::state::ocr::{Marks, MeasuredLine, MeasuredWord, Rect};

use super::STATED_TEXT_CONFIDENCE;

/// How far above the baseline a glyph of a face set at one point reaches, as a share of that
/// size.
///
/// NOT an AWS value and not a value the document states: a PDF carries the face's own ascent
/// only for an embedded font, so the vertical extent of a glyph set in one of the standard
/// faces is taken as the share of its size a Latin face's ascender occupies. It is what makes
/// a box the documented "coarse representation" of where the item is rather than an outline of
/// its ink; the HORIZONTAL extent and the baseline are the document's own numbers.
const ASCENT_SHARE: f64 = 0.75;

/// How far below the baseline such a glyph reaches, as a share of its size. See
/// [`ASCENT_SHARE`].
const DESCENT_SHARE: f64 = 0.25;

/// The most glyphs one page's measurement holds.
///
/// NOT an AWS limit: a page of a caller-supplied document can show as many glyphs as its
/// content stream has room for, and each one recorded here costs memory beside the text the
/// parse is already bounded by (`super::MAX_PDF_TEXT_BYTES`). Past it the page is reported with
/// no measurement rather than with part of one, so the work one request can cause stays bounded
/// by this constant.
const MAX_GLYPHS_PER_PAGE: usize = 1 << 20;

/// One glyph a page stated: the character it spells and the box it covers on the page, as
/// fractions of the page's own width and height.
#[derive(Debug, Clone)]
pub(super) struct Glyph {
    character: char,
    rect: Rect,
}

/// The page extent the glyphs of a page are measured against: its `/MediaBox`, in PDF points.
#[derive(Debug, Clone, Copy)]
struct PageBox {
    /// The box's left edge, which a glyph's own x is measured from.
    left: f64,
    /// The box's TOP edge, in the page's own upward-running coordinates: a glyph's y is
    /// measured DOWN from it, because `BoundingBox`'s own origin is "the upper-left corner of
    /// the image".
    top_edge: f64,
    width: f64,
    height: f64,
}

/// An `OutputDev` that passes every call on to the one that renders the page's TEXT and
/// records where each glyph was drawn as it goes.
///
/// Wrapping rather than replacing: the text a page is read as stays exactly the text
/// `pdf-extract`'s own plain-text rendering produces, so this adds a measurement and changes no
/// reading.
pub(super) struct Measuring<D> {
    inner: D,
    page: Option<PageBox>,
    glyphs: Vec<Glyph>,
    /// Set once the page showed more glyphs than [`MAX_GLYPHS_PER_PAGE`], which abandons the
    /// measurement of that page.
    overflowed: bool,
}

impl<D> Measuring<D> {
    /// A measuring output around `inner`.
    pub(super) fn new(inner: D) -> Self {
        Self {
            inner,
            page: None,
            glyphs: Vec::new(),
            overflowed: false,
        }
    }

    /// The glyphs of the page just rendered, which this then holds none of.
    ///
    /// `None` for a page whose glyphs were not all recorded — one showing more of them than
    /// the ceiling, or one no page box was stated for — so nothing partial is ever reported.
    pub(super) fn take_page(&mut self) -> Option<Vec<Glyph>> {
        let glyphs = ::std::mem::take(&mut self.glyphs);
        let overflowed = ::std::mem::replace(&mut self.overflowed, false);
        let had_page = self.page.take().is_some();
        (!overflowed && had_page).then_some(glyphs)
    }
}

impl<D: ::pdf_extract::OutputDev> ::pdf_extract::OutputDev for Measuring<D> {
    fn begin_page(
        &mut self,
        page_num: u32,
        media_box: &::pdf_extract::MediaBox,
        art_box: Option<(f64, f64, f64, f64)>,
    ) -> Result<(), ::pdf_extract::OutputError> {
        self.glyphs.clear();
        self.overflowed = false;
        let (width, height) = (
            media_box.urx - media_box.llx,
            media_box.ury - media_box.lly,
        );
        self.page = (width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0)
            .then_some(PageBox {
                left: media_box.llx,
                top_edge: media_box.ury,
                width,
                height,
            });
        self.inner.begin_page(page_num, media_box, art_box)
    }

    fn end_page(&mut self) -> Result<(), ::pdf_extract::OutputError> {
        self.inner.end_page()
    }

    fn output_character(
        &mut self,
        trm: &::pdf_extract::Transform,
        width: f64,
        spacing: f64,
        font_size: f64,
        character: &str,
    ) -> Result<(), ::pdf_extract::OutputError> {
        if let Some(page) = self.page {
            self.record(page, trm, width, font_size, character);
        }
        self.inner
            .output_character(trm, width, spacing, font_size, character)
    }

    fn begin_word(&mut self) -> Result<(), ::pdf_extract::OutputError> {
        self.inner.begin_word()
    }

    fn end_word(&mut self) -> Result<(), ::pdf_extract::OutputError> {
        self.inner.end_word()
    }

    fn end_line(&mut self) -> Result<(), ::pdf_extract::OutputError> {
        self.inner.end_line()
    }
}

impl<D> Measuring<D> {
    /// Record where `character` was drawn, from the matrix the page states for it.
    ///
    /// The glyph's origin is that matrix's own translation and the size the face is set at is
    /// the size it scales, both in the page's own points; the advance the page states for the
    /// glyph carries the box to its right edge. A string of several characters is one glyph
    /// run the face draws as a unit, so its advance is divided between them evenly — the
    /// document states one advance for the run and no finer position inside it.
    ///
    /// A glyph that spells WHITESPACE is recorded as none: a space is what separates the words
    /// a block layer reports, so it is no part of any of them, and the page's words are matched
    /// against the glyphs that spell them ([`measured_lines`]).
    fn record(
        &mut self,
        page: PageBox,
        trm: &::pdf_extract::Transform,
        width: f64,
        font_size: f64,
        character: &str,
    ) {
        let characters = character.chars().count();
        if characters == 0 {
            return;
        }
        if self.glyphs.len().saturating_add(characters) > MAX_GLYPHS_PER_PAGE {
            self.overflowed = true;
            return;
        }
        // The size the face is really set at on the page: the matrix scales the size the text
        // object states, and what it does to an area is the absolute value of its determinant,
        // so the size it sets a glyph at is that scale's square root.
        let area_scale = (trm.m11 * trm.m22 - trm.m12 * trm.m21).abs();
        let size = area_scale.sqrt() * font_size;
        let advance = width * size;
        let (x0, baseline) = (trm.m31, trm.m32);
        // A glyph of no size, or one the matrix places nowhere, is no measurement: a box of no
        // extent describes no place on the page, so the page reports none rather than one.
        //
        // Neither is a glyph the matrix TURNS or SKEWS. The boxes below are laid out along the
        // page's own rows — one advance across, the face's ascender and descender down — which
        // is where a text object square with the page draws its glyphs and nowhere else. A
        // turned text object draws them along a direction of its own, so a box laid out this way
        // would describe a place on the page the page does not put them, which is the very
        // defect the measurement exists to answer. Such a page reports no measurement at all and
        // its blocks are laid out as an unmeasured document's are.
        let turned = trm.m12 != 0.0 || trm.m21 != 0.0 || trm.m11 < 0.0 || trm.m22 < 0.0;
        if !(size.is_finite() && advance.is_finite() && x0.is_finite() && baseline.is_finite())
            || size <= 0.0
            || turned
        {
            self.overflowed = true;
            return;
        }
        let step = advance / characters as f64;
        for (index, glyph) in character.chars().enumerate() {
            if glyph.is_whitespace() || glyph.is_control() {
                continue;
            }
            let rect = fraction_of(
                page,
                x0 + step * index as f64,
                baseline - DESCENT_SHARE * size,
                step,
                (ASCENT_SHARE + DESCENT_SHARE) * size,
            );
            self.glyphs.push(Glyph {
                character: glyph,
                rect,
            });
        }
    }
}

/// A rectangle of the page, stated in the page's own points with its y running UP from the
/// bottom of the page box, as the page-relative fractions `BoundingBox` and `Point` are
/// expressed in — whose own origin is the page's upper-left corner.
fn fraction_of(page: PageBox, left: f64, bottom: f64, width: f64, height: f64) -> Rect {
    let across = |value: f64| ((value - page.left) / page.width).clamp(0.0, 1.0) as f32;
    let down = |value: f64| ((page.top_edge - value) / page.height).clamp(0.0, 1.0) as f32;
    let (x0, x1) = (across(left), across(left + width.max(0.0)));
    let (y0, y1) = (down(bottom + height.max(0.0)), down(bottom));
    Rect {
        left: x0,
        top: y0,
        width: x1 - x0,
        height: y1 - y0,
    }
}

/// WHERE each line and each word of `text` was drawn, from the glyphs the page stated.
///
/// `text` is the page's text as the parse reported it (`super::page_text`): its lines in
/// reading order, each the page's words separated by one space. Those words are made of the
/// very glyphs recorded here, in the very order they were drawn, so the two readings are
/// matched character for character — and a page where they do not match, or one whose glyph
/// stream ran out or ran on, is reported with NO measurement (`None`) rather than with boxes
/// that might belong to other characters.
pub(super) fn measured_lines(text: &str, glyphs: &[Glyph]) -> Option<Vec<MeasuredLine>> {
    let mut at = 0usize;
    let mut lines: Vec<MeasuredLine> = Vec::new();
    for line in text.lines() {
        // The lines a block layer lays out are the page's non-blank ones, in this order.
        if line.trim().is_empty() {
            continue;
        }
        let mut words: Vec<MeasuredWord> = Vec::new();
        for word in line.split_whitespace() {
            let mut rects: Vec<Rect> = Vec::new();
            for character in word.chars() {
                let glyph = glyphs.get(at)?;
                if glyph.character != character {
                    return None;
                }
                rects.push(glyph.rect.clone());
                at += 1;
            }
            words.push(MeasuredWord {
                marks: Marks::of_rect(Rect::enclosing(&rects)?),
                confidence: STATED_TEXT_CONFIDENCE,
            });
        }
        if words.is_empty() {
            return None;
        }
        lines.push(MeasuredLine {
            confidence: STATED_TEXT_CONFIDENCE,
            words,
        });
    }
    (at == glyphs.len()).then_some(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A4 in PDF points, the page box the suites write their documents with.
    const A4: PageBox = PageBox {
        left: 0.0,
        top_edge: 841.89,
        width: 595.28,
        height: 841.89,
    };

    /// A glyph of `character` standing on the baseline `bottom` points up from the bottom of
    /// the page box, which is how a page states one.
    fn glyph(character: char, left: f64, bottom: f64, width: f64, height: f64) -> Glyph {
        Glyph {
            character,
            rect: fraction_of(A4, left, bottom, width, height),
        }
    }

    /// The glyphs of a word laid out side by side from `left`, each `step` points wide.
    fn word(text: &str, left: f64, bottom: f64, step: f64) -> Vec<Glyph> {
        text.chars()
            .enumerate()
            .map(|(index, character)| {
                glyph(character, left + step * index as f64, bottom, step, 12.0)
            })
            .collect()
    }

    /// A word's box is the box around exactly its own glyphs, and a line's the box around its
    /// words: the boxes come from where the page drew them, so a word further across the page
    /// is reported further across it.
    #[test]
    fn a_line_is_measured_over_the_glyphs_its_words_were_drawn_with() {
        let mut glyphs = word("TOTAL", 56.0, 50.0, 7.0);
        glyphs.extend(word("1250.00", 140.0, 50.0, 7.0));
        let lines =
            measured_lines("TOTAL 1250.00", &glyphs).expect("the glyphs spell the page's text");
        let [line] = lines.as_slice() else {
            panic!("one line of text is one measured line, got {lines:?}");
        };
        let [first, second] = line.words.as_slice() else {
            panic!("a line of two words is measured as two, got {:?}", line.words);
        };
        let left_of = |word: &MeasuredWord| f64::from(word.marks.rect.left) * A4.width;
        let right_of = |word: &MeasuredWord| {
            f64::from(word.marks.rect.left + word.marks.rect.width) * A4.width
        };
        assert!(
            (left_of(first) - 56.0).abs() < 0.5 && (right_of(first) - 91.0).abs() < 0.5,
            "case {:?}: the word is measured where the page drew it (56..91 points), got \
             {:?}..{:?}",
            "TOTAL",
            left_of(first),
            right_of(first)
        );
        assert!(
            (left_of(second) - 140.0).abs() < 0.5 && (right_of(second) - 189.0).abs() < 0.5,
            "case {:?}: the word is measured where the page drew it (140..189 points), got \
             {:?}..{:?}",
            "1250.00",
            left_of(second),
            right_of(second)
        );
    }

    /// A page whose glyph stream does not spell the text extracted from it has no measurement
    /// to give: the alternative is boxes that belong to other characters.
    #[test]
    fn a_glyph_stream_that_does_not_spell_the_text_is_no_measurement() {
        let cases: &[(&str, &str)] = &[
            ("a glyph the text does not carry", "TOTAL"),
            ("a character the glyphs do not spell", "TOTALS 1"),
            ("nothing drawn at all", ""),
        ];
        let glyphs = word("TOTALS", 56.0, 50.0, 7.0);
        for (case, text) in cases.iter().copied() {
            let measured = measured_lines(text, &glyphs);
            assert!(
                measured.is_none(),
                "case {case:?}: the text {text:?} is not what the glyphs spell, so the page \
                 reports no measurement, got {measured:?}"
            );
        }
    }

    /// A page that STATES its characters states where each of them sits, so reading a written
    /// document establishes a measurement for its text.
    ///
    /// Written here with `pdf-writer`, at positions this test chooses, so what is asserted is
    /// where the document really put its text.
    #[test]
    fn a_written_page_is_read_with_the_geometry_it_states() {
        use pdf_writer::{Content, Finish, Name, Pdf, Rect as PdfRect, Ref, Str};

        let (catalog, tree, font, page, stream) = (
            Ref::new(1),
            Ref::new(2),
            Ref::new(3),
            Ref::new(4),
            Ref::new(5),
        );
        let face = Name(b"F1");
        let mut pdf = Pdf::new();
        pdf.catalog(catalog).pages(tree);
        pdf.pages(tree).kids([page]).count(1);
        let mut content = Content::new();
        content.begin_text();
        content.set_font(face, 12.0);
        content.set_leading(16.0);
        content.next_line(120.0, 841.89 - 120.0);
        content.show(Str(b"TOTAL 1250.00"));
        content.end_text();
        let content = content.finish();
        let mut written = pdf.page(page);
        written.parent(tree);
        written.media_box(PdfRect::new(0.0, 0.0, 595.28, 841.89));
        written.contents(stream);
        written.resources().fonts().pair(face, font);
        written.finish();
        pdf.stream(stream, &content);
        pdf.type1_font(font).base_font(Name(b"Helvetica"));
        let bytes = pdf.finish();

        let pages = super::super::read_pages(&bytes, 1).expect("the written document is readable");
        let [read] = pages.as_slice() else {
            panic!("one written page is read as one page, got {pages:?}");
        };
        let measured = read
            .stated
            .as_ref()
            .unwrap_or_else(|| panic!("the page states where its text sits, got {read:?}"));
        let [line] = measured.as_slice() else {
            panic!("one line of stated text is one measured line, got {measured:?}");
        };
        assert_eq!(
            line.words.len(),
            2,
            "a line of two words is measured as two, got {:?}",
            line.words
        );
        let first = &line.words[0].marks.rect;
        assert!(
            (f64::from(first.left) * 595.28 - 120.0).abs() < 2.0,
            "the first word was set 120 points in from the left of the page, got {first:?}"
        );
        assert!(
            (f64::from(first.top + first.height) * 841.89 - 120.0).abs() < 4.0,
            "the first word stands on the baseline 120 points below the top of the page, got \
             {first:?}"
        );
    }
}
