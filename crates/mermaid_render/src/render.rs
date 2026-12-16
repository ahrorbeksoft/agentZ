//! Renders a diagram on this machine, measuring its labels with GPUI's SVG renderer, which
//! draws them after. The web app renders in its Mermaid module instead (`web.rs`).

use gpui::{SvgRenderer, SvgTextFont};
use mermaid_svg::TextFont;

#[cfg(not(target_family = "wasm"))]
use crate::MermaidTheme;

#[cfg(not(target_family = "wasm"))]
#[ztracing::instrument(skip_all)]
pub fn render_to_svg(
    source: &str,
    theme: &MermaidTheme,
    svg_renderer: &SvgRenderer,
) -> anyhow::Result<String> {
    let svg_renderer = svg_renderer.clone();
    mermaid_svg::render(
        source,
        &theme.style()?,
        std::sync::Arc::new(move |text, font| measure(&svg_renderer, text, font)),
    )
}

/// A label's width in pixels, as the SVG renderer draws it.
pub(crate) fn measure(
    svg_renderer: &SvgRenderer,
    text: &str,
    font: &TextFont<'_>,
) -> Result<f32, String> {
    let font = SvgTextFont {
        family: font.family,
        size: font.size,
        weight: font.weight,
        style: font.style,
    };
    svg_renderer
        .measure_text_width(text, &font)
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::parse_svg;
    use assets::Assets;

    use super::render_to_svg as render_mermaid;

    #[test]
    fn render_stage_applies_resvg_safe_pipeline() {
        let html_label_source =
            "classDiagram\n    class Shelter {\n        -List~Animal~ animals\n    }";
        let html_label_svg =
            render_mermaid(html_label_source, &MermaidTheme::default(), &svg_renderer())
                .expect("render failed");

        assert!(
            !html_label_svg.contains("<foreignObject"),
            "got: {html_label_svg}"
        );
        assert!(
            !html_label_svg.contains("&amp;lt;"),
            "got: {html_label_svg}"
        );

        let css_source = "sequenceDiagram\n    Alice->>Bob: Hello\n    Bob-->>Alice: Hi";
        let css_svg = render_mermaid(css_source, &MermaidTheme::default(), &svg_renderer())
            .expect("render failed");

        assert!(!css_svg.contains("@keyframes"), "got: {css_svg}");
        assert!(!css_svg.contains("@-webkit-keyframes"), "got: {css_svg}");
        assert!(!css_svg.contains(":root"), "got: {css_svg}");
        assert!(!css_svg.contains("animation:"), "got: {css_svg}");
        assert!(!css_svg.contains("animation-name:"), "got: {css_svg}");
    }

    #[test]
    fn long_flowchart_labels_render_as_wrapped_svg_text() {
        let source = "flowchart TD\n    \
            A[\"Pass 2: search transcript with annotation blocks excised, \
            map offsets back to buffer space\"] --> \
            |ambiguous or zero| B[\"Error describing where matches were found\"]";
        let svg = render_mermaid(source, &MermaidTheme::default(), &svg_renderer())
            .expect("render failed");

        assert!(!svg.contains("<foreignObject"), "got: {svg}");
        assert!(!svg.contains(
            "Pass 2: search transcript with annotation blocks excised, map offsets back to buffer space</text>"
        ));
        let wrapped_line_count = svg.matches("merman-foreignobject-fallback-text").count();
        assert!(
            wrapped_line_count > 3,
            "expected long labels to wrap onto multiple SVG text lines, got {wrapped_line_count}: {svg}"
        );
    }

    #[test]
    fn class_diagram_labels_keep_sixteen_pixel_font_size() {
        let source = r#"classDiagram
            class User {
                +String id
                +String name
                +signIn()
            }
        "#;
        let theme = MermaidTheme::default();
        let svg = render_mermaid(source, &theme, &svg_renderer()).expect("render failed");
        let tree = parse_svg(&svg);

        assert_eq!(text_font_size(tree.root(), "User"), Some(16.0));
        assert_eq!(text_font_size(tree.root(), "+String name"), Some(16.0));
    }

    #[test]
    fn mindmap_renders_drawable_svg() {
        let source = r#"mindmap
            root((Application))
                Frontend
                    Components
                    State
                    Routing
                Backend
                    API
                    Authentication
                    Jobs
                Data
                    Database
                    Cache
                    Backups
                Operations
                    Monitoring
                    Deployment
        "#;
        let theme = MermaidTheme::default();
        let svg = render_mermaid(source, &theme, &svg_renderer()).expect("render failed");
        let tree = parse_svg(&svg);

        assert!(tree.root().has_children(), "got: {svg}");
        assert!(
            text_font_size(tree.root(), "Application").is_some(),
            "got: {svg}"
        );
    }

    #[test]
    fn html_labels_fit_their_viewports() {
        let wide_members = "class User {\n    +String WWWWWWWWWWWWWWWWWWWW\n}";
        let diagrams = [
            (
                "IBM Plex Sans",
                "classDiagram\nclass A {\n    +MMMMMMMMMMMMMMMM()\n}".to_string(),
            ),
            (
                "Lilex",
                "classDiagram\nclass iiiiiiiiii {\n    +WWWWWWWW()\n}".to_string(),
            ),
            (
                "IBM Plex Sans",
                format!(
                    "classDiagram\n%%{{init: {{\"themeVariables\": {{\"fontSize\": \"1.5em\"}}}}}}%%\n{wide_members}"
                ),
            ),
            (
                "IBM Plex Sans",
                format!(
                    "classDiagram\n%%{{init: {{\"themeVariables\": {{\"fontSize\": \"64px\"}}}}}}%%\n{wide_members}"
                ),
            ),
            (
                "IBM Plex Sans",
                "stateDiagram-v2\n    [*] --> Teardown\n    Teardown : members kicked\n    Teardown : group deleted"
                    .to_string(),
            ),
            (
                "IBM Plex Sans",
                "erDiagram\n    ORDER {\n        string shipping_address_line_one\n    }".to_string(),
            ),
            (
                "IBM Plex Sans",
                "mindmap\n    root((Root))\n        First\n        second[A<br/>B]".to_string(),
            ),
            (
                "IBM Plex Sans",
                "classDiagram\nclass 顧客 {\n    +文字列 名前😀\n}".to_string(),
            ),
        ];
        let svg_renderer = svg_renderer();

        for (font_family, source) in diagrams {
            let theme = MermaidTheme {
                font_family: font_family.to_string(),
                ..MermaidTheme::default()
            };
            let svg = render_mermaid(&source, &theme, &svg_renderer).expect("render failed");
            let labels = viewport_labels(&svg);
            assert!(!labels.is_empty(), "no label viewports in: {svg}");

            for label in labels {
                let text_width = label.measured_width(&svg_renderer);
                assert!(
                    text_width <= label.viewport_width + 0.01,
                    "{:?} is {text_width}px wide in a {}px viewport of: {source}",
                    label.text,
                    label.viewport_width,
                );
            }
        }
    }

    #[test]
    fn identical_labels_with_different_fonts_get_their_own_widths() {
        let renderer = svg_renderer();
        let theme = MermaidTheme {
            font_family: "IBM Plex Sans".into(),
            ..MermaidTheme::default()
        };
        let svg = render_mermaid(
            "flowchart LR\nA[iiiiiiiiiiiiii] --> B[iiiiiiiiiiiiii]\nstyle B font-family:Lilex",
            &theme,
            &renderer,
        )
        .expect("render failed");
        let labels = viewport_labels(&svg);
        assert_eq!(labels.len(), 2);
        assert!(
            labels
                .iter()
                .any(|label| label.font_family.contains("IBM Plex Sans"))
        );
        assert!(
            labels
                .iter()
                .any(|label| label.font_family.contains("Lilex"))
        );
        for label in labels {
            let width = label.measured_width(&renderer);
            assert!(
                (label.viewport_width - width).abs() <= 1.0,
                "{}: viewport {}px, rendered text {width}px",
                label.font_family,
                label.viewport_width
            );
        }
    }

    #[test]
    fn state_descriptions_do_not_overlap() {
        let source = "stateDiagram-v2\n    [*] --> Teardown\n    Teardown : members kicked\n    Teardown : group deleted";
        let theme = MermaidTheme::default();
        let svg = render_mermaid(source, &theme, &svg_renderer()).expect("render failed");
        let tree = parse_svg(&svg);
        let bounds = |expected_text| text_node(tree.root(), expected_text).abs_bounding_box();

        let first = bounds("members kicked");
        let second = bounds("group deleted");
        assert!(
            first.bottom() <= second.top(),
            "descriptions overlap: {first:?} and {second:?}"
        );
    }

    #[test]
    fn mindmap_labels_pick_ink_for_the_node_fill() {
        let source = "mindmap\n    root((Root))\n        First\n        second[A<br/>B]";
        let theme = MermaidTheme {
            accents: std::array::from_fn(|i| {
                gpui::rgb(if i % 2 == 0 { 0 } else { 0xffffff }).into()
            }),
            ..MermaidTheme::default()
        };
        let svg = render_mermaid(source, &theme, &svg_renderer()).expect("render failed");
        let tree = parse_svg(&svg);

        for (label, light_ink) in [("First", true), ("A", false), ("B", false)] {
            let span = &text_node(tree.root(), label).chunks()[0].spans()[0];
            let Some(usvg::Paint::Color(ink)) = span.fill().map(|fill| fill.paint()) else {
                panic!("{label} has no solid text fill");
            };
            for channel in [ink.red, ink.green, ink.blue] {
                assert!(
                    if light_ink {
                        channel > 192
                    } else {
                        channel < 64
                    },
                    "{label}: {ink:?}"
                );
            }
        }
    }

    #[test]
    fn native_titles_are_bold_and_authored_label_spacing_is_preserved() {
        let theme = MermaidTheme::default();
        let render = |source| {
            let svg = render_mermaid(source, &theme, &svg_renderer()).expect("render failed");
            parse_svg(&svg)
        };

        let class_diagram = render("classDiagram\n    class User");
        let title = text_node(class_diagram.root(), "User");
        assert_eq!(title.chunks()[0].spans()[0].font().weight(), 700);

        let flowchart =
            render("flowchart LR\n    A[Label]\n    style A letter-spacing:3px,word-spacing:6px");
        let label = &text_node(flowchart.root(), "Label").chunks()[0].spans()[0];
        assert_eq!((label.letter_spacing(), label.word_spacing()), (3.0, 6.0));
    }

    #[test]
    fn diagram_directives_cannot_restyle_diagrams() {
        let sources = [
            "%%{init: {\"themeCSS\": \".node rect { fill: #abcdef; }\"}}%%\nflowchart LR\n    A --> B",
            "flowchart LR\n%%{init: {\"themeVariables\": {\"primaryColor\": \"#abcdef\", \"lineColor\": \"#abcdef\"}}}%%\n    A --> B",
        ];

        for source in sources {
            let svg = render_mermaid(source, &MermaidTheme::default(), &svg_renderer())
                .expect("render failed");
            assert_eq!(svg.matches("#abcdef").count(), 0, "{source}");
        }
    }

    #[test]
    fn edge_label_backgrounds_use_theme_color() {
        let source = "classDiagram\n    Animal <|-- Dog : inherits";
        let theme = MermaidTheme {
            background: gpui::Hsla::from(gpui::rgb(0x123456)),
            ..MermaidTheme::default()
        };
        let svg = render_mermaid(source, &theme, &svg_renderer()).expect("render failed");

        let document = usvg::roxmltree::Document::parse(&svg).expect("invalid SVG");
        let label = document
            .descendants()
            .find(|node| node.has_tag_name("text") && node.text() == Some("inherits"))
            .expect("missing edge label");
        assert!(label.prev_siblings().any(|node| {
            node.has_tag_name("rect") && node.attribute("fill") == Some("#123456")
        }));
    }

    #[test]
    fn label_viewports_do_not_clip_text() {
        let source = "classDiagram\n    class A {\n        +e\u{301}\u{302}\u{303}\u{304}\u{306}\u{307}\u{308}\u{30a}\n    }";
        let theme = MermaidTheme::default();
        let svg = render_mermaid(source, &theme, &svg_renderer()).expect("render failed");
        let tree = parse_svg(&svg);

        assert_eq!(text_nodes(tree.root()).len(), 2);
        assert_eq!(clipped_group_count(tree.root()), 0);
    }

    #[test]
    fn diagrams_with_too_much_text_to_measure_fail_to_render() {
        let source = format!(
            "flowchart TD\nA[\"{}{}\"]",
            "\u{200b}\u{200c}".repeat(20_000),
            "M ".repeat(100)
        );
        let error = render_mermaid(&source, &MermaidTheme::default(), &svg_renderer())
            .expect_err("render succeeded");

        assert_eq!(
            error.to_string(),
            "failed to measure mermaid text: the diagram has too much text"
        );
    }

    struct ViewportLabel {
        viewport_width: f32,
        text: String,
        font_family: String,
        font_size: f32,
        font_weight: String,
        font_style: String,
    }

    impl ViewportLabel {
        fn measured_width(&self, renderer: &SvgRenderer) -> f32 {
            let font = SvgTextFont {
                family: &self.font_family,
                size: self.font_size,
                weight: &self.font_weight,
                style: &self.font_style,
            };
            renderer
                .measure_text_width(&self.text, &font)
                .expect("measuring failed")
        }
    }

    fn svg_renderer() -> SvgRenderer {
        SvgRenderer::new(std::sync::Arc::new(Assets))
    }

    fn viewport_labels(svg: &str) -> Vec<ViewportLabel> {
        let document = usvg::roxmltree::Document::parse(svg).expect("invalid SVG");
        document
            .descendants()
            .filter(|node| node.has_tag_name("text"))
            .filter_map(|label| {
                let viewport = label.ancestors().find(|node| node.has_tag_name("svg"))?;
                if viewport == document.root_element() {
                    return None;
                }
                let declaration = |name| {
                    label
                        .attribute("style")
                        .expect("missing label style")
                        .split(';')
                        .filter_map(|entry| entry.split_once(':'))
                        .find(|(property, _)| property.trim() == name)
                        .expect("missing label style declaration")
                        .1
                        .trim()
                };
                Some(ViewportLabel {
                    viewport_width: viewport
                        .attribute("width")
                        .expect("missing viewport width")
                        .parse()
                        .expect("invalid viewport width"),
                    text: label
                        .descendants()
                        .filter(|node| node.is_text())
                        .filter_map(|node| node.text())
                        .collect(),
                    font_family: declaration("font-family").to_string(),
                    font_size: declaration("font-size")
                        .trim_end_matches("px")
                        .parse()
                        .expect("invalid font size"),
                    font_weight: declaration("font-weight").to_string(),
                    font_style: declaration("font-style").to_string(),
                })
            })
            .collect()
    }

    fn clipped_group_count(group: &usvg::Group) -> usize {
        group
            .children()
            .iter()
            .map(|node| match node {
                usvg::Node::Group(group) => {
                    usize::from(group.clip_path().is_some()) + clipped_group_count(group)
                }
                usvg::Node::Text(_) | usvg::Node::Path(_) | usvg::Node::Image(_) => 0,
            })
            .sum()
    }

    fn text_node<'a>(group: &'a usvg::Group, expected_text: &str) -> &'a usvg::Text {
        text_nodes(group)
            .into_iter()
            .find(|text| {
                text.chunks()
                    .iter()
                    .any(|chunk| chunk.text() == expected_text)
            })
            .expect("text is missing")
    }

    fn text_nodes(group: &usvg::Group) -> Vec<&usvg::Text> {
        group
            .children()
            .iter()
            .flat_map(|node| match node {
                usvg::Node::Group(group) => text_nodes(group),
                usvg::Node::Text(text) => vec![&**text],
                usvg::Node::Path(_) | usvg::Node::Image(_) => Vec::new(),
            })
            .collect()
    }

    fn text_font_size(group: &usvg::Group, expected_text: &str) -> Option<f32> {
        for node in group.children() {
            match node {
                usvg::Node::Group(group) => {
                    if let Some(font_size) = text_font_size(group, expected_text) {
                        return Some(font_size);
                    }
                }
                usvg::Node::Text(text) => {
                    for chunk in text.chunks() {
                        if chunk.text() == expected_text {
                            return chunk.spans().first().map(|span| span.font_size().get());
                        }
                    }
                }
                usvg::Node::Path(_) | usvg::Node::Image(_) => {}
            }
        }

        None
    }
}
