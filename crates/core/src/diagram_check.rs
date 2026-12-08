//! The diagram checks that still find something after `sanitize`: document completeness, CSS
//! references, the accessible-SVG contract, viewBox extent and text fit. Ported from
//! diagram-design's `scripts/self_check.py` at the commit in `diagram-design/UPSTREAM` (MIT, see
//! `diagram-design/LICENSE`); its unsafe-markup, reference, script and motion checks are left out
//! because `sanitize` already strips everything they look for.
//!
//! Like the script, it reads the document as a stream of tags (the html5ever tokenizer standing
//! in for Python's `HTMLParser`), not as a tree, so the messages match upstream's.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use html5ever::tokenizer::{
    states::RawKind, BufferQueue, CharacterTokens, EndTag, NullCharacterToken, StartTag, TagToken, Token, TokenSink,
    TokenSinkResult, Tokenizer, TokenizerOpts,
};
use regex::Regex;
use unicode_width::UnicodeWidthChar;

const VIEWBOX_TOLERANCE: f64 = 2.0;
// Width budget from references/style-guide.md: em per character by face; wide and full-width
// characters cost 1em.
const SANS_ADVANCE: f64 = 0.60;
const MONO_ADVANCE: f64 = 0.62;
const WIDE_ADVANCE: f64 = 1.0;
const TEXT_FIT_PROPERTIES: [&str; 4] = ["font-size", "font-family", "text-anchor", "letter-spacing"];
// Weight and style move real glyph widths, but the budget already averages over them.
const TEXT_FIT_IGNORED: [&str; 2] = ["font-weight", "font-style"];
const PAINT_PROPERTIES: [&str; 6] = ["fill", "stroke", "stroke-width", "fill-opacity", "stroke-opacity", "opacity"];
// Bidi, vertical and preserved-space text lays out in ways the left-to-right budget can't place.
const TEXT_LAYOUT_PROPERTIES: [&str; 5] = ["direction", "unicode-bidi", "writing-mode", "white-space", "xml:space"];
// Half a narrow glyph: a smaller overshoot is budget error on a label that draws inside its box.
const TEXT_FIT_TOLERANCE_EM: f64 = 0.3;
const CSS_REFERENCE_ATTRS: [&str; 11] =
    ["style", "fill", "stroke", "filter", "clip-path", "mask", "marker", "marker-start", "marker-mid", "marker-end", "cursor"];
// Container elements whose end tag HTML requires, so an unmatched count is real damage.
const PAIRED_CONTAINER_TAGS: [&str; 20] = [
    "title", "desc", "div", "section", "main", "article", "header", "footer", "figure", "figcaption", "svg", "g", "defs",
    "pattern", "marker", "style", "script", "span", "text", "tspan",
];
// Their children are not painted where they are declared, or use another coordinate system.
const UNPAINTED_TAGS: [&str; 8] = ["defs", "symbol", "marker", "pattern", "clippath", "mask", "foreignobject", "svg"];
// CSS that can move, hide or clip an element, so its painted position is not its attributes.
const UNSTATIC_CSS_PROPERTIES: [&str; 15] =
    ["transform", "translate", "rotate", "scale", "display", "visibility", "x", "y", "cx", "cy", "r", "rx", "ry", "width", "height"];
const UNSTATIC_CSS_PREFIXES: [&str; 4] = ["animation", "offset", "clip", "mask"];

// ASCII digits only: Python's float() also reads other scripts' digits, which no diagram uses.
const NUM: &str = r"[-+]?(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:[eE][-+]?[0-9]+)?";

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap()
}

static SVG_NUMBER: LazyLock<Regex> = LazyLock::new(|| re(NUM));
static SVG_PLAIN_NUMBER: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"^\s*{NUM}\s*$")));
static TRANSLATE: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"^\s*translate\(\s*({NUM})(?:[\s,]+({NUM}))?\s*\)\s*$")));
static CSS_ESCAPE: LazyLock<Regex> = LazyLock::new(|| re(r"(?s)\\(?:([0-9a-fA-F]{1,6})[ \t\r\n\f]?|(.))"));
static CSS_IMPORT: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)@import\b"));
static CSS_URL: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)url\(\s*([^)]+?)\s*\)"));
static CSS_IMAGE_SET: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)(?:-webkit-)?image-set\s*\("));
static CSS_REMOTE: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)(?:https?:)?//"));
static STYLE_ELEMENT: LazyLock<Regex> = LazyLock::new(|| re(r"(?is)<style\b[^>]*>(.*?)</style\s*>"));
static CSS_COMMENT: LazyLock<Regex> = LazyLock::new(|| re(r"(?s)/\*.*?\*/"));
static CSS_KEYFRAMES: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?i)@(?:-[a-z]+-)?keyframes[^{]*\{(?:[^{}]*\{[^{}]*\})*[^{}]*\}"));
static CSS_RULE: LazyLock<Regex> = LazyLock::new(|| re(r"([^{}]+)\{([^{}]*)\}"));
static CSS_STRING: LazyLock<Regex> = LazyLock::new(|| re(r#""[^"]*"|'[^']*'"#));
static CSS_PARENS: LazyLock<Regex> = LazyLock::new(|| re(r"\([^()]*\)"));
static CSS_COMBINATOR: LazyLock<Regex> = LazyLock::new(|| re(r"\s*[>+~]\s*|\s+"));
static CSS_TAG: LazyLock<Regex> = LazyLock::new(|| re(r"^[a-zA-Z][\w-]*"));
static CSS_CLASS: LazyLock<Regex> = LazyLock::new(|| re(r"\.([\w-]+)"));
static CSS_ID: LazyLock<Regex> = LazyLock::new(|| re(r"#([\w-]+)"));
static CSS_ATTRIBUTE: LazyLock<Regex> = LazyLock::new(|| re(r"\[\s*([\w:-]+)"));
static SHELL_CLOSE: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)</html\s*>\z"));
static ALPHA_NUMBER: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"^(?:{NUM})%?$")));
static ALPHA_HEX: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:#[0-9a-f]{4}|#[0-9a-f]{8})$"));
static COLOR_FUNCTION: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:rgba?|hsla?)\((.*)\)$"));
static COLOR_PARTS: LazyLock<Regex> = LazyLock::new(|| re(r"[\s,/]+"));
static FONT_SIZE: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"^\s*({NUM})\s*(?:px)?\s*$")));
static LETTER_SPACING: LazyLock<Regex> = LazyLock::new(|| re(&format!(r"^({NUM})\s*(em|px)?$")));
static WHITESPACE: LazyLock<Regex> = LazyLock::new(|| re(r"\s+"));
static MARK: LazyLock<Regex> = LazyLock::new(|| re(r"^[\p{Mn}\p{Me}]$"));

/// Every problem with a whole diagram document; empty when it passes.
pub fn check(source: &str) -> Vec<String> {
    let events = tokenize(source);
    let mut errors = Vec::new();
    check_document_completeness(source, &events, &mut errors);
    let doc = Document::read(&events);
    check_css_references(&doc, &mut errors);
    check_svgs(&doc, &mut errors);
    let css_subjects = rule_subjects(source, unstatic_css);
    check_viewbox(&events, &css_subjects, &mut errors);
    check_text_fit(source, &events, &css_subjects, &mut errors);
    errors
}

// ---- Tokens ----------------------------------------------------------------------------------

type Attrs = Vec<(String, String)>;

enum Ev {
    Start(String, Attrs),
    End(String),
    Text(String),
}

fn get<'a>(attrs: &'a Attrs, name: &str) -> Option<&'a str> {
    attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
}

fn has(attrs: &Attrs, name: &str) -> bool {
    get(attrs, name).is_some()
}

/// Lowercased tags and attribute names, decoded text, a self-closing tag as a start then an end,
/// and `<style>`/`<script>` (raw text) and `<title>`/`<textarea>` (RCDATA) read as text.
#[derive(Default)]
struct Sink(RefCell<Vec<Ev>>);

