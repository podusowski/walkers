use std::collections::HashMap;

use ecolor::Color32;
use emath::{Pos2, pos2};
use geo_types::{LineString, Polygon};
use log::warn;

use crate::{
    Drawables,
    expression::Context,
    render::{Geometry, Line, fill, line},
    style::{IconGeometry, IconShape, Layout, Paint},
    symbol::{Placement, Symbol, Text},
    text::Fonts,
};

/// What a symbol layer of `layout` and `paint` puts on the geometry: a text in `fonts`, the icon
/// it names out of `icons`, or both. Icons are put only on points.
#[allow(clippy::too_many_arguments)]
pub fn render(
    geometry: &Geometry<f32>,
    context: &Context,
    layout: &Layout,
    paint: &Option<Paint>,
    icons: &HashMap<String, Drawables>,
    fonts: &Fonts,
    min_zoom: Option<f32>,
    layer: usize,
) -> Vec<Symbol> {
    let mut symbols = match geometry {
        Geometry::Point(point) => label_points(
            std::slice::from_ref(point),
            context,
            layout,
            paint,
            icons,
            fonts,
        ),
        Geometry::MultiPoint(multi_point) => {
            label_points(&multi_point.0, context, layout, paint, icons, fonts)
        }
        Geometry::LineString(line_string) => on_line_strings(
            std::slice::from_ref(line_string),
            context,
            layout,
            paint,
            icons,
            fonts,
        ),
        Geometry::MultiLineString(multi_line_string) => {
            on_line_strings(&multi_line_string.0, context, layout, paint, icons, fonts)
        }
        _ => Vec::new(),
    };

    let sort_key = layout.symbol_sort_key(context);
    for symbol in &mut symbols {
        symbol.min_zoom = min_zoom;
        symbol.layer = layer;
        symbol.sort_key = sort_key;
    }
    symbols
}

/// Icons of a style, by name, painted as at `zoom`. An icon which cannot be tessellated is left
/// out.
pub(crate) fn tessellate_icons(
    icons: &HashMap<String, Vec<IconShape>>,
    zoom: u8,
) -> HashMap<String, Drawables> {
    icons
        .iter()
        .filter_map(|(name, shapes)| {
            let mut drawables = Vec::new();
            for shape in shapes {
                let painted = match &shape.geometry {
                    IconGeometry::Fill(corners) => {
                        let polygon = Polygon::new(LineString::from(corners.clone()), Vec::new());
                        let context = Context::new("Polygon".into(), Default::default(), zoom);
                        fill::render(&polygon.into(), &context, &shape.paint, &mut drawables)
                    }
                    IconGeometry::Line(points) => {
                        let line = LineString::from(points.clone());
                        let context = Context::new("LineString".into(), Default::default(), zoom);
                        line::render(&line.into(), &context, &shape.paint, &mut drawables)
                    }
                };
                if let Err(err) = painted {
                    warn!("Icon '{name}' could not be tessellated: {err}");
                    return None;
                }
            }
            Some((name.clone(), Drawables::new(drawables)))
        })
        .collect()
}

/// Put labels and icons on top of points.
fn label_points(
    points: &[geo_types::Point<f32>],
    context: &Context,
    layout: &Layout,
    paint: &Option<Paint>,
    icons: &HashMap<String, Drawables>,
    fonts: &Fonts,
) -> Vec<Symbol> {
    let text = layout.text(context).map(|text| {
        let text_size = evaluate_text_size(layout, context);
        let (halo_color, halo_width, halo_blur) = evaluate_halo(paint, context);
        Text::new(text, text_size, evaluate_text_color(paint, context), 0.0)
            .with_halo(halo_color, halo_width)
            .with_halo_blur(halo_blur)
            .with_fonts(fonts.clone())
            .with_padding(evaluate_text_padding(layout, context))
            .with_anchor(layout.anchor(context), layout.offset(context) * text_size)
    });
    let icon = layout.icon_image(context).and_then(|name| icons.get(&name));

    if text.is_none() && icon.is_none() {
        return Vec::new();
    }

    points
        .iter()
        .map(|p| Symbol {
            text: text.clone(),
            icon: icon.cloned(),
            ..Symbol::new(pos2(p.x(), p.y()))
        })
        .collect()
}

/// Put labels on top of lines, and icons along them.
fn on_line_strings(
    line_strings: &[geo_types::LineString<f32>],
    context: &Context,
    layout: &Layout,
    paint: &Option<Paint>,
    icons: &HashMap<String, Drawables>,
    fonts: &Fonts,
) -> Vec<Symbol> {
    let mut symbols = label_line_strings(line_strings, context, layout, paint, fonts);

    if let Some(icon) = layout.icon_image(context).and_then(|name| icons.get(&name)) {
        let spacing = evaluate_symbol_spacing(layout, context);
        for line_string in line_strings {
            symbols.extend(
                spaced_along(line_string, spacing)
                    .into_iter()
                    .map(|(position, angle)| Symbol::new(position).with_icon(icon.rotated(angle))),
            );
        }
    }

    symbols
}

