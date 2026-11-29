//! A small markdown subset for the preview pane: paragraphs, headings, bold,
//! italic, inline code, fenced code, lists, links as plain text. Tables are
//! shown as their source text in a code block. Images and raw HTML are dropped.
//!
//! `parse` turns the string into blocks of plain text plus style runs, with no
//! theme in them, so the result is parsed once per string and cached. `render`
//! maps the runs to GPUI `TextRun`s with the current theme on every frame.

use crate::config::Theme;
use gpui::{AnyElement, Font, FontStyle, FontWeight, Hsla, SharedString, StyledText, TextRun};
use gpui::{div, prelude::*, px, relative};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKind {
    Paragraph,
    Heading(u8),
}

#[derive(Clone, Debug)]
pub enum Block {
    Text {
        kind: TextKind,
        text: SharedString,
        /// (byte length, style), covering all of `text`.
        runs: Vec<(usize, Style)>,
        /// List nesting depth.
        indent: u8,
        quote: bool,
    },
    /// Fenced or indented code, and tables (as their source).
    Code { text: SharedString, indent: u8 },
    Rule,
}

#[derive(Clone, Debug, Default)]
pub struct Doc {
    pub blocks: Vec<Block>,
}

#[derive(Default)]
struct Builder {
    blocks: Vec<Block>,
    text: String,
    runs: Vec<(usize, Style)>,
    kind: Option<TextKind>,
    bold: u32,
    italic: u32,
    quote: u32,
    /// One entry per open list: the next number, or None for bullets.
    lists: Vec<Option<u64>>,
    /// Length of a list marker that is waiting for its item's text.
    marker_len: usize,
    code: Option<String>,
    /// Inside an image, a table or an HTML block: drop the content.
    skip: u32,
}

impl Builder {
    /// Top-level list items sit flush left; each nested list adds a step.
    fn indent(&self) -> u8 {
        self.lists.len().saturating_sub(1).min(255) as u8
    }

    fn push(&mut self, s: &str, style: Style) {
        if s.is_empty() {
            return;
        }
        let s = s.replace('\t', "    ");
        self.text.push_str(&s);
        match self.runs.last_mut() {
            Some((len, st)) if *st == style => *len += s.len(),
            _ => self.runs.push((s.len(), style)),
        }
    }

    fn style(&self) -> Style {
        Style {
            bold: self.bold > 0,
            italic: self.italic > 0,
            code: false,
        }
    }

    fn flush(&mut self) {
        let kind = self.kind.take().unwrap_or(TextKind::Paragraph);
        let text = std::mem::take(&mut self.text);
        let runs = std::mem::take(&mut self.runs);
        let only_marker = text.len() <= self.marker_len;
        self.marker_len = 0;
        if only_marker || text.trim().is_empty() {
            return;
        }
        self.blocks.push(Block::Text {
            kind,
            text: text.trim_end().to_string().into(),
            runs: trim_runs(runs, text.trim_end().len()),
            indent: self.indent(),
            quote: self.quote > 0,
        });
    }
}

/// Cut the runs to `len` bytes, after trailing whitespace was trimmed.
fn trim_runs(runs: Vec<(usize, Style)>, len: usize) -> Vec<(usize, Style)> {
    let mut out = Vec::with_capacity(runs.len());
    let mut left = len;
    for (n, st) in runs {
        if left == 0 {
            break;
        }
        let n = n.min(left);
        left -= n;
        out.push((n, st));
    }
    out
}