impl TokenSink for Sink {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        let mut events = self.0.borrow_mut();
        let mut text = |s: &str| match events.last_mut() {
            Some(Ev::Text(t)) => t.push_str(s),
            _ => events.push(Ev::Text(s.to_owned())),
        };
        match token {
            CharacterTokens(s) => text(&s),
            NullCharacterToken => text("\0"),
            TagToken(tag) => {
                let name = tag.name.to_string();
                if tag.kind == EndTag {
                    events.push(Ev::End(name));
                    return TokenSinkResult::Continue;
                }
                debug_assert_eq!(tag.kind, StartTag);
                let attrs = tag.attrs.iter().map(|a| (a.name.local.to_string(), a.value.to_string())).collect();
                events.push(Ev::Start(name.clone(), attrs));
                if tag.self_closing {
                    events.push(Ev::End(name));
                    return TokenSinkResult::Continue;
                }
                return match name.as_str() {
                    "style" => TokenSinkResult::RawData(RawKind::Rawtext),
                    "script" => TokenSinkResult::RawData(RawKind::ScriptData),
                    "title" | "textarea" => TokenSinkResult::RawData(RawKind::Rcdata),
                    _ => TokenSinkResult::Continue,
                };
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

fn tokenize(source: &str) -> Vec<Ev> {
    let input = BufferQueue::default();
    input.push_back(source.into());
    let tokenizer = Tokenizer::new(Sink::default(), TokenizerOpts::default());
    let _ = tokenizer.feed(&input);
    tokenizer.end();
    tokenizer.sink.0.take()
}

// ---- Document completeness -------------------------------------------------------------------

/// True when the last markup in the document is `</html>`; trailing comments are allowed.
fn ends_with_shell_close(source: &str) -> bool {
    let mut tail = source.trim_end();
    while let Some(start) = tail.rfind("<!--") {
        match tail[start + 4..].find("-->") {
            Some(end) if tail[start + 4 + end + 3..].trim().is_empty() => tail = tail[..start].trim_end(),
            _ => break,
        }
    }
    SHELL_CLOSE.is_match(tail)
}

/// Reject a document that is not whole: truncation, mojibake, unbalanced markup.
fn check_document_completeness(source: &str, events: &[Ev], errors: &mut Vec<String>) {
    if !ends_with_shell_close(source) {
        errors.push("document does not end with </html>; the file looks truncated".into());
    }
    let replacements = source.matches('\u{fffd}').count();
    if replacements > 0 {
        let line = source[..source.find('\u{fffd}').unwrap()].matches('\n').count() + 1;
        errors.push(format!(
            "contains {replacements} U+FFFD replacement character(s), first on line {line}: the file has mojibake or a truncated multi-byte character"
        ));
    }
    let (mut opens, mut closes) = (HashMap::<&str, usize>::new(), HashMap::<&str, usize>::new());
    let mut rcdata: Option<&str> = None;
    for event in events {
        match event {
            Ev::Start(tag, _) => {
                *opens.entry(tag).or_default() += 1;
                if matches!(tag.as_str(), "title" | "textarea") {
                    rcdata = Some(tag);
                }
            }
            Ev::End(tag) => {
                *closes.entry(tag).or_default() += 1;
                if rcdata == Some(tag.as_str()) {
                    rcdata = None;
                }
            }
            Ev::Text(_) => {}
        }
    }
    if let Some(tag) = rcdata {
        // Everything after it is its text, so the counts below describe the damage, not the cause.
        errors.push(format!("<{tag}> is never closed; the rest of the document reads as its text"));
        return;
    }
    for tag in PAIRED_CONTAINER_TAGS {
        let (o, c) = (opens.get(tag).copied().unwrap_or(0), closes.get(tag).copied().unwrap_or(0));
        if o != c {
            errors.push(format!("<{tag}> opens {o} time(s) and closes {c} time(s); the document is not balanced"));
        }
    }
}

// ---- CSS references and accessible SVG -------------------------------------------------------

#[derive(Default)]
struct Named {
    id: String,
    text: String,
}

struct Svg {
    attrs: Attrs,
    first: Option<String>,
    title: Named,
    desc: Named,
}

/// What `self_check.py`'s DiagramParser collects for these two checks.
#[derive(Default)]
struct Document {
    styles: Vec<String>,
    css_attributes: Vec<String>,
    svgs: Vec<Svg>,
    ids: HashMap<String, usize>,
}

impl Document {
    fn read(events: &[Ev]) -> Document {
        let mut doc = Document::default();
        let (mut depth, mut in_style, mut capture) = (0usize, false, None::<&str>);
        for event in events {
            match event {
                Ev::Start(tag, attrs) => {
                    if let Some(id) = get(attrs, "id").filter(|id| !id.is_empty()) {
                        *doc.ids.entry(id.to_owned()).or_default() += 1;
                    }
                    for (key, value) in attrs {
                        if CSS_REFERENCE_ATTRS.contains(&key.as_str()) {
                            doc.css_attributes.push(value.clone());
                        }
                    }
                    if tag == "style" {
                        in_style = true;
                    }
                    if tag == "svg" && depth == 0 {
                        depth = 1;
                        doc.svgs.push(Svg { attrs: attrs.clone(), first: None, title: Named::default(), desc: Named::default() });
                        continue;
                    }
                    if depth > 0 {
                        depth += 1;
                        let svg = doc.svgs.last_mut().unwrap();
                        if depth == 2 && svg.first.is_none() {
                            svg.first = Some(tag.clone());
                        }
                        if depth == 2 && (tag == "title" || tag == "desc") {
                            let id = get(attrs, "id").unwrap_or("").to_owned();
                            let named = Named { id, text: String::new() };
                            if tag == "title" {
                                svg.title = named;
                                capture = Some("title");
                            } else {
                                svg.desc = named;
                                capture = Some("desc");
                            }
                        }
                    }
                }
                Ev::End(tag) => {
                    if tag == "style" {
                        in_style = false;
                    }
                    // Any end tag inside an SVG closes a level, as in the script.
                    if depth > 0 {
                        if tag == "title" || tag == "desc" {
                            capture = None;
                        }
                        depth -= 1;
                    }
                }
                Ev::Text(text) => {
                    if in_style {
                        doc.styles.push(text.clone());
                    }
                    if let (Some(which), true) = (capture, depth > 0) {
                        let svg = doc.svgs.last_mut().unwrap();
                        let named = if which == "title" { &mut svg.title } else { &mut svg.desc };
                        named.text.push_str(text);
                    }
                }
            }
        }
        doc
    }
}

fn normalize_css_escapes(source: &str) -> String {
    let source = source.replace("\r\n", "\n").replace(['\r', '\x0c'], "\n");
    CSS_ESCAPE
        .replace_all(&source, |c: &regex::Captures| match c.get(1) {
            None => match &c[2] {
                "\n" => String::new(),
                escaped => escaped.to_owned(),
            },
            Some(hex) => {
                let codepoint = u32::from_str_radix(hex.as_str(), 16).unwrap();
                char::from_u32(codepoint).filter(|&c| c != '\0').unwrap_or('\u{fffd}').to_string()
            }
        })
        .into_owned()
}

fn check_css_references(doc: &Document, errors: &mut Vec<String>) {
    let all: Vec<&str> = doc.styles.iter().chain(&doc.css_attributes).map(String::as_str).collect();
    let source = normalize_css_escapes(&all.join("\n"));
    let mut found_loader = false;
    if CSS_IMPORT.is_match(&source) {
        errors.push("CSS @import is not allowed".into());
        found_loader = true;
    }
    for c in CSS_URL.captures_iter(&source) {
        let value = c[1].trim().trim_matches(['\'', '"']).trim();
        if !value.starts_with('#') {
            errors.push("non-fragment CSS url() is not allowed".into());
            found_loader = true;
        }
    }
    if CSS_IMAGE_SET.is_match(&source) {
        errors.push("CSS image-set() is not allowed".into());
        found_loader = true;
    }
    if CSS_REMOTE.is_match(&source) && !found_loader {
        errors.push("remote reference in CSS is not allowed".into());
    }
}

fn aria_hidden(attrs: &Attrs) -> bool {
    get(attrs, "aria-hidden").unwrap_or("").to_lowercase() == "true"
}

fn check_svgs(doc: &Document, errors: &mut Vec<String>) {
    let checkable: Vec<&Svg> = doc.svgs.iter().filter(|s| !aria_hidden(&s.attrs)).collect();
    if checkable.is_empty() {
        errors.push("diagram file needs at least one accessible (non-aria-hidden) SVG".into());
    }
    for (n, svg) in checkable.iter().enumerate().map(|(i, s)| (i + 1, s)) {
        if get(&svg.attrs, "role") != Some("img") {
            errors.push(format!("svg {n} needs role=img"));
        }
        if svg.first.as_deref() != Some("title") {
            errors.push(format!("svg {n} title must be its first child"));
        }
        if svg.title.text.trim().is_empty() || svg.desc.text.trim().is_empty() {
            errors.push(format!("svg {n} needs non-empty title and desc"));
        }
        let (title_id, desc_id) = (svg.title.id.as_str(), svg.desc.id.as_str());
        if matches!(title_id, "" | "title") || matches!(desc_id, "" | "desc") {
            errors.push(format!("svg {n} title/desc IDs must be diagram-prefixed, never bare"));
        }
        let naming = if title_id == desc_id { vec![title_id] } else { vec![title_id, desc_id] };
        for id in naming {
            if doc.ids.get(id).copied().unwrap_or(0) > 1 {
                errors.push(format!("duplicate accessible SVG naming ID {}", repr(id)));
            }
        }
        let labelled: Vec<&str> = get(&svg.attrs, "aria-labelledby").unwrap_or("").split_whitespace().collect();
        if labelled != [title_id, desc_id] {
            errors.push(format!("svg {n} aria-labelledby must name title then desc"));
        }
    }
}

// ---- Geometry shared by the viewBox and text-fit checks --------------------------------------

/// Tag, classes, IDs and attribute names a selector's last compound requires.
struct Subject {
    tag: String,
    classes: HashSet<String>,
    ids: HashSet<String>,
    attributes: HashSet<String>,
}

fn unstatic_css(name: &str) -> bool {
    UNSTATIC_CSS_PROPERTIES.contains(&name) || UNSTATIC_CSS_PREFIXES.iter().any(|p| name.starts_with(p))
}

fn declaration_names(declarations: &str) -> impl Iterator<Item = String> + '_ {
    declarations.split(';').map(|d| d.split(':').next().unwrap_or("").trim().to_lowercase())
}

fn selector_subjects(selector: &str) -> Vec<Subject> {
    let selector = CSS_STRING.replace_all(selector, "");
    let selector = CSS_PARENS.replace_all(&selector, "");
    let mut subjects = Vec::new();
    for alternative in selector.split(',') {
        let Some(last) = CSS_COMBINATOR.split(alternative.trim()).filter(|p| !p.is_empty()).last() else {
            continue;
        };
        let compound = last.split("::").next().unwrap_or("");
        let all = |r: &Regex| r.captures_iter(compound).map(|c| c[1].to_owned()).collect::<HashSet<_>>();
        subjects.push(Subject {
            tag: CSS_TAG.find(compound).map(|m| m.as_str().to_lowercase()).unwrap_or_default(),
            classes: all(&CSS_CLASS),
            ids: all(&CSS_ID),
            attributes: all(&CSS_ATTRIBUTE).into_iter().map(|a| a.to_lowercase()).collect(),
        });
    }
    subjects
}

/// Selector subjects of stylesheet rules that declare a property `declares` accepts. Matching
/// keeps only the last compound and drops pseudo-classes, so it can match more elements than the
/// browser does; that only skips checks, it never adds a finding.
fn rule_subjects(source: &str, declares: impl Fn(&str) -> bool) -> Vec<Subject> {
    let styles: Vec<&str> = STYLE_ELEMENT.captures_iter(source).map(|c| c.get(1).unwrap().as_str()).collect();
    let sheet = CSS_COMMENT.replace_all(&styles.join("\n"), "").into_owned();
    let sheet = CSS_KEYFRAMES.replace_all(&sheet, "");
    let mut subjects = Vec::new();
    for c in CSS_RULE.captures_iter(&sheet) {
        if declaration_names(&c[2]).any(|n| declares(&n)) {
            subjects.extend(selector_subjects(&c[1]));
        }
    }
    subjects
}

fn matches_subject(tag: &str, attrs: &Attrs, s: &Subject) -> bool {
    if !matches!(s.tag.as_str(), "" | "*") && s.tag != tag {
        return false;
    }
    let classes: HashSet<&str> = get(attrs, "class").unwrap_or("").split_whitespace().collect();
    if !s.classes.iter().all(|c| classes.contains(c.as_str())) {
        return false;
    }
    if !s.ids.iter().all(|id| get(attrs, "id").unwrap_or("") == id) {
        return false;
    }
    s.attributes.iter().all(|a| has(attrs, a))
}

fn svg_length(attrs: &Attrs, name: &str, default: Option<f64>) -> Option<f64> {
    match get(attrs, name) {
        None => default,
        Some(v) if SVG_PLAIN_NUMBER.is_match(v) => v.trim().parse().ok(),
        Some(_) => None,
    }
}

fn numbers(value: &str) -> Vec<f64> {
    SVG_NUMBER.find_iter(value).filter_map(|m| m.as_str().parse().ok()).collect()
}

fn painted_points(tag: &str, attrs: &Attrs) -> Vec<(f64, f64)> {
    let len = |name, default| svg_length(attrs, name, default);
    match tag {
        "rect" => match (len("x", Some(0.0)), len("y", Some(0.0)), len("width", None), len("height", None)) {
            (Some(x), Some(y), Some(w), Some(h)) if w > 0.0 && h > 0.0 => vec![(x, y), (x + w, y + h)],
            _ => vec![],
        },
        "line" => [(len("x1", Some(0.0)), len("y1", Some(0.0))), (len("x2", Some(0.0)), len("y2", Some(0.0)))]
            .into_iter()
            .filter_map(|(x, y)| Some((x?, y?)))
            .collect(),
        "circle" | "ellipse" => {
            let (rx, ry) = if tag == "circle" { ("r", "r") } else { ("rx", "ry") };
            match (len("cx", Some(0.0)), len("cy", Some(0.0)), len(rx, None), len(ry, None)) {
                (Some(cx), Some(cy), Some(rx), Some(ry)) if rx > 0.0 && ry > 0.0 => {
                    vec![(cx - rx, cy - ry), (cx + rx, cy + ry)]
                }
                _ => vec![],
            }
        }
        "polygon" | "polyline" => numbers(get(attrs, "points").unwrap_or("")).chunks_exact(2).map(|p| (p[0], p[1])).collect(),
        "text" => match (len("x", None), len("y", None)) {
            (Some(x), Some(y)) => vec![(x, y)],
            _ => vec![],
        },
        _ => vec![],
    }
}

/// Offset of an element in viewBox units, or None when its paint is not static.
fn child_offset(tag: &str, attrs: &Attrs, parent: Option<(f64, f64)>, css: &[Subject]) -> Option<(f64, f64)> {
    let parent = parent?;
    let attr = |name| get(attrs, name).map(|v| v.trim().to_lowercase());
    if UNPAINTED_TAGS.contains(&tag)
        || declaration_names(get(attrs, "style").unwrap_or("")).any(|n| unstatic_css(&n))
        || attr("display").as_deref() == Some("none")
        || matches!(attr("visibility").as_deref(), Some("hidden" | "collapse"))
        || attr("clip-path").is_some_and(|v| v != "none")
        || attr("mask").is_some_and(|v| v != "none")
        || css.iter().any(|s| matches_subject(tag, attrs, s))
    {
        return None;
    }
    let Some(transform) = get(attrs, "transform") else {
        return Some(parent);
    };
    let c = TRANSLATE.captures(transform)?;
    let dy = c.get(2).map_or(0.0, |m| m.as_str().parse().unwrap_or(0.0));
    Some((parent.0 + c[1].parse::<f64>().ok()?, parent.1 + dy))
}

/// The open elements of the current top-level SVG, as (tag, frame).
struct Frames<T>(Vec<(String, T)>);

impl<T> Frames<T> {
    /// Pops through the innermost open `tag`, if any.
    fn close(&mut self, tag: &str) {
        if let Some(i) = self.0.iter().rposition(|(t, _)| t == tag) {
            self.0.truncate(i);
        }
    }
}

// ---- viewBox extent --------------------------------------------------------------------------

fn check_viewbox(events: &[Ev], css: &[Subject], errors: &mut Vec<String>) {
    // (svg attrs, painted points with the element that paints them)
    let mut svgs: Vec<(&Attrs, Vec<(f64, f64, String)>)> = Vec::new();
    let mut frames = Frames::<Option<(f64, f64)>>(Vec::new());
    for event in events {
        match event {
            Ev::Start(tag, attrs) if frames.0.is_empty() => {
                if tag == "svg" {
                    svgs.push((attrs, Vec::new()));
                    frames.0.push((tag.clone(), Some((0.0, 0.0))));
                }
            }
            Ev::Start(tag, attrs) => {
                let offset = child_offset(tag, attrs, frames.0.last().unwrap().1, css);
                frames.0.push((tag.clone(), offset));
                let Some((ox, oy)) = offset else { continue };
                let geometry: &[&str] = match tag.as_str() {
                    "rect" => &["x", "y", "width", "height"],
                    "line" => &["x1", "y1", "x2", "y2"],
                    "circle" => &["cx", "cy", "r"],
                    "ellipse" => &["cx", "cy", "rx", "ry"],
                    "polygon" | "polyline" => &["points"],
                    "text" => &["x", "y"],
                    _ => &[],
                };
                let mut label = format!("<{tag}");
                for name in geometry {
                    if let Some(v) = get(attrs, name) {
                        label.push_str(&format!(" {name}=\"{v}\""));
                    }
                }
                label.push('>');
                for (x, y) in painted_points(tag, attrs) {
                    svgs.last_mut().unwrap().1.push((x + ox, y + oy, label.clone()));
                }
            }
            Ev::End(tag) => frames.close(tag),
            Ev::Text(_) => {}
        }
    }
    for (n, (attrs, points)) in svgs.iter().filter(|(a, _)| !aria_hidden(a)).enumerate().map(|(i, s)| (i + 1, s)) {
        let view = numbers(get(attrs, "viewbox").unwrap_or(""));
        let [left, top, width, height] = view[..] else { continue };
        if width <= 0.0 || height <= 0.0 {
            continue;
        }
        // Worst overshoot per side, in the order sides first overshoot.
        let mut worst: Vec<(&str, f64, &str)> = Vec::new();
        for (x, y, label) in points {
            for (side, over) in [("left", left - x), ("top", top - y), ("right", x - (left + width)), ("bottom", y - (top + height))] {
                if over <= VIEWBOX_TOLERANCE {
                    continue;
                }
                match worst.iter_mut().find(|w| w.0 == side) {
                    Some(w) if over > w.1 => *w = (side, over, label),
                    Some(_) => {}
                    None => worst.push((side, over, label)),
                }
            }
        }
        for (side, over, label) in worst {
            errors.push(format!(
                "svg {n}: {label} paints {}px past the viewBox {side} edge and is clipped; grow the viewBox or move the content inside it",
                g(over)
            ));
        }
    }
}

// ---- Text fit --------------------------------------------------------------------------------

type Style = HashMap<String, String>;

struct Rect {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    /// None when its fill can't be read statically.
    fill: Option<String>,
    stroked: bool,
}

impl Rect {
    fn area(&self) -> f64 {
        (self.x1 - self.x0) * (self.y1 - self.y0)
    }
}

struct Line {
    x: f64,
    y: f64,
    anchor: String,
    runs: Vec<(String, Style)>,
    /// How many rects were painted before it.
    rects: usize,
}

struct FitSvg<'a> {
    attrs: &'a Attrs,
    rects: Vec<Rect>,
    lines: Vec<Line>,
    papers: HashSet<Option<String>>,
}

struct Text {
    fixed: bool,
    lines: Vec<Line>,
}

/// A frame's text style and paint; None once a stylesheet rule can change it.
struct Inherited {
    offset: Option<(f64, f64)>,
    style: Option<Style>,
    paint: Option<Style>,
}

fn restyles_text_width(name: &str) -> bool {
    !TEXT_FIT_IGNORED.contains(&name)
        && (name.starts_with("font")
            || name.starts_with("letter-spacing")
            || name.starts_with("word-spacing")
            || name == "text-anchor"
            || TEXT_LAYOUT_PROPERTIES.contains(&name))
}

fn style_declarations(attrs: &Attrs) -> impl Iterator<Item = (String, &str)> {
    get(attrs, "style").unwrap_or("").split(';').map(|d| {
        let (name, value) = d.split_once(':').unwrap_or((d, ""));
        (name.trim().to_lowercase(), value.trim())
    })
}

fn inline_paint(attrs: &Attrs) -> Style {
    let mut values: Style = PAINT_PROPERTIES
        .iter()
        .filter_map(|&p| get(attrs, p).map(|v| (p.to_owned(), v.trim().to_lowercase())))
        .collect();
    for (name, value) in style_declarations(attrs) {
        if PAINT_PROPERTIES.contains(&name.as_str()) {
            values.insert(name, value.to_lowercase());
        }
    }
    values
}

/// Inline text style; a value of "" marks one the budget can't place.
fn inline_text_style(attrs: &Attrs) -> Style {
    let mut values: Style =
        TEXT_FIT_PROPERTIES.iter().filter_map(|&p| get(attrs, p).map(|v| (p.to_owned(), v.to_owned()))).collect();
    values.extend(TEXT_LAYOUT_PROPERTIES.iter().filter(|&&p| has(attrs, p)).map(|&p| (p.to_owned(), String::new())));
    for (name, value) in style_declarations(attrs) {
        if restyles_text_width(&name) {
            let value = if TEXT_FIT_PROPERTIES.contains(&name.as_str()) { value.to_owned() } else { String::new() };
            values.insert(name, value);
        }
    }
    values
}

/// True for an opacity or colour that paints nothing; None when it can't be read.
fn zero_alpha(value: &str) -> Option<bool> {
    let value = value.trim().to_lowercase();
    if value == "none" || value == "transparent" {
        return Some(true);
    }
    // lgtm's skin: every diagram colour is an opaque theme token (not upstream).
    if value.starts_with("var(") || value.starts_with("color-mix(") {
        return Some(false);
    }
    if ALPHA_NUMBER.is_match(&value) {
        return Some(numbers(&value)[0] <= 0.0);
    }
    if ALPHA_HEX.is_match(&value) {
        let alpha = if value.len() == 5 { &value[4..] } else { &value[7..] };
        return Some(u32::from_str_radix(alpha, 16).unwrap() == 0);
    }
    if let Some(c) = COLOR_FUNCTION.captures(&value) {
        let parts: Vec<&str> = COLOR_PARTS.split(c[1].trim()).filter(|p| !p.is_empty()).collect();
        return if parts.len() == 4 { zero_alpha(parts[3]) } else { Some(false) };
    }
    let alpha = !value.is_empty() && value.chars().all(char::is_alphabetic);
    (value.starts_with('#') || alpha).then_some(false)
}

/// Combining marks take no advance.
fn is_mark(c: char) -> bool {
    let mut buf = [0; 4];
    MARK.is_match(c.encode_utf8(&mut buf))
}

/// Text advance in em under the style-guide width budget.
fn text_advance(text: &str, mono: bool) -> f64 {
    let narrow = if mono { MONO_ADVANCE } else { SANS_ADVANCE };
    // shortcut: double display width stands in for East Asian Width W/F; differs only on rare symbols.
    text.chars().filter(|&c| !is_mark(c)).map(|c| if c.width() == Some(2) { WIDE_ADVANCE } else { narrow }).sum()
}

fn font_size_px(style: &Style) -> Option<f64> {
    FONT_SIZE.captures(style.get("font-size").map_or("", String::as_str)).and_then(|c| c[1].parse().ok())
}

/// Estimated width in px of one run, or None when its style can't be read statically.
fn text_run_width(text: &str, style: &Style) -> Option<f64> {
    let size = font_size_px(style)?;
    let spacing = style.get("letter-spacing").map_or("normal", String::as_str).trim().to_lowercase();
    let tracking = if spacing == "normal" {
        0.0
    } else {
        let c = LETTER_SPACING.captures(&spacing)?;
        c[1].parse::<f64>().ok()? * if c.get(2).is_some_and(|u| u.as_str() == "em") { size } else { 1.0 }
    };
    let glyphs = text.chars().filter(|&c| !is_mark(c)).count() as f64;
    let mono = style.get("font-family").is_some_and(|f| f.to_lowercase().contains("mono"));
    Some(text_advance(text, mono) * size + tracking * glyphs)
}

struct TextFit<'a> {
    css: &'a [Subject],
    text_css: Vec<Subject>,
    paint_css: Vec<Subject>,
    svgs: Vec<FitSvg<'a>>,
    frames: Frames<Inherited>,
    text: Option<Text>,
}