/// Points `spacing` apart along the line, the first half of it from the line's start, with the
/// direction of the line at each, in radians. A line shorter than `spacing` has one, in its
/// middle.
fn spaced_along(line_string: &geo_types::LineString<f32>, spacing: f32) -> Vec<(Pos2, f32)> {
    let total: f32 = line_string.lines().map(|line| length(&line)).sum();
    let mut next = if total < spacing {
        total / 2.0
    } else {
        spacing / 2.0
    };
    let mut travelled = 0.0;
    let mut spaced = Vec::new();

    for line in line_string.lines() {
        let line_length = length(&line);
        if line_length == 0.0 {
            continue;
        }

        while next <= travelled + line_length {
            let along = (next - travelled) / line_length;
            let position = pos2(
                line.start.x + line.dx() * along,
                line.start.y + line.dy() * along,
            );
            spaced.push((position, line.dy().atan2(line.dx())));
            next += spacing;
        }

        travelled += line_length;
    }

    spaced
}

/// Put labels on top of lines.
fn label_line_strings(
    line_strings: &[geo_types::LineString<f32>],
    context: &Context,
    layout: &Layout,
    paint: &Option<Paint>,
    fonts: &Fonts,
) -> Vec<Symbol> {
    let Some(text) = layout.text(context) else {
        return Vec::new();
    };

    let text_size = evaluate_text_size(layout, context);
    let text_color = evaluate_text_color(paint, context);
    let (halo_color, halo_width, halo_blur) = evaluate_halo(paint, context);
    let padding = evaluate_text_padding(layout, context);

    line_strings
        .iter()
        .filter_map(|line_string| {
            // Use the longest line to fit the label.
            let line = line_string.lines().max_by_key(|line| length(line) as u32)?;
            let mid_point = midpoint(&line.start_point(), &line.end_point());
            let angle = line.slope().atan();

            Some(
                Symbol::new(pos2(mid_point.x(), mid_point.y())).with_text(
                    Text::new(text.clone(), text_size, text_color, angle)
                        .with_halo(halo_color, halo_width)
                        .with_halo_blur(halo_blur)
                        .with_fonts(fonts.clone())
                        .with_placement(Placement::Line)
                        .with_max_width(Some(length(&line)))
                        .with_padding(padding),
                ),
            )
        })
        .collect()
}

/// Distance between icons along a line, unless the style says.
const DEFAULT_SYMBOL_SPACING: f32 = 250.0;

fn evaluate_symbol_spacing(layout: &Layout, context: &Context) -> f32 {
    let Some(spacing) = &layout.symbol_spacing else {
        return DEFAULT_SYMBOL_SPACING;
    };

    match spacing.evaluate(context) {
        spacing if spacing >= 1.0 => spacing,
        spacing => {
            warn!("Symbol spacing of {spacing} is too small, using the default.");
            DEFAULT_SYMBOL_SPACING
        }
    }
}

fn evaluate_text_padding(layout: &Layout, context: &Context) -> f32 {
    layout
        .text_padding
        .as_ref()
        .map_or(0.0, |padding| padding.evaluate(context))
}

fn evaluate_text_size(layout: &Layout, context: &Context) -> f32 {
    layout
        .text_size
        .as_ref()
        .and_then(|text_size| {
            let size = text_size.evaluate(context);

            if size > 3.0 {
                Some(size)
            } else {
                warn!(
                    "{} evaluated into {size}, which is too small for text size.",
                    text_size.0
                );
                None
            }
        })
        // Default from MapLibre spec.
        .unwrap_or(12.0)
}

/// The halo's colour, width and blur. A halo is only drawn where the style asks for one; the spec
/// has no width by default.
fn evaluate_halo(paint: &Option<Paint>, context: &Context) -> (Color32, f32, f32) {
    let Some(paint) = paint else {
        return (Color32::TRANSPARENT, 0.0, 0.0);
    };

    let color = match &paint.text_halo_color {
        Some(color) => color.evaluate(context),
        None => return (Color32::TRANSPARENT, 0.0, 0.0),
    };

    let width = match &paint.text_halo_width {
        Some(width) => width.evaluate(context),
        None => 0.0,
    };

    let blur = match &paint.text_halo_blur {
        Some(blur) => blur.evaluate(context),
        None => 0.0,
    };

    (color, width, blur)
}

