//! Section diagrams: the diagram-design skill bundled in `crates/core/diagram-design` (see its
//! `UPSTREAM`), served to the Run's agent with its interactive choices fixed in code, and the
//! diagrams it submits sanitized and checked.

use std::{borrow::Cow, collections::HashSet};

use crate::diagram_check;

/// The bundled skill's upstream version and commit, recorded on every Run.
pub const VERSION: &str = "2.6.164 (f6db0de)";

const SKILL: &str = include_str!("../diagram-design/SKILL.md");
const STYLE_GUIDE: &str = include_str!("../diagram-design/references/style-guide.md");
const PRIMITIVES_CORE: &str = include_str!("../diagram-design/references/primitives-core.md");

/// Every `references/type-*.md`, sorted by type. A test keeps this in step with the folder.
const TYPES: [(&str, &str); 50] = [
    ("architecture", include_str!("../diagram-design/references/type-architecture.md")),
    ("architecture-delta", include_str!("../diagram-design/references/type-architecture-delta.md")),
    ("axonometric-plan", include_str!("../diagram-design/references/type-axonometric-plan.md")),
    ("bar", include_str!("../diagram-design/references/type-bar.md")),
    ("data-flow", include_str!("../diagram-design/references/type-data-flow.md")),
    ("db-schema", include_str!("../diagram-design/references/type-db-schema.md")),
    ("dependency", include_str!("../diagram-design/references/type-dependency.md")),
    ("deployment", include_str!("../diagram-design/references/type-deployment.md")),
    ("dp-integration", include_str!("../diagram-design/references/type-dp-integration.md")),
    ("dp-security-matrix", include_str!("../diagram-design/references/type-dp-security-matrix.md")),
    ("er", include_str!("../diagram-design/references/type-er.md")),
    ("event-modeling", include_str!("../diagram-design/references/type-event-modeling.md")),
    ("exploded", include_str!("../diagram-design/references/type-exploded.md")),
    ("fishbone", include_str!("../diagram-design/references/type-fishbone.md")),
    ("flowchart", include_str!("../diagram-design/references/type-flowchart.md")),
    ("gantt", include_str!("../diagram-design/references/type-gantt.md")),
    ("heatmap", include_str!("../diagram-design/references/type-heatmap.md")),
    ("high-level", include_str!("../diagram-design/references/type-high-level.md")),
    ("it-state", include_str!("../diagram-design/references/type-it-state.md")),
    ("journey", include_str!("../diagram-design/references/type-journey.md")),
    ("kanban", include_str!("../diagram-design/references/type-kanban.md")),
    ("layers", include_str!("../diagram-design/references/type-layers.md")),
    ("line", include_str!("../diagram-design/references/type-line.md")),
    ("loop", include_str!("../diagram-design/references/type-loop.md")),
    ("medallion", include_str!("../diagram-design/references/type-medallion.md")),
    ("nested", include_str!("../diagram-design/references/type-nested.md")),
    ("org-chart", include_str!("../diagram-design/references/type-org-chart.md")),
    ("polar", include_str!("../diagram-design/references/type-polar.md")),
    ("process", include_str!("../diagram-design/references/type-process.md")),
    ("pyramid", include_str!("../diagram-design/references/type-pyramid.md")),
    ("quadrant", include_str!("../diagram-design/references/type-quadrant.md")),
    ("radar", include_str!("../diagram-design/references/type-radar.md")),
    ("requirement-traceability", include_str!("../diagram-design/references/type-requirement-traceability.md")),
    ("sankey", include_str!("../diagram-design/references/type-sankey.md")),
    ("sbgn", include_str!("../diagram-design/references/type-sbgn.md")),
    ("scatter", include_str!("../diagram-design/references/type-scatter.md")),
    ("sequence", include_str!("../diagram-design/references/type-sequence.md")),
    ("service-blueprint", include_str!("../diagram-design/references/type-service-blueprint.md")),
    ("state", include_str!("../diagram-design/references/type-state.md")),
    ("steps", include_str!("../diagram-design/references/type-steps.md")),
    ("story-map", include_str!("../diagram-design/references/type-story-map.md")),
    ("swimlane", include_str!("../diagram-design/references/type-swimlane.md")),
    ("timeline", include_str!("../diagram-design/references/type-timeline.md")),
    ("tree", include_str!("../diagram-design/references/type-tree.md")),
    ("treemap", include_str!("../diagram-design/references/type-treemap.md")),
    ("uml-class", include_str!("../diagram-design/references/type-uml-class.md")),
    ("unit-grid", include_str!("../diagram-design/references/type-unit-grid.md")),
    ("venn", include_str!("../diagram-design/references/type-venn.md")),
    ("wardley", include_str!("../diagram-design/references/type-wardley.md")),
    ("waterfall", include_str!("../diagram-design/references/type-waterfall.md")),
];