impl<'a> TextFit<'a> {
    fn inherit(&self, tag: &str, attrs: &Attrs, parent_style: Option<&Style>, parent_paint: Option<&Style>) -> (Option<Style>, Option<Style>) {
        let style = parent_style.filter(|_| !self.text_css.iter().any(|s| matches_subject(tag, attrs, s))).and_then(|parent| {
            let own = inline_text_style(attrs);
            (!own.values().any(String::is_empty)).then(|| parent.clone().into_iter().chain(own).collect())
        });
        let paint = parent_paint.filter(|_| !self.paint_css.iter().any(|s| matches_subject(tag, attrs, s))).and_then(|parent| {
            let own = inline_paint(attrs);
            let hidden = match parent.get("opacity").map(String::as_str) {
                Some("0") => Some(true),
                _ => zero_alpha(own.get("opacity").map_or("1", String::as_str)),
            }?;
            let mut paint: Style = parent.clone().into_iter().chain(own).collect();
            paint.insert("opacity".into(), if hidden { "0" } else { "1" }.into());
            Some(paint)
        });
        (style, paint)
    }

    fn start_line(&mut self, x: f64, y: f64, style: Option<&Style>) {
        let anchor = style.and_then(|s| s.get("text-anchor")).map_or("start", String::as_str).trim().to_lowercase();
        let rects = self.svgs.last().unwrap().rects.len();
        self.text.as_mut().unwrap().lines.push(Line { x, y, anchor, runs: Vec::new(), rects });
    }