fn evaluate_text_color(paint: &Option<Paint>, context: &Context) -> Color32 {
    if let Some(paint) = paint
        && let Some(color) = &paint.text_color
    {
        color.evaluate(context)
    } else {
        // Default from MapLibre spec.
        Color32::BLACK
    }
}

fn length(line: &Line<f32>) -> f32 {
    (line.dx() * line.dx() + line.dy() * line.dy()).sqrt()
}

fn midpoint(p1: &geo_types::Point<f32>, p2: &geo_types::Point<f32>) -> geo_types::Point<f32> {
    geo_types::Point::new((p1.x() + p2.x()) / 2.0, (p1.y() + p2.y()) / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{geometry_type_to_str, transformed_symbols};
    use crate::symbol::place_symbols;
    use emath::TSTransform;
    use std::collections::HashMap;
    fn label(geometry: Geometry<f32>) -> Vec<Symbol> {
        label_with_paint(geometry, &None)
    }

    fn label_with_paint(geometry: Geometry<f32>, paint: &Option<Paint>) -> Vec<Symbol> {
        let context = Context::new(
            geometry_type_to_str(&geometry).to_string(),
            HashMap::from([("name".to_string(), serde_json::Value::from("Śnieżka"))]),
            12,
        );

        let layout = Layout {
            text_field: Some(crate::style::json!(["get", "name"])),
            ..Default::default()
        };

        render(
            &geometry,
            &context,
            &layout,
            paint,
            &HashMap::new(),
            &crate::style::DEFAULT_FONTS,
            None,
            0,
        )
    }

    #[test]
    fn a_halo_is_as_the_style_says() {
        use crate::style::{Color, Float, json};

        let paint = Some(Paint {
            text_halo_color: Some(Color(json!("#ffffff"))),
            text_halo_width: Some(Float(json!(1.5))),
            text_halo_blur: Some(Float(json!(2.0))),
            ..Default::default()
        });
        let symbols = label_with_paint(Geometry::Point(geo_types::Point::new(1.0, 2.0)), &paint);
        let text = symbols[0].text.as_ref().unwrap();

        assert_eq!(text.halo_color, Color32::WHITE);
        assert_eq!(text.halo_width, 1.5);
        assert_eq!(text.halo_blur, 2.0);
    }

    fn texts(symbols: &[Symbol]) -> Vec<&str> {
        symbols
            .iter()
            .filter_map(|symbol| Some(symbol.text.as_ref()?.text.as_str()))
            .collect()
    }

    /// An arrow pointing right, along the x axis, as icons drawn along lines are drawn.
    fn arrow() -> Drawables {
        Drawables::new(vec![crate::Drawable::Lines(vec![crate::Line {
            points: vec![pos2(0.0, 0.0), pos2(4.0, 0.0)],
            width: 1.0,
            color: Color32::WHITE,
            dasharray: Vec::new(),
        }])])
    }

    /// Icons which a symbol layer with an `arrow` icon, and `spacing` if given, puts along a line
    /// through `points`, as where each stands, and where its arrow's tip is from there.
    fn arrows_along(points: Vec<(f32, f32)>, spacing: Option<f32>) -> Vec<(Pos2, Pos2)> {
        let geometry = Geometry::LineString(geo_types::LineString::from(points));
        let context = Context::new("LineString".to_string(), HashMap::new(), 12);
        let layout = Layout {
            icon_image: Some(crate::style::json!("arrow")),
            symbol_spacing: spacing
                .map(|spacing| crate::style::Float(crate::style::json!(spacing))),
            ..Default::default()
        };
        let icons = HashMap::from([("arrow".to_string(), arrow())]);

        render(
            &geometry,
            &context,
            &layout,
            &None,
            &icons,
            &crate::style::DEFAULT_FONTS,
            None,
            0,
        )
        .into_iter()
        .map(|symbol| {
            let icon = symbol.icon.expect("an icon");
            let tip = match icon.drawables.as_slice() {
                [crate::Drawable::Lines(lines)] => lines[0].points[1],
                other => panic!("expected the arrow's line, got {other:?}"),
            };
            (symbol.position, tip)
        })
        .collect()
    }

    fn assert_near(actual: &[(Pos2, Pos2)], expected: &[(Pos2, Pos2)]) {
        assert_eq!(actual.len(), expected.len(), "{actual:?}");
        for ((position, tip), (expected_position, expected_tip)) in actual.iter().zip(expected) {
            assert!(
                position.distance(*expected_position) < 0.01 && tip.distance(*expected_tip) < 0.01,
                "{actual:?} is not {expected:?}"
            );
        }
    }

    #[test]
    fn icons_are_spaced_along_a_line() {
        let right = pos2(4.0, 0.0);
        assert_near(
            &arrows_along(vec![(0.0, 0.0), (1000.0, 0.0)], Some(250.0)),
            &[
                (pos2(125.0, 0.0), right),
                (pos2(375.0, 0.0), right),
                (pos2(625.0, 0.0), right),
                (pos2(875.0, 0.0), right),
            ],
        );
    }

    #[test]
    fn icons_are_250_pixels_apart_unless_the_style_says() {
        assert_eq!(arrows_along(vec![(0.0, 0.0), (600.0, 0.0)], None).len(), 2);
    }

    /// Each icon is turned to point along the line where it stands, such as an arrow showing
    /// which way the line goes.
    #[test]
    fn icons_follow_a_line_around_its_bends() {
        assert_near(
            &arrows_along(vec![(0.0, 0.0), (100.0, 0.0), (100.0, 100.0)], Some(100.0)),
            &[
                (pos2(50.0, 0.0), pos2(4.0, 0.0)),
                (pos2(100.0, 50.0), pos2(0.0, 4.0)),
            ],
        );
    }

    #[test]
    fn a_line_shorter_than_the_spacing_has_an_icon_in_its_middle() {
        assert_near(
            &arrows_along(vec![(0.0, 0.0), (0.0, -60.0)], Some(250.0)),
            &[(pos2(0.0, -30.0), pos2(0.0, -4.0))],
        );
    }

    /// MVT hands over `MultiPoint`, GeoJSON a plain `Point`, and both need labelling.
    #[test]
    fn points_are_labelled_whether_they_come_singly_or_not() {
        let point = geo_types::Point::new(1.0, 2.0);

        assert_eq!(texts(&label(Geometry::Point(point))), ["Śnieżka"]);
        assert_eq!(
            texts(&label(Geometry::MultiPoint(
                vec![point, geo_types::Point::new(3.0, 4.0)].into()
            ))),
            ["Śnieżka", "Śnieżka"]
        );
    }

    #[test]
    fn line_strings_are_labelled_whether_they_come_singly_or_not() {
        let line_string =
            geo_types::LineString::from(vec![(0.0f32, 0.0f32), (10.0, 0.0), (10.0, 10.0)]);

        assert_eq!(
            texts(&label(Geometry::LineString(line_string.clone()))),
            ["Śnieżka"]
        );
        assert_eq!(
            texts(&label(Geometry::MultiLineString(
                geo_types::MultiLineString::new(vec![line_string.clone(), line_string])
            ))),
            ["Śnieżka", "Śnieżka"]
        );
    }

    /// A street name is only drawn once the street, as seen on the screen, is long enough to
    /// hold it, the label keeping its size while the map is zoomed.
    #[test]
    fn a_street_name_waits_until_the_street_is_long_enough_to_hold_it() {
        let line_string =
            geo_types::LineString::from(vec![(0.0f32, 0.0f32), (10.0, 0.0), (10.0, 30.0)]);
        let symbols = label(Geometry::LineString(line_string));

        let placed = |scaling: f32| {
            let symbols = transformed_symbols(&symbols, TSTransform::from_scaling(scaling), 0.);
            place_symbols(symbols).len()
        };

        assert_eq!(placed(1.), 0);
        assert_eq!(placed(10.), 1);
    }

    /// The offset is in the label's own font size, as `text-offset` is.
    #[test]
    fn a_point_label_takes_its_anchor_and_offset_from_the_style() {
        let point = Geometry::Point(geo_types::Point::new(1.0, 2.0));
        let context = Context::new("Point".to_string(), HashMap::new(), 12);
        let layout: Layout = serde_json::from_value(crate::style::json!({
            "text-field": "Ślęża",
            "text-size": 10,
            "text-anchor": "top",
            "text-offset": [0, 1.5]
        }))
        .unwrap();

        let symbols = render(
            &point,
            &context,
            &layout,
            &None,
            &HashMap::new(),
            &crate::style::DEFAULT_FONTS,
            None,
            0,
        );

        match symbols.as_slice() {
            [
                Symbol {
                    text: Some(text), ..
                },
            ] => {
                assert_eq!(text.anchor, crate::symbol::Anchor::Top);
                assert_eq!(text.offset, emath::vec2(0.0, 15.0));
            }
            other => panic!("expected a single label, got {other:?}"),
        }
    }

    /// Labels are placed on the geometry, not at the origin.
    #[test]
    fn a_point_label_lands_on_the_point() {
        let symbols = label(Geometry::Point(geo_types::Point::new(1.0, 2.0)));

        match symbols.as_slice() {
            [symbol] => assert_eq!(symbol.position, pos2(1.0, 2.0)),
            other => panic!("expected a single label, got {other:?}"),
        }
    }
}