/// What the skill's diagrams use, and nothing that can run, load or navigate: no `<script>`,
/// `<foreignObject>`, `<a>`, `<link>`, `<iframe>` or form controls, no `on*` attributes.
const SVG_TAGS: [&str; 19] = [
    "svg", "g", "path", "rect", "line", "circle", "ellipse", "polygon", "polyline", "text", "tspan", "title", "desc",
    "defs", "marker", "pattern", "use", "clipPath", "symbol",
];
const HTML_TAGS: [&str; 17] =
    ["div", "span", "p", "h1", "h2", "h3", "ul", "li", "em", "code", "section", "article", "header", "footer", "main", "nav", "style"];
const ATTRIBUTES: [&str; 59] = [
    "class", "id", "style", "role", "aria-label", "aria-hidden", "aria-labelledby", "aria-describedby", "fill",
    "fill-opacity", "stroke", "stroke-width", "stroke-dasharray", "stroke-linecap", "stroke-linejoin", "stroke-opacity",
    "opacity", "x", "y", "x1", "y1", "x2", "y2", "cx", "cy", "r", "rx", "ry", "d", "points", "width", "height",
    "viewBox", "preserveAspectRatio", "transform", "text-anchor", "dominant-baseline", "font-size", "font-family",
    "font-weight", "font-style", "letter-spacing", "dx", "dy", "marker-end", "marker-start", "marker-mid", "refX",
    "refY", "orient", "markerWidth", "markerHeight", "markerUnits", "patternUnits", "clip-path", "pathLength",
    "xmlns", "href", "lang",
];

/// The diagram with everything that could run or load stripped: scripts, event handlers,
/// `<foreignObject>`, and any `href` that isn't a `#fragment` in the same document.
pub fn sanitize(html: &str) -> String {
    ammonia::Builder::new()
        .tags(SVG_TAGS.into_iter().chain(HTML_TAGS).collect())
        // `<style>` keeps its text; scripts go with their bodies.
        .clean_content_tags(HashSet::from(["script"]))
        .generic_attributes(ATTRIBUTES.into_iter().collect())
        .generic_attribute_prefixes(HashSet::from(["data-"]))
        .url_schemes(HashSet::new())
        .url_relative(ammonia::UrlRelative::PassThrough)
        .link_rel(None)
        .attribute_filter(|_, attr, value| match attr {
            "href" if !value.starts_with('#') => None,
            _ => Some(Cow::Borrowed(value)),
        })
        .clean(html)
        .to_string()
}