    fn start(&mut self, tag: &str, attrs: &'a Attrs) {
        let Some((_, parent)) = self.frames.0.last() else {
            if tag == "svg" {
                self.svgs.push(FitSvg { attrs, rects: Vec::new(), lines: Vec::new(), papers: HashSet::new() });
                let (style, paint) = self.inherit(tag, attrs, Some(&Style::new()), Some(&Style::new()));
                self.frames.0.push((tag.to_owned(), Inherited { offset: Some((0.0, 0.0)), style, paint }));
            }
            return;
        };
        let offset = child_offset(tag, attrs, parent.offset, self.css);
        let (style, paint) = self.inherit(tag, attrs, parent.style.as_ref(), parent.paint.as_ref());
        self.frames.0.push((tag.to_owned(), Inherited { offset, style: style.clone(), paint: paint.clone() }));
        let Some((ox, oy)) = offset else {
            if let (Some(text), "text" | "tspan") = (self.text.as_mut(), tag) {
                text.fixed = false;
            }
            return;
        };
        match (tag, self.text.is_some()) {
            ("rect", false) => {
                let (mut fill, mut stroked) = (None, false);
                if let Some(paint) = &paint {
                    let p = |name: &str, default: &str| paint.get(name).cloned().unwrap_or_else(|| default.to_owned());
                    let (f, stroke) = (p("fill", "black"), p("stroke", "none"));
                    stroked = !matches!(stroke.as_str(), "none" | "transparent") && paint.get("stroke-width").map(String::as_str) != Some("0");
                    let faded: Option<Vec<bool>> =
                        [p("opacity", ""), f.clone(), p("fill-opacity", "1"), stroke, p("stroke-opacity", "1")].iter().map(|v| zero_alpha(v)).collect();
                    match faded {
                        None => stroked = false,
                        Some(faded) => {
                            fill = Some(if faded[0] || faded[1] || faded[2] { "none".to_owned() } else { f });
                            stroked = stroked && !(faded[0] || faded[3] || faded[4]);
                        }
                    }
                }
                let svg = self.svgs.last_mut().unwrap();
                if get(attrs, "width").unwrap_or("").trim() == "100%" {
                    svg.papers.insert(fill.clone());
                }
                if let [(x0, y0), (x1, y1)] = painted_points(tag, attrs)[..] {
                    if !matches!(fill.as_deref(), Some("none" | "transparent")) || stroked {
                        svg.rects.push(Rect { x0: x0 + ox, y0: y0 + oy, x1: x1 + ox, y1: y1 + oy, fill, stroked });
                    }
                }
            }
            ("text", false) => {
                let (x, y) = (svg_length(attrs, "x", None), svg_length(attrs, "y", None));
                let shifted = ["dx", "dy", "rotate", "textlength"].iter().any(|n| has(attrs, n));
                self.text = Some(Text { fixed: x.is_some() && y.is_some() && !shifted, lines: Vec::new() });
                if let (Some(x), Some(y)) = (x, y) {
                    self.start_line(x + ox, y + oy, style.as_ref());
                }
            }
            ("tspan", true) => {
                let text = self.text.as_mut().unwrap();
                if ["dx", "rotate", "textlength"].iter().any(|n| has(attrs, n)) {
                    text.fixed = false;
                }
                if has(attrs, "x") {
                    let Some(x) = svg_length(attrs, "x", None) else {
                        text.fixed = false;
                        return;
                    };
                    let dy = svg_length(attrs, "dy", Some(0.0));
                    let previous_y = text.lines.last().map_or(0.0, |l| l.y);
                    let line_y = match svg_length(attrs, "y", None) {
                        Some(y) => y + oy,
                        None => previous_y + dy.unwrap_or(0.0),
                    };
                    self.start_line(x + ox, line_y, style.as_ref());
                } else if has(attrs, "y") || has(attrs, "dy") {
                    text.fixed = false;
                }
            }
            _ => {}
        }
    }