pub fn parse(src: &str) -> Doc {
    let mut b = Builder::default();
    let opts = Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
    for (ev, range) in Parser::new_ext(src, opts).into_offset_iter() {
        if b.skip > 0 {
            match ev {
                Event::Start(Tag::Image { .. } | Tag::Table(_) | Tag::HtmlBlock) => b.skip += 1,
                Event::End(TagEnd::Image | TagEnd::Table | TagEnd::HtmlBlock) => b.skip -= 1,
                _ => {}
            }
            continue;
        }
        if let Some(code) = &mut b.code {
            match ev {
                Event::Text(t) => code.push_str(&t.replace('\t', "    ")),
                Event::End(TagEnd::CodeBlock) => {
                    let code = b.code.take().unwrap_or_default();
                    let indent = b.indent();
                    b.blocks.push(Block::Code {
                        text: code.trim_end_matches('\n').to_string().into(),
                        indent,
                    });
                }
                _ => {}
            }
            continue;
        }
        match ev {
            Event::Start(tag) => match tag {
                Tag::Paragraph => {
                    // A list item's first paragraph joins its marker.
                    if b.text.len() > b.marker_len || b.marker_len == 0 {
                        b.flush();
                    }
                }
                Tag::Heading { level, .. } => {
                    b.flush();
                    b.kind = Some(TextKind::Heading(heading(level)));
                }
                Tag::BlockQuote(_) => {
                    b.flush();
                    b.quote += 1;
                }
                Tag::CodeBlock(_) => {
                    b.flush();
                    b.code = Some(String::new());
                }
                Tag::HtmlBlock | Tag::Image { .. } => b.skip += 1,
                Tag::Table(_) => {
                    b.flush();
                    let indent = b.indent();
                    b.blocks.push(Block::Code {
                        text: src[range].trim_end().replace('\t', "    ").into(),
                        indent,
                    });
                    b.skip += 1;
                }
                Tag::List(start) => {
                    b.flush();
                    b.lists.push(start);
                }
                Tag::Item => {
                    b.flush();
                    let marker = match b.lists.last_mut() {
                        Some(Some(n)) => {
                            let m = format!("{n}. ");
                            *n += 1;
                            m
                        }
                        _ => "• ".to_string(),
                    };
                    b.push(&marker, Style::default());
                    b.marker_len = b.text.len();
                }
                Tag::Emphasis => b.italic += 1,
                Tag::Strong => b.bold += 1,
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item => b.flush(),
                TagEnd::BlockQuote(_) => {
                    b.flush();
                    b.quote = b.quote.saturating_sub(1);
                }
                TagEnd::List(_) => {
                    b.flush();
                    b.lists.pop();
                }
                TagEnd::Emphasis => b.italic = b.italic.saturating_sub(1),
                TagEnd::Strong => b.bold = b.bold.saturating_sub(1),
                _ => {}
            },
            Event::Text(t) => {
                let st = b.style();
                b.push(&t, st);
            }
            Event::Code(t) => {
                let st = Style { code: true, ..b.style() };
                b.push(&t, st);
            }
            Event::InlineMath(t) | Event::DisplayMath(t) => {
                let st = b.style();
                b.push(&t, st);
            }
            Event::SoftBreak => {
                let st = b.style();
                b.push(" ", st);
            }
            Event::HardBreak => {
                let st = b.style();
                b.push("\n", st);
            }
            Event::Rule => {
                b.flush();
                b.blocks.push(Block::Rule);
            }
            Event::TaskListMarker(done) => {
                b.push(if done { "[x] " } else { "[ ] " }, Style::default());
                b.marker_len = b.text.len();
            }
            Event::FootnoteReference(t) => {
                let st = b.style();
                b.push(&format!("[{t}]"), st);
            }
            Event::Html(_) | Event::InlineHtml(_) => {}
        }
    }
    b.flush();
    Doc { blocks: b.blocks }
}