/// The skill's choices a Run can't ask about, fixed here. They override the skill's own text.
const FIXED: &str = "Fixed choices for every diagram in this Review. They override anything the guidance below says:
- Skip the first-time setup gate and onboarding, and never ask the user anything: nobody can answer.
- Output: one self-contained HTML document at size preset doc-inline, `viewBox=\"0 0 960 600\"`.
- Detail level: balanced.
- Fonts: system fonts only, with no Google Fonts link or any other remote asset (see the style guide's font source section).
- Static: no animation, no motion markup and no scripts.
- Don't write files or export: submit the whole HTML with set_section_diagram, which checks it and names any problem to fix.

The skin: the app's own, and the only one. It replaces every skin, palette, font link and type size in the style guide; keep the guide's roles, layout and width budget.
- Colours: only these tokens, written as CSS custom properties (in a `style` attribute, a `<style>` rule or a paint attribute). Never a hex, rgb(), hsl() or named colour: the app supplies light and dark values, so the diagram follows the reader's theme. For a tint use fill-opacity or stroke-opacity, or color-mix() of a token with transparent.
  - `var(--paper)`: page background, default node fill (also where the guide says white).
  - `var(--paper-2)`: diagram container, secondary fill.
  - `var(--ink)`: primary text, primary stroke.
  - `var(--ink-strong)`: text on accent fills.
  - `var(--muted)`, `var(--soft)`: secondary text, sublabels, default arrow stroke.
  - `var(--rule)`: hairlines. `var(--rule-solid)`: stronger borders, baselines.
  - `var(--accent)`: the focal element, 1–2 per diagram. `var(--accent-tint)`: focal fill.
  - `var(--link)`: HTTP/API and external arrows; always dashed (`stroke-dasharray=\"4,3\"`), since it is the muted colour, not a second hue.
- One accent. No red, amber, green or violet, which mean status in the app; no series palette (series use ink, muted and accent at opacity steps).
- Accent as text only on paper; on paper-2 use accent as a stroke only.
- Fonts, with no font link (the app supplies them): title `font-family=\"'Atkinson Hyperlegible Next', system-ui, sans-serif\"` weight 700; names the same family, 600; sublabels, eyebrows and arrow labels `'Atkinson Hyperlegible Mono', ui-monospace, monospace`; callouts the Next family italic 400.
- Sizes in px, where one viewBox unit is one px: title 22, names 14, everything else 12. Nothing below 12. Set `font-size` on each `<text>` or its group so the check can measure the label, and size boxes for these sizes with the width budget.";

/// What the agent needs to draw a `kind` diagram: the fixed choices, SKILL.md, the style guide,
/// the core primitives and that type's reference.
pub fn guide(kind: &str) -> Result<String, String> {
    // Only a listed type: the name never picks anything else.
    let Some((_, reference)) = TYPES.iter().find(|(t, _)| *t == kind) else {
        let types: Vec<&str> = TYPES.iter().map(|(t, _)| *t).collect();
        return Err(format!("There is no diagram type {kind:?}; pick one of {}.", types.join(", ")));
    };
    let mut out = format!("{FIXED}\n");
    let type_file = format!("references/type-{kind}.md");
    for (file, text) in
        [("SKILL.md", SKILL), ("references/style-guide.md", STYLE_GUIDE), ("references/primitives-core.md", PRIMITIVES_CORE), (&type_file, reference)]
    {
        out.push_str(&format!("\n\n<file path=\"{file}\">\n{text}\n</file>"));
    }
    Ok(out)
}

/// Checks `html` (already sanitized) as one whole document. Err: the problems to fix.
pub fn check(html: &str) -> Result<(), String> {
    // `sanitize` keeps only the body; the check wants a whole document ending in `</html>`.
    let document = format!("<!doctype html><html><body>{html}</body></html>\n");
    let mut problems = diagram_check::check(&document);
    problems.extend(diagram_check::check_skin(&document));
    if problems.is_empty() {
        return Ok(());
    }
    let lines: Vec<String> = problems.iter().map(|p| format!("  - {p}")).collect();
    Err(format!("The diagram check failed; fix these and submit it again:\n{}", lines.join("\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-box diagram drawn in the skin; `label` is the box's text element.
    fn skinned(label: &str) -> String {
        sanitize(&format!(
            r#"<svg viewBox="0 0 960 600" role="img" aria-labelledby="d-title d-desc"><title id="d-title">Box</title><desc id="d-desc">One box</desc>
<rect x="0" y="0" width="100%" height="100%" style="fill:var(--paper)"/>
<rect x="40" y="40" width="160" height="40" rx="6" style="fill:var(--paper-2);stroke:var(--ink)"/>
{label}</svg>"#
        ))
    }

    fn fails_with(html: &str, needle: &str) {
        let err = check(html).expect_err("the check should fail");
        assert!(err.contains(needle), "{err}");
    }

    #[test]
    fn a_skinned_diagram_passes() {
        check(&skinned(r#"<text x="120" y="64" font-size="14" text-anchor="middle" style="fill:var(--ink)">Name</text>"#)).unwrap();
    }

    #[test]
    fn the_text_fit_check_measures_boxes_painted_with_skin_tokens() {
        let long = r#"<text x="48" y="64" font-size="14" style="fill:var(--ink)">A name far too long for its box</text>"#;
        fails_with(&skinned(long), "overflows its 160px box");
    }

    #[test]
    fn literal_colours_fail() {
        for (label, markup) in [
            ("hex attribute", r##"<line x1="0" y1="0" x2="8" y2="8" stroke="#2f6fdb"/>"##),
            ("hex in style", r##"<circle cx="300" cy="300" r="8" style="fill:#FFF"/>"##),
            ("rgb in a stylesheet", r##"<style>.edge { stroke: rgb(47 111 219); }</style>"##),
            ("named colour", r##"<circle cx="300" cy="300" r="8" fill="red"/>"##),
            ("hex inside a border shorthand", r##"<style>svg { border: 1px solid #ccc; }</style>"##),
        ] {
            let err = check(&skinned(markup)).expect_err(label);
            assert!(err.contains("literal colour"), "{label}: {err}");
        }
    }

    #[test]
    fn the_guide_hands_over_the_app_skin_instead_of_the_default_one() {
        let guide = guide("flowchart").unwrap();
        let fixed = guide.split("<file").next().unwrap();
        assert!(!fixed.contains("default skin"));
        for token in ["paper", "paper-2", "ink", "ink-strong", "muted", "soft", "rule", "rule-solid", "accent", "accent-tint", "link"] {
            assert!(fixed.contains(&format!("`var(--{token})`")), "{token}");
        }
    }

    #[test]
    fn text_below_12px_fails() {
        for (label, markup, size) in [
            ("attribute", r#"<text x="300" y="300" font-size="9" style="fill:var(--muted)">PORT</text>"#, "font-size 9 "),
            ("inline style", r#"<text x="300" y="300" style="font-size: 11.5px; fill:var(--muted)">PORT</text>"#, "font-size 11.5 "),
            ("stylesheet in rem", r#"<style>.eyebrow { font-size: 0.66rem; }</style>"#, "font-size 10.56 "),
        ] {
            let err = check(&skinned(markup)).expect_err(label);
            assert!(err.contains(size) && err.contains("below the 12px floor"), "{label}: {err}");
        }
        check(&skinned(r#"<text x="300" y="300" font-size="12" style="fill:var(--muted)">PORT</text>"#)).unwrap();
    }

    #[test]
    fn text_and_fragment_references_are_not_colours() {
        let markup = r##"<text x="120" y="64" font-size="14" text-anchor="middle" style="fill:var(--ink)">PR #123</text>
<line x1="300" y1="300" x2="340" y2="300" stroke="currentColor" marker-end="url(#add)" style="stroke:color-mix(in srgb, var(--ink) 30%, transparent)"/>"##;
        check(&skinned(markup)).unwrap();
    }

    #[test]
    fn the_type_list_matches_the_bundled_references() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/diagram-design/references");
        let mut found: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.unwrap().file_name().to_str()?.strip_prefix("type-")?.strip_suffix(".md").map(str::to_owned))
            .collect();
        found.sort();
        assert_eq!(TYPES.map(|(t, _)| t.to_owned()).to_vec(), found);
    }
}