    fn data(&mut self, data: &str) {
        let (Some(text), Some((_, frame))) = (self.text.as_mut(), self.frames.0.last()) else { return };
        let Some(line) = text.lines.last_mut() else { return };
        match &frame.style {
            Some(style) => line.runs.push((data.to_owned(), style.clone())),
            None => text.fixed = false,
        }
    }

    fn end(&mut self, tag: &str) {
        self.frames.close(tag);
        if tag == "text" {
            if let Some(text) = self.text.take() {
                if let (true, Some(svg)) = (text.fixed, self.svgs.last_mut()) {
                    svg.lines.extend(text.lines);
                }
            }
        }
    }
}

/// Flag text whose budgeted width runs past the rect it sits in.
///
/// A line's box is the smallest rect painted before it that contains the line's anchor point; a
/// rect whose opacity, fill and stroke draw nothing is no box. Text with no such rect, text on a
/// paper-coloured mask, bidi, vertical or space-preserving text, and text whose size, spacing,
/// layout or position CSS can change are not checked.
fn check_text_fit(source: &str, events: &[Ev], css: &[Subject], errors: &mut Vec<String>) {
    let mut fit = TextFit {
        css,
        text_css: rule_subjects(source, restyles_text_width),
        paint_css: rule_subjects(source, |n| PAINT_PROPERTIES.contains(&n)),
        svgs: Vec::new(),
        frames: Frames(Vec::new()),
        text: None,
    };
    for event in events {
        match event {
            Ev::Start(tag, attrs) => fit.start(tag, attrs),
            Ev::End(tag) => fit.end(tag),
            Ev::Text(text) => fit.data(text),
        }
    }
    for (n, svg) in fit.svgs.iter().filter(|s| !aria_hidden(s.attrs)).enumerate().map(|(i, s)| (i + 1, s)) {
        for line in &svg.lines {
            let mut runs: Vec<(String, &Style)> = line.runs.iter().map(|(r, s)| (WHITESPACE.replace_all(r, " ").into_owned(), s)).collect();
            let text: String = runs.iter().map(|(r, _)| r.as_str()).collect();
            if text.trim().is_empty() {
                continue;
            }
            runs[0].0 = runs[0].0.trim_start().to_owned();
            let last = runs.len() - 1;
            runs[last].0 = runs[last].0.trim_end().to_owned();
            let Some(width) = runs.iter().map(|(r, s)| text_run_width(r, s)).sum::<Option<f64>>() else { continue };
            let size = runs.iter().map(|(_, s)| font_size_px(s).unwrap_or(0.0)).fold(f64::NEG_INFINITY, f64::max);
            let (x, y) = (line.x, line.y);
            let behind: Vec<&Rect> =
                svg.rects[..line.rects].iter().filter(|r| r.x0 <= x && x <= r.x1 && r.y0 <= y && y <= r.y1).collect();
            // A paper-coloured mask has no visible edge to overflow; it only decides when it is
            // strictly smaller than every visible rect around the anchor.
            let visible = behind.iter().filter(|r| r.stroked || r.fill.as_ref().is_some_and(|f| !svg.papers.contains(&Some(f.clone()))));
            // The first smallest, as Python's min().
            let Some(boxed) = visible.fold(None::<&&Rect>, |best, r| match best {
                Some(b) if b.area() <= r.area() => Some(b),
                _ => Some(r),
            }) else {
                continue;
            };
            if behind.iter().any(|r| r.area() < boxed.area()) || boxed.fill.is_none() {
                continue;
            }
            let (left, right) = (boxed.x0, boxed.x1);
            let start = match line.anchor.as_str() {
                "middle" => x - width / 2.0,
                "end" => x - width,
                _ => x,
            };
            let overshoot = (left - start).max(start + width - right);
            if overshoot > TEXT_FIT_TOLERANCE_EM * size {
                errors.push(format!(
                    "svg {n}: text {} at ({}, {}) is budgeted at {width:.0}px and overflows its {}px box by {overshoot:.0}px; widen the box or shorten the label (budget: 0.60em sans, 0.62em mono per char)",
                    repr(text.trim()),
                    g(x),
                    g(y),
                    g(right - left),
                ));
            }
        }
    }
}