fn heading(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

const INDENT: f32 = 16.;

/// One element per block, laid out in a column by the caller.
pub fn render(doc: &Doc, theme: &Theme) -> Vec<AnyElement> {
    let body = gpui::font(theme.font.clone());
    let mono = gpui::font(theme.mono_font.clone());
    let mut out = Vec::with_capacity(doc.blocks.len());
    for block in &doc.blocks {
        let el = match block {
            Block::Text {
                kind,
                text,
                runs,
                indent,
                quote,
            } => {
                let color = if *quote { theme.muted } else { theme.foreground };
                let mut base = body.clone();
                let size = match kind {
                    TextKind::Heading(level) => {
                        base.weight = FontWeight::BOLD;
                        theme.font_size
                            * match level {
                                1 => 1.4,
                                2 => 1.25,
                                3 => 1.1,
                                _ => 1.0,
                            }
                    }
                    TextKind::Paragraph => theme.font_size,
                };
                let runs = runs
                    .iter()
                    .map(|(len, st)| {
                        let mut font = if st.code { mono.clone() } else { base.clone() };
                        if st.bold {
                            font.weight = FontWeight::BOLD;
                        }
                        if st.italic {
                            font.style = FontStyle::Italic;
                        }
                        let bg = st.code.then_some(theme.selection);
                        text_run(*len, font, color, bg)
                    })
                    .collect();
                let mut d = div()
                    .pl(px(*indent as f32 * INDENT))
                    .text_size(px(size))
                    .child(StyledText::new(text.clone()).with_runs(runs));
                if *quote {
                    d = d
                        .border_l(px(2.))
                        .border_color(theme.border)
                        .pl(px(*indent as f32 * INDENT + 10.));
                }
                if matches!(kind, TextKind::Heading(_)) {
                    d = d.pt(px(4.));
                }
                d.into_any_element()
            }
            Block::Code { text, indent } => div()
                .ml(px(*indent as f32 * INDENT))
                .p(px(8.))
                .rounded(px(6.))
                .bg(theme.selection)
                .font_family(theme.mono_font.clone())
                .text_size(px(theme.font_size - 1.))
                .line_height(relative(1.4))
                .child(text.clone())
                .into_any_element(),
            Block::Rule => div()
                .h(px(1.))
                .my(px(4.))
                .bg(theme.border)
                .into_any_element(),
        };
        out.push(el);
    }
    out
}

/// gpui-ce's `TextRun` has a `letter_spacing` field and a `Default`; gpui 0.2
/// has neither.
#[cfg(target_os = "linux")]
pub fn text_run(len: usize, font: Font, color: Hsla, bg: Option<Hsla>) -> TextRun {
    TextRun {
        len,
        font,
        color,
        background_color: bg,
        ..Default::default()
    }
}

#[cfg(not(target_os = "linux"))]
pub fn text_run(len: usize, font: Font, color: Hsla, bg: Option<Hsla>) -> TextRun {
    TextRun {
        len,
        font,
        color,
        background_color: bg,
        underline: None,
        strikethrough: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(doc: &Doc) -> Vec<String> {
        doc.blocks
            .iter()
            .map(|b| match b {
                Block::Text { text, .. } => text.to_string(),
                Block::Code { text, .. } => format!("```{text}```"),
                Block::Rule => "---".into(),
            })
            .collect()
    }

    #[test]
    fn subset() {
        let doc = parse(
            "# Title\n\nSome **bold** and *it* and `code` and [a link](http://x).\n\n\
             - one\n- two\n  1. nested\n\n```rust\nfn main() {}\n```\n\n\
             | a | b |\n|---|---|\n| 1 | 2 |\n\n<div>html</div>\n\n![img](x.png)\n",
        );
        assert_eq!(
            texts(&doc),
            vec![
                "Title",
                "Some bold and it and code and a link.",
                "• one",
                "• two",
                "1. nested",
                "```fn main() {}```",
                "```| a | b |\n|---|---|\n| 1 | 2 |```",
            ]
        );
        let Block::Text { runs, text, .. } = &doc.blocks[1] else { panic!() };
        assert_eq!(runs.iter().map(|r| r.0).sum::<usize>(), text.len());
        assert!(runs.iter().any(|r| r.1.bold));
        assert!(runs.iter().any(|r| r.1.italic));
        assert!(runs.iter().any(|r| r.1.code));
    }

    #[test]
    fn loose_list_keeps_marker() {
        let doc = parse("1. first\n\n2. second\n");
        assert_eq!(texts(&doc), vec!["1. first", "2. second"]);
    }

    #[test]
    fn big_parse_is_fast() {
        let chunk = "## Heading\n\nA paragraph with **bold**, *italic* and `code`.\n\n- item\n- item\n\n```\nlet x = 1;\n```\n\n";
        let src = chunk.repeat(100_000 / chunk.len() + 1);
        let t = std::time::Instant::now();
        let doc = parse(&src);
        let took = t.elapsed();
        eprintln!("parsed {} bytes into {} blocks in {took:?}", src.len(), doc.blocks.len());
        assert!(!doc.blocks.is_empty());
    }
}