// ---- lgtm's skin (not upstream) --------------------------------------------------------------

/// Smallest text in px: one viewBox unit renders as one CSS px at 100% zoom.
const SKIN_MIN_FONT_PX: f64 = 12.0;
const COLOUR_ONLY: [&str; 6] = ["fill", "stroke", "color", "stop-color", "flood-color", "lighting-color"];
const COLOUR_CARRIERS: [&str; 8] = ["fill", "stroke", "color", "background", "border", "outline", "shadow", "decoration"];
const COLOUR_KEYWORDS: [&str; 7] = ["", "none", "transparent", "currentcolor", "inherit", "initial", "unset"];
static LITERAL_COLOUR: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?i)#[0-9a-f]{3,8}\b|\b(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch|color)\("));
static CSS_DECLARATION: LazyLock<Regex> = LazyLock::new(|| re(r"([\w-]+)\s*:\s*([^;{}]+)"));
static SKIN_FONT_SIZE: LazyLock<Regex> =
    LazyLock::new(|| re(&format!(r"(?i)^\s*({NUM})\s*(px|pt|r?em)?\s*(?:!important)?\s*$")));

/// What breaks lgtm's skin: a colour that isn't a theme token (the app supplies light and dark
/// values, so a literal one wouldn't follow the theme) and text below the 12px floor.
pub fn check_skin(source: &str) -> Vec<String> {
    let mut errors = Vec::new();
    let mut declaration = |at: &str, property: &str, value: &str| {
        let (property, value) = (property.trim().to_lowercase(), value.trim().to_lowercase());
        if literal_colour(&property, &value) {
            errors.push(format!("{at}: {property}: {value} is a literal colour; use a skin token such as var(--ink)"));
        }
        if property == "font-size" {
            if let Some(px) = font_px(&value).filter(|&px| px < SKIN_MIN_FONT_PX) {
                errors.push(format!("{at}: font-size {} is below the 12px floor; use 12 or more", g(px)));
            }
        }
    };
    let mut in_style = false;
    for event in tokenize(source) {
        match event {
            Ev::Start(tag, attrs) => {
                for (name, value) in &attrs {
                    if name == "style" {
                        for c in CSS_DECLARATION.captures_iter(value) {
                            declaration(&format!("<{tag}> style"), &c[1], &c[2]);
                        }
                    } else {
                        declaration(&format!("<{tag}>"), name, value);
                    }
                }
                in_style = tag == "style";
            }
            Ev::Text(css) if in_style => {
                for c in CSS_DECLARATION.captures_iter(&CSS_COMMENT.replace_all(&css, "")) {
                    declaration("<style>", &c[1], &c[2]);
                }
            }
            _ => in_style = false,
        }
    }
    errors
}

/// A colour written as a value rather than as a theme token. `property` and `value` lowercased.
fn literal_colour(property: &str, value: &str) -> bool {
    if !COLOUR_CARRIERS.iter().any(|c| property.contains(c)) {
        return false;
    }
    // `url(#id)` names a fragment, which may look like hex.
    let value = CSS_URL.replace_all(value, "url()");
    let value = value.trim_end_matches("!important").trim();
    // shortcut: named colours pass in shorthands (`border: 1px solid red`); list them if agents write them.
    LITERAL_COLOUR.is_match(value)
        || ((COLOUR_ONLY.contains(&property) || property.ends_with("-color"))
            && !COLOUR_KEYWORDS.contains(&value)
            && !["var(", "color-mix(", "url("].iter().any(|p| value.starts_with(p)))
}

/// A font size in px; None for relative or computed ones (`%`, `calc()`, `clamp()`).
fn font_px(value: &str) -> Option<f64> {
    let c = SKIN_FONT_SIZE.captures(value)?;
    let n: f64 = c[1].parse().ok()?;
    // shortcut: `em` taken against the 16px default, not the parent's size.
    Some(n * c.get(2).map_or(1.0, |u| match u.as_str().to_lowercase().as_str() {
        "pt" => 4.0 / 3.0,
        "em" | "rem" => 16.0,
        _ => 1.0,
    }))
}

// ---- Python formatting -----------------------------------------------------------------------

/// Python's `{:g}`: six significant digits, no trailing zeros.
// shortcut: no exponent form (|v| >= 1e6 or < 1e-4), which diagram coordinates never reach.
fn g(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let decimals = (5 - v.abs().log10().floor() as i32).max(0) as usize;
    let s = format!("{v:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    }
}

/// Python's `repr()` of a string.
fn repr(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
    let mut out = String::from(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7f => out.push_str(&format!("\\x{:02x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// Upstream's `scripts/test-self-check.py` cases for the five ported checks, on its static example.
#[cfg(test)]
mod tests {
    use super::*;

    const STATIC: &str = include_str!("../diagram-design/assets/example-architecture.html");

    fn mutate(find: &str, replace: &str) -> String {
        assert!(STATIC.contains(find), "fixture has no {find:?}");
        STATIC.replacen(find, replace, 1)
    }

    #[track_caller]
    fn fails(label: &str, source: &str, needle: &str) {
        let errors = check(source);
        assert!(errors.iter().any(|e| e.contains(needle)), "{label}: expected {needle:?}, got {errors:?}");
    }

    #[track_caller]
    fn passes(label: &str, source: &str) {
        let errors = check(source);
        assert!(errors.is_empty(), "{label}: expected a pass, got {errors:?}");
    }

    /// The static example plus a stylesheet rule and markup at the end of its SVG.
    fn styled(rule: &str, markup: &str) -> String {
        mutate("</style>", &format!("{rule}</style>")).replacen("</svg>", &format!("{markup}</svg>"), 1)
    }

    /// The static example with `root` attributes on its SVG and `body` at its end.
    fn fit_svg(body: &str, root: &str) -> String {
        let open = "aria-labelledby=\"architecture-title architecture-desc\">";
        mutate(open, &format!("aria-labelledby=\"architecture-title architecture-desc\"{root}>"))
            .replacen("</svg>", &format!("{body}</svg>"), 1)
    }

    #[test]
    fn the_shipped_example_passes() {
        passes("shipped static example", STATIC);
    }

    #[test]
    fn a_document_that_is_not_whole_fails() {
        fails("truncated document", &STATIC[..STATIC.len() / 2], "does not end with </html>");
        fails("mojibake", &format!("\u{fffd}{STATIC}"), "U+FFFD");
        fails("dropped closing tag", &mutate("</text>", ""), "<text> opens");
        fails("swapped closing tag", &mutate("</div>", "</span>"), "<div> opens");
        fails("stray closing tag", &mutate("</body>", "</body></span>"), "<span> opens");
        fails("unclosed span", &mutate("<body>", "<body><span>tip"), "<span> opens");
        fails("incomplete shell", &mutate("</html>", ""), "does not end with </html>");
        fails("unclosed textarea", &mutate("<body>", "<body><textarea>x"), "is never closed");
    }

    #[test]
    fn valid_html_balances() {
        for (label, find, replace) in [
            ("tag names in a page title", "<title>", "<title>Using <span> and <div> labels in "),
            ("tag names in a textarea", "<body>", "<body><textarea>Using <span> labels</textarea>"),
            ("trailing comment after the html end tag", "</html>", "</html>\n<!-- generated -->"),
            ("space before the html end tag's >", "</html>", "</html >"),
            ("newline inside the html end tag", "</html>", "</html\n>"),
            ("optional end tag", "</p>", ""),
            ("optional head end tag", "</head>", ""),
            ("optional body end tag", "</body>", ""),
            ("void element", "<body>", "<body><br>"),
            ("opening tag text in an attribute", "<body>", "<body><span title=\"<div>\">tip</span>"),
            ("closing tag text in an attribute", "<body>", "<body><span title=\"</div>\">tip</span>"),
            ("markup and an unclosed CSS comment in a stylesheet", "</style>", "/* <!-- */ .probe { fill: red }</style>"),
        ] {
            passes(label, &mutate(find, replace));
        }
    }

    #[test]
    fn css_that_loads_anything_fails() {
        for (label, rule, needle) in [
            ("CSS import", "@import \"https://tracker.example/theme.css\";", "CSS @import"),
            ("external CSS URL", ".tracked { background: url(https://tracker.example/p.gif); }", "non-fragment CSS url()"),
            ("escaped CSS import", "@\\69mport \"https://tracker.example/theme.css\";", "CSS @import"),
            ("escaped CSS URL", ".tracked { background: \\75rl(https\\3a //tracker.example/p.gif); }", "non-fragment CSS url()"),
            ("CSS continuation URL", ".tracked { background: \\75rl(\"https:\\\n/\\\n/tracker.example/p.gif\"); }", "non-fragment CSS url()"),
            ("CSS image set", ".tracked { background: image-set(\"https://tracker.example/p.gif\" 1x); }", "CSS image-set()"),
            ("CSS string comment bypass", ".tracked { content: \"/*\"; background: url(remote.png); --x: \"*/\"; }", "non-fragment CSS url()"),
        ] {
            fails(label, &mutate("</style>", &format!("{rule}</style>")), needle);
        }
        fails("inline style URL", &mutate("<body>", "<body style=\"background:url(local.png)\">"), "non-fragment CSS url()");
        fails(
            "SVG presentation URL",
            &mutate("</svg>", "<rect fill=\"url(https://tracker.example/p.svg#paint)\"></rect></svg>"),
            "non-fragment CSS url()",
        );
        fails(
            "duplicate style URL",
            &mutate("<body>", "<body style=\"background:url(remote.png)\" style=\"background:none\">"),
            "non-fragment CSS url()",
        );
        passes("CSS-looking prose", &mutate("<body>", "<body><p>Document @import and url(example) syntax.</p>"));
    }

    #[test]
    fn css_line_continuations_are_removed() {
        for newline in ["\n", "\r\n", "\r", "\x0c"] {
            let c = format!("\\{newline}");
            assert_eq!(normalize_css_escapes(&format!("url(\"https:{c}/{c}/tracker.example/p.gif\")")), "url(\"https://tracker.example/p.gif\")");
        }
    }

    #[test]
    fn an_svg_without_its_accessible_name_fails() {
        for markup in ["<h2 id=\"architecture-title\">Monthly traffic summary</h2>", "<p id=\"architecture-desc\">Unrelated description</p>"] {
            fails("duplicate before", &mutate("<body>", &format!("<body>{markup}")), "duplicate accessible SVG naming ID");
        }
        fails(
            "heading after SVG",
            &mutate("</body>", "<h2 id=\"architecture-title\">Monthly traffic summary</h2></body>"),
            "duplicate accessible SVG naming ID 'architecture-title'",
        );
        passes("distinct heading ID", &mutate("<body>", "<body><h2 id=\"monthly-summary\">Monthly traffic summary</h2>"));
        passes("unreferenced duplicate IDs", &mutate("<body>", "<body><span id=\"unused\">One</span><span id=\"unused\">Two</span>"));
        fails("missing svg role", &mutate("role=\"img\"", "role=\"presentation\""), "svg 1 needs role=img");
        // Not in upstream's tests: the rest of the contract, on a bare SVG.
        let bare = "<!doctype html><html><body><svg viewBox=\"0 0 10 10\"><rect x=\"1\" y=\"1\" width=\"2\" height=\"2\"/></svg></body></html>";
        let errors = check(bare);
        for needle in ["needs role=img", "title must be its first child", "needs non-empty title and desc", "must be diagram-prefixed", "aria-labelledby must name title then desc"] {
            assert!(errors.iter().any(|e| e.contains(needle)), "{needle}: {errors:?}");
        }
        fails("no svg at all", "<!doctype html><html><body></body></html>", "needs at least one accessible");
    }

    #[test]
    fn content_past_the_viewbox_fails() {
        fails("legend below the viewBox", &mutate("viewBox=\"0 0 1000 480\"", "viewBox=\"0 0 1000 400\""), "past the viewBox bottom edge");
        for (label, markup, needle) in [
            ("rect past the right edge", "<rect x=\"980\" y=\"10\" width=\"40\" height=\"10\"/>", "svg 1: <rect x=\"980\" y=\"10\" width=\"40\" height=\"10\"> paints 20px past the viewBox right edge"),
            ("translated text above the top edge", "<g transform=\"translate(10, -30)\"><text x=\"5\" y=\"10\">Late</text></g>", "past the viewBox top edge"),
            ("line past the left edge", "<line x1=\"-20\" y1=\"5\" x2=\"10\" y2=\"5\"/>", "past the viewBox left edge"),
            ("circle past the bottom edge", "<circle cx=\"500\" cy=\"478\" r=\"10\"/>", "past the viewBox bottom edge"),
            ("polygon past the right edge", "<polygon points=\"990,10 1010,20 990,30\"/>", "past the viewBox right edge"),
            ("square-cornered rect past the right edge", "<rect x=\"1100\" y=\"20\" width=\"10\" height=\"10\" rx=\"0\" ry=\"0\"/>", "past the viewBox right edge"),
        ] {
            fails(label, &mutate("</svg>", &format!("{markup}</svg>")), needle);
        }
    }

    #[test]
    fn content_that_is_not_painted_where_declared_is_left_alone() {
        for (label, markup) in [
            ("rect on the viewBox edges", "<rect x=\"0\" y=\"0\" width=\"1000\" height=\"480\"/>"),
            ("overhang within tolerance", "<rect x=\"990\" y=\"0\" width=\"12\" height=\"5\"/>"),
            ("definitions off-canvas", "<defs><rect x=\"5000\" y=\"5000\" width=\"1\" height=\"1\"/></defs>"),
            ("rotated group", "<g transform=\"rotate(90)\"><rect x=\"5000\" y=\"0\" width=\"1\" height=\"1\"/></g>"),
            ("percentage size", "<rect x=\"0\" y=\"0\" width=\"200%\" height=\"200%\"/>"),
            ("display none group", "<g display=\"none\"><rect x=\"1100\" y=\"20\" width=\"10\" height=\"10\"/></g>"),
            ("inline display none", "<rect style=\"display: none\" x=\"1100\" y=\"20\" width=\"10\" height=\"10\"/>"),
            ("visibility hidden group", "<g visibility=\"hidden\"><rect x=\"1100\" y=\"20\" width=\"10\" height=\"10\"/></g>"),
            ("oversized artwork clipped inside the canvas", "<clipPath id=\"inside\"><rect x=\"10\" y=\"10\" width=\"200\" height=\"100\"/></clipPath><g clip-path=\"url(#inside)\"><rect x=\"-100\" y=\"20\" width=\"1200\" height=\"40\"/></g>"),
            ("masked group", "<g mask=\"url(#m)\"><rect x=\"1100\" y=\"20\" width=\"10\" height=\"10\"/></g>"),
            ("zero-width rect placeholder", "<rect x=\"1100\" y=\"20\" width=\"0\" height=\"10\"/>"),
            ("zero-height rect placeholder", "<rect x=\"1100\" y=\"20\" width=\"10\" height=\"0\"/>"),
            ("zero-radius circle placeholder", "<circle cx=\"1100\" cy=\"20\" r=\"0\"/>"),
            ("zero-radius ellipse placeholder", "<ellipse cx=\"1100\" cy=\"20\" rx=\"0\" ry=\"5\"/>"),
        ] {
            passes(label, &mutate("</svg>", &format!("{markup}</svg>")));
        }
        let placed = "<rect class=\"placed\" x=\"1100\" y=\"20\" width=\"10\" height=\"10\"/>";
        passes("stylesheet transform moves it inside", &styled(".placed { transform: translateX(-200px); }", placed));
        passes("stylesheet display none on an ancestor", &styled("g.off { display: none; }", "<g class=\"off\"><rect x=\"1100\" y=\"20\" width=\"10\" height=\"10\"/></g>"));
        passes("stylesheet transform under a combinator", &styled(".motion-ready svg > .placed:hover { transform: none; }", placed));
        fails("stylesheet rule that only colors it", &styled(".placed { fill: #bf4520; }", placed), "past the viewBox right edge");
        fails("transform keyframes alone do not exempt it", &styled("@keyframes slide { 0% { transform: translateX(0); } }", placed), "past the viewBox right edge");
        passes("aria-hidden decorative SVG", &mutate("</body>", "<svg aria-hidden=\"true\" viewBox=\"0 0 10 10\"><rect x=\"50\" y=\"50\" width=\"5\" height=\"5\"/></svg></body>"));
    }

    #[test]
    fn a_label_wider_than_its_box_fails() {
        fails("sans node name", &mutate(">Astro Origin</text>", ">Astro Origin Server Cluster</text>"), "overflows its 160px box");
        fails("mono sublabel", &mutate(">src/content/*.mdx</text>", ">src/content/blog/posts/*.mdx</text>"), "overflows its 144px box");
        fails("end-anchored number flipped to start", &mutate("text-anchor=\"end\">01</text>", "text-anchor=\"start\">01</text>"), "overflows its 144px box");
        let box_ = "<rect x=\"0\" y=\"12\" width=\"100\" height=\"40\" fill=\"#ececec\" stroke=\"#2d3142\"/>";
        fails(
            "root svg font-size is inherited",
            &fit_svg(&format!("{box_}<text x=\"4\" y=\"32\">ABCDEFGHIJKLMNOPQRST</text>"), " font-size=\"10\""),
            "svg 1: text 'ABCDEFGHIJKLMNOPQRST' at (4, 32) is budgeted at 120px and overflows its 100px box by 24px",
        );
        let long = "<text x=\"4\" y=\"32\" font-size=\"10\">ABCDEFGHIJKLMNOPQRST</text>";
        for (label, body) in [
            ("box painted through inline style", "<rect x=\"0\" y=\"12\" width=\"100\" height=\"40\" style=\"fill:#ececec;stroke:#2d3142\"/>"),
            ("box painted by its group", "<g fill=\"#ececec\" stroke=\"#2d3142\"><rect x=\"0\" y=\"12\" width=\"100\" height=\"40\"/></g>"),
            ("stroke still draws when only the fill is transparent", "<rect x=\"0\" y=\"12\" width=\"100\" height=\"40\" fill-opacity=\"0\" stroke=\"#2d3142\"/>"),
            ("box still draws when a child resets opacity", "<g opacity=\"0.5\"><rect x=\"0\" y=\"12\" width=\"100\" height=\"40\" fill=\"#ececec\"/></g>"),
        ] {
            fails(label, &fit_svg(&format!("{body}{long}"), ""), "overflows its 100px box");
        }
    }

    #[test]
    fn text_the_budget_cannot_place_is_left_alone() {
        passes("longer name that still fits", &mutate(">Astro Origin</text>", ">Astro Origin SSR</text>"));
        passes("connector label past its paper mask", &mutate(">HTTPS</text>", ">HTTPS · TLS 1.3 · H2</text>"));
        passes(
            "free caption with no box",
            &mutate("</svg>", "<text x=\"20\" y=\"470\" font-size=\"12\">A caption with no box behind it runs as long as it likes</text></svg>"),
        );
        passes(
            "stylesheet font size",
            &styled("text.wide { font-size: 4px; }", "").replacen(">Astro Origin</text>", " class=\"wide\">Astro Origin Server Cluster</text>", 1),
        );
        let box_ = "<rect x=\"0\" y=\"12\" width=\"100\" height=\"40\" fill=\"#ececec\" stroke=\"#2d3142\"/>";
        passes("root svg text-anchor centers the label", &fit_svg(&format!("{box_}<text x=\"50\" y=\"32\" font-size=\"10\">ABCDEFGHIJ</text>"), " text-anchor=\"middle\""));
        passes(
            "box painted by a stylesheet rule",
            &styled(".box { fill: #f5f5f5; }", "<rect class=\"box\" x=\"0\" y=\"12\" width=\"100\" height=\"40\"/><text x=\"4\" y=\"32\" font-size=\"10\">ABCDEFGHIJKLMNOPQRST</text>"),
        );
        for attribute in ["dx=\"-40\"", "dy=\"2\"", "rotate=\"0\"", "textLength=\"90\""] {
            passes(attribute, &fit_svg(&format!("{box_}<text x=\"60\" y=\"32\" {attribute} font-size=\"10\">ABCDEFGHIJ</text>"), ""));
        }
        let long = "<text x=\"4\" y=\"32\" font-size=\"10\">ABCDEFGHIJKLMNOPQRST</text>";
        for hidden in ["opacity=\"0\"", "fill-opacity=\"0\"", "fill=\"rgba(0,0,0,0)\"", "fill=\"#0000\"", "fill=\"#ececec00\"", "fill=\"hsl(0 0% 50% / 0%)\""] {
            passes(hidden, &fit_svg(&format!("<rect x=\"0\" y=\"12\" width=\"100\" height=\"40\" {hidden}/>{long}"), ""));
        }
        passes(
            "label over a box inside a transparent group",
            &fit_svg(&format!("<g opacity=\"0\"><rect x=\"0\" y=\"12\" width=\"100\" height=\"40\" fill=\"#ececec\" stroke=\"#2d3142\"/></g>{long}"), ""),
        );
        for layout in ["direction=\"rtl\"", "unicode-bidi=\"bidi-override\"", "writing-mode=\"tb\"", "xml:space=\"preserve\"", "style=\"white-space:pre\"", "style=\"direction:rtl\""] {
            passes(layout, &fit_svg(&format!("{box_}<text x=\"96\" y=\"32\" {layout} font-size=\"10\">ABCDEFGHIJ</text>"), ""));
        }
        passes("root svg direction is inherited", &fit_svg(&format!("{box_}<text x=\"96\" y=\"32\" font-size=\"10\">ABCDEFGHIJ</text>"), " direction=\"rtl\""));
        passes(
            "stylesheet direction",
            &styled("text.r { direction: rtl; }", &format!("{box_}<text class=\"r\" x=\"96\" y=\"32\" font-size=\"10\">ABCDEFGHIJ</text>")),
        );
    }

    #[test]
    fn wide_characters_and_marks_follow_the_budget() {
        assert_eq!(text_advance("ab", false), 1.2);
        assert_eq!(text_advance("日本", false), 2.0);
        assert_eq!(text_advance("e\u{301}", true), 0.62);
    }
}
