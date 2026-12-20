//! Features which a style draws at a position.

use std::{cmp::Reverse, collections::HashMap, sync::Arc};

use emath::{Rect, TSTransform, pos2};
use geo::{Contains as _, CoordNum, Distance as _, Euclidean, MapCoords as _};
use geo_types::{LineString, Point, Polygon};
use rstar::AABB;

use crate::{
    Feature, FoundFeature, MercatorProjection, Pixels, Position, Projection as _, SourceData,
    Style, StyleLayer, TileData, TiledSource,
    expression::Context,
    geo_types::Coord,
    render::{self, Geometry, symbol::tessellate_icons},
    style::{Filter, Layout, SourceLayer},
    styled_sources::Kind,
    tiles::{
        LABEL_MARGIN, TileId,
        apply_style::{Decoded, decode},
        grid::{TILE_SIZE, style_zoom, tile_id_at, total_pixels, total_tiles},
        interpolate_from_lower_zoom,
    },
    untiled::Untiled,
};

/// How far from what is drawn, in points, a position still hits it.
const TOLERANCE: f32 = 6.0;

/// How high a style layer draws a feature. Labels are above everything else, and a higher layer is
/// above a lower one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Hit {
    label: bool,
    layer: usize,
}

/// Where features are looked for: a position, and how far from what is drawn it may be, in the
/// pixels of the features.
struct Probe {
    at: Point<f32>,
    tolerance: f32,
}

/// Areas the style's icons take around where they stand, by name.
type IconAreas = HashMap<String, Rect>;

/// Features which the style draws at `position`, with the map at `zoom`, topmost first. Each
/// source comes with its name, and the indices of the style's layers drawing from it.
pub(crate) fn features_at<'a>(
    style: &Style,
    sources: impl IntoIterator<Item = (&'a str, &'a mut Kind, Vec<usize>)>,
    position: Position,
    zoom: f64,
) -> Vec<FoundFeature> {
    let mut found: Vec<(Hit, FoundFeature)> = sources
        .into_iter()
        .flat_map(|(name, source, layers)| match source {
            Kind::Tiled(source) => in_tiles(source.as_mut(), name, style, &layers, position, zoom),
            Kind::Untiled(source) => in_untiled(source, name, style, &layers, position, zoom),
        })
        .collect();

    // Stable, so that of those drawn by the same layer, the ones drawn later stay first.
    found.sort_by_key(|(hit, _)| Reverse(*hit));
    found.into_iter().map(|(_, feature)| feature).collect()
}

/// Features of the tile under `position`, which `layers` of the style draw there, with the map at
/// `zoom`. The source is called `name`. Within a tile, those drawn later come first. A tile the
/// source does not have ready gives none.
fn in_tiles(
    source: &mut dyn TiledSource,
    name: &str,
    style: &Style,
    layers: &[usize],
    position: Position,
    zoom: f64,
) -> Vec<(Hit, FoundFeature)> {
    let (Some(&first), Some(&last)) = (layers.first(), layers.last()) else {
        return Vec::new();
    };
    let tile_size = source.tile_size();
    let Some((tile_id, style_zoom, data)) = tile_under(source, position, zoom) else {
        return Vec::new();
    };
    let Ok(Decoded::Features(decoded)) =
        decode(&data, style, first..last + 1, style_zoom, tile_size)
    else {
        return Vec::new();
    };

    // Points on the screen for each pixel of the tile.
    let scale = (total_pixels(zoom) / (total_tiles(tile_id.zoom) as f64 * tile_size as f64)) as f32;

    // The position, the tolerance and the icons go into the tile's pixels, where the features
    // are.
    let (_, along) = TileId::at(position, tile_id.zoom);
    let probe = Probe {
        at: Point::new(along.x * tile_size as f32, along.y * tile_size as f32),
        tolerance: TOLERANCE / scale,
    };
    let icons = icon_areas(style, style_zoom, scale.recip());

    let mut found = Vec::new();
    for layer in &decoded {
        for (geometry, context) in layer.features.iter().rev() {
            let feature = (geometry, context);
            if let Some(hit) = hit(style, &icons, layers, &layer.name, feature, &probe) {
                let feature = FoundFeature {
                    source: name.to_owned(),
                    source_layer: layer.name.clone(),
                    feature: Feature {
                        geometry: in_lon_lat(
                            &nearest_part(geometry, &probe.at, geometry),
                            tile_id,
                            tile_size,
                        ),
                        properties: context.properties().clone(),
                    },
                };
                found.push((hit, feature));
            }
        }
    }
    found
}

/// Features of the untiled source, which `layers` of the style draw at `position`, with the map at
/// `zoom`. The source is called `name`. Those drawn later come first.
fn in_untiled(
    source: &mut Untiled,
    name: &str,
    style: &Style,
    layers: &[usize],
    position: Position,
    zoom: f64,
) -> Vec<(Hit, FoundFeature)> {
    let (Some(&first), Some(&last)) = (layers.first(), layers.last()) else {
        return Vec::new();
    };

    // Untiled data is styled in points on the screen. Here, the position is at (0, 0).
    let center = MercatorProjection.project(position, zoom);
    let probe = Probe {
        at: Point::new(0., 0.),
        tolerance: TOLERANCE,
    };
    let style_zoom = style_zoom(zoom);
    let icons = icon_areas(style, style_zoom, 1.0);

    let corner = |offset: f64| {
        let corner = MercatorProjection
            .unproject(Pixels::new(center.x() + offset, center.y() + offset), zoom);
        [corner.x(), corner.y()]
    };
    let margin = LABEL_MARGIN as f64;
    let area = AABB::from_corners(corner(-margin), corner(margin));

    let mut found = Vec::new();
    for (layer, feature) in source
        .features_within(style, first..last + 1, area)
        .into_iter()
        .rev()
    {
        let geometry = feature.geometry.map_coords(|coord| {
            let pixels = MercatorProjection.project(Position::new(coord.x, coord.y), zoom);
            Coord {
                x: (pixels.x() - center.x()) as f32,
                y: (pixels.y() - center.y()) as f32,
            }
        });
        let context = Context::new(
            render::geometry_type_to_str(&geometry).to_owned(),
            feature.properties.clone(),
            style_zoom,
        );
        if let Some(hit) = hit(style, &icons, layers, layer, (&geometry, &context), &probe) {
            let feature = FoundFeature {
                source: name.to_owned(),
                source_layer: layer.to_owned(),
                feature: Feature {
                    geometry: nearest_part(&geometry, &probe.at, &feature.geometry),
                    properties: feature.properties.clone(),
                },
            };
            found.push((hit, feature));
        }
    }
    found
}

/// The tile the source has under `position`, the zoom it is styled at, and its data. Past the
/// source's last zoom level, and where it has no such tile, a tile of a lower zoom level stands
/// in, as when drawing.
fn tile_under(
    source: &mut dyn TiledSource,
    position: Position,
    zoom: f64,
) -> Option<(TileId, u8, Arc<SourceData>)> {
    let pixels = MercatorProjection.project(position, zoom);
    let wanted = tile_id_at(pixels, zoom, source.tile_size());

    let mut tile_id = interpolate_from_lower_zoom(wanted, wanted.zoom.min(source.max_zoom())).0;

    loop {
        match source.data(tile_id) {
            TileData::Ready(data) => return Some((tile_id, wanted.zoom, data)),
            TileData::Loading => return None,
            TileData::Missing => {
                tile_id = interpolate_from_lower_zoom(tile_id, tile_id.zoom.checked_sub(1)?).0;
            }
        }
    }
}

/// Areas of the style's icons, painted as at `zoom`, scaled by `scale`.
fn icon_areas(style: &Style, zoom: u8, scale: f32) -> IconAreas {
    tessellate_icons(&style.icons, zoom)
        .into_iter()
        .map(|(name, icon)| {
            let transform = TSTransform::from_scaling(scale) * icon.transform;
            (name, transform.mul_rect(icon.bounds()))
        })
        .collect()
}

/// The topmost of `layers` of the style which draws the feature over the probe. The feature is of
/// the source layer called `name`.
fn hit(
    style: &Style,
    icons: &IconAreas,
    layers: &[usize],
    name: &str,
    feature: (&Geometry<f32>, &Context),
    probe: &Probe,
) -> Option<Hit> {
    layers
        .iter()
        .map(|&index| (index, &style.layers[index]))
        .filter(|(_, layer)| draws_over(layer, icons, name, feature, probe))
        .map(|(index, layer)| Hit {
            label: matches!(layer, StyleLayer::Symbol { .. }),
            layer: index,
        })
        .max()
}

/// Whether the style layer draws the feature, of the source layer called `name`, over the probe.
fn draws_over(
    layer: &StyleLayer,
    icons: &IconAreas,
    name: &str,
    (geometry, context): (&Geometry<f32>, &Context),
    probe: &Probe,
) -> bool {
    let selects = |source_layer: &SourceLayer, filter: &Option<Filter>| {
        source_layer.matches(name) && filter.as_ref().is_none_or(|filter| filter.matches(context))
    };

    match layer {
        StyleLayer::Fill {
            source_layer,
            filter,
            paint,
            ..
        } => {
            selects(source_layer, filter)
                // Not drawn without a color.
                && paint.fill_color.is_some()
                && filled(geometry, &probe.at)
        }
        StyleLayer::Line {
            source_layer,
            filter,
            paint,
            ..
        } => {
            let width = || {
                paint
                    .line_width
                    .as_ref()
                    .map_or(1.0, |width| width.evaluate(context))
            };
            selects(source_layer, filter)
                && stroked(geometry, &probe.at, width() / 2.0 + probe.tolerance)
        }
        StyleLayer::Symbol {
            source_layer,
            minzoom,
            filter,
            layout,
            ..
        } => {
            selects(source_layer, filter)
                && minzoom.is_none_or(|minzoom| context.zoom() as f32 >= minzoom)
                && labelled(geometry, context, layout, icons, probe)
        }
        // Circle layers are not drawn, and the other kinds draw no features.
        _ => false,
    }
}

/// Whether `point` is inside an area of the geometry.
fn filled(geometry: &Geometry<f32>, point: &Point<f32>) -> bool {
    match geometry {
        Geometry::Polygon(polygon) => polygon.contains(point),
        Geometry::MultiPolygon(multi_polygon) => multi_polygon.contains(point),
        Geometry::GeometryCollection(collection) => {
            collection.iter().any(|geometry| filled(geometry, point))
        }
        _ => false,
    }
}

/// Whether `point` is within `distance` of a line of the geometry, or of an area's outline.
fn stroked(geometry: &Geometry<f32>, point: &Point<f32>, distance: f32) -> bool {
    let near = |line_string: &LineString<f32>| Euclidean.distance(point, line_string) <= distance;
    let near_rings =
        |polygon: &Polygon<f32>| near(polygon.exterior()) || polygon.interiors().iter().any(near);

    match geometry {
        Geometry::LineString(line_string) => near(line_string),
        Geometry::MultiLineString(multi_line_string) => multi_line_string.iter().any(near),
        Geometry::Polygon(polygon) => near_rings(polygon),
        Geometry::MultiPolygon(multi_polygon) => multi_polygon.iter().any(near_rings),
        _ => false,
    }
}

/// Whether a symbol layer of `layout` puts a text or an icon over the probe. Around a point it is
/// the icon's area, or the tolerance around the point. Along a line it is the tolerance around
/// the line.
fn labelled(
    geometry: &Geometry<f32>,
    context: &Context,
    layout: &Layout,
    icons: &IconAreas,
    probe: &Probe,
) -> bool {
    let icon = layout.icon_image(context).and_then(|name| icons.get(&name));
    if icon.is_none() && layout.text(context).is_none() {
        return false;
    }

    let area = |point: &Point<f32>| {
        icon.copied()
            .unwrap_or(Rect::ZERO)
            .translate(emath::vec2(point.x(), point.y()))
            .expand(probe.tolerance)
            .contains(pos2(probe.at.x(), probe.at.y()))
    };

    match geometry {
        Geometry::Point(point) => area(point),
        Geometry::MultiPoint(multi_point) => multi_point.iter().any(area),
        Geometry::LineString(_) | Geometry::MultiLineString(_) => {
            stroked(geometry, &probe.at, probe.tolerance)
        }
        _ => false,
    }
}

/// The part of a multi-geometry nearest to `point`, and any other geometry as it is. `pixels` is
/// the same geometry, in the pixels `point` is in. Tiles merge features with the same properties
/// into one, such as all buildings of the same height.
fn nearest_part<T: CoordNum>(
    pixels: &Geometry<f32>,
    point: &Point<f32>,
    geometry: &Geometry<T>,
) -> Geometry<T> {
    fn nearest<P>(parts: &[P], distance: impl Fn(&P) -> f32) -> Option<usize> {
        (0..parts.len()).min_by(|&a, &b| distance(&parts[a]).total_cmp(&distance(&parts[b])))
    }

    let part = match (pixels, geometry) {
        (Geometry::MultiPoint(pixels), Geometry::MultiPoint(parts)) => {
            nearest(&pixels.0, |part| Euclidean.distance(point, part))
                .map(|index| Geometry::Point(parts.0[index]))
        }
        (Geometry::MultiLineString(pixels), Geometry::MultiLineString(parts)) => {
            nearest(&pixels.0, |part| Euclidean.distance(point, part))
                .map(|index| Geometry::LineString(parts.0[index].clone()))
        }
        (Geometry::MultiPolygon(pixels), Geometry::MultiPolygon(parts)) => {
            nearest(&pixels.0, |part| Euclidean.distance(point, part))
                .map(|index| Geometry::Polygon(parts.0[index].clone()))
        }
        _ => None,
    };
    part.unwrap_or_else(|| geometry.clone())
}

/// `geometry`, in pixels of the tile `tile_id`, `tile_size` wide, in longitude and latitude.
fn in_lon_lat(geometry: &Geometry<f32>, tile_id: TileId, tile_size: u32) -> Geometry<f64> {
    // The zoom level at which the whole world is as many pixels wide as the tiles' grid.
    let zoom = tile_id.zoom as f64 + (tile_size as f64 / TILE_SIZE as f64).log2();
    let origin = tile_id.project(tile_size as f64);

    geometry.map_coords(|coord| {
        let position = MercatorProjection.unproject(
            Pixels::new(origin.x() + coord.x as f64, origin.y() + coord.y as f64),
            zoom,
        );
        Coord {
            x: position.x(),
            y: position.y(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use emath::Pos2;

    const TOLERANCE: f32 = 5.0;

    fn style(style: serde_json::Value) -> Style {
        serde_json::from_value(style).unwrap()
    }

    fn layers(layers: serde_json::Value) -> Style {
        style(serde_json::json!({ "layers": layers }))
    }

    fn context(geometry: &Geometry<f32>) -> Context {
        Context::new(
            crate::render::geometry_type_to_str(geometry).to_owned(),
            [("kind".to_owned(), crate::Value::from("peak"))].into(),
            12,
        )
    }

    /// The topmost layer of the style drawing `geometry` of the `poi` layer over `position`.
    fn hit_at(style: &Style, geometry: Geometry<f32>, position: Pos2) -> Option<Hit> {
        let probe = Probe {
            at: Point::new(position.x, position.y),
            tolerance: TOLERANCE,
        };
        let layers: Vec<usize> = (0..style.layers.len()).collect();
        hit(
            style,
            &icon_areas(style, 12, 1.0),
            &layers,
            "poi",
            (&geometry, &context(&geometry)),
            &probe,
        )
    }

    fn point() -> Geometry<f32> {
        Geometry::Point(Point::new(100., 100.))
    }

    /// A square from (0, 0) to (100, 100), with a square hole from (40, 40) to (60, 60).
    fn square_with_a_hole() -> Geometry<f32> {
        let ring = |from: f32, to: f32| {
            LineString::from(vec![
                (from, from),
                (to, from),
                (to, to),
                (from, to),
                (from, from),
            ])
        };
        Geometry::Polygon(Polygon::new(ring(0., 100.), vec![ring(40., 60.)]))
    }

    fn line() -> Geometry<f32> {
        Geometry::LineString(LineString::from(vec![(0., 0.), (100., 0.)]))
    }

    fn label() -> serde_json::Value {
        serde_json::json!([{
            "type": "symbol",
            "source-layer": "poi",
            "layout": { "text-field": "Śnieżka" }
        }])
    }

    const LABEL: Option<Hit> = Some(Hit {
        label: true,
        layer: 0,
    });

    const NOT_A_LABEL: Option<Hit> = Some(Hit {
        label: false,
        layer: 0,
    });

    #[test]
    fn a_text_on_a_point_is_hit_around_the_point() {
        let style = layers(label());

        assert_eq!(hit_at(&style, point(), pos2(100., 104.)), LABEL);
        assert_eq!(hit_at(&style, point(), pos2(100., 106.)), None);
    }

    #[test]
    fn an_icon_is_hit_anywhere_on_it() {
        let style = style(serde_json::json!({
            "icons": {
                "peak": [{ "fill": [[-20, -20], [20, -20], [20, 20], [-20, 20]], "fill-color": "#ff0000" }]
            },
            "layers": [{
                "type": "symbol",
                "source-layer": "poi",
                "layout": { "icon-image": "peak" }
            }]
        }));

        assert_eq!(hit_at(&style, point(), pos2(118., 82.)), LABEL);
        assert_eq!(hit_at(&style, point(), pos2(124., 100.)), LABEL);
        assert_eq!(hit_at(&style, point(), pos2(126., 100.)), None);
    }

    #[test]
    fn a_symbol_with_neither_text_nor_icon_is_not_hit() {
        let style = layers(serde_json::json!([{
            "type": "symbol",
            "source-layer": "poi",
            "layout": { "icon-image": "volcano" }
        }]));

        assert_eq!(hit_at(&style, point(), pos2(100., 100.)), None);
    }

    #[test]
    fn a_symbol_below_its_minzoom_is_not_hit() {
        let style = layers(serde_json::json!([{
            "type": "symbol",
            "source-layer": "poi",
            "minzoom": 13,
            "layout": { "text-field": "Śnieżka" }
        }]));

        assert_eq!(hit_at(&style, point(), pos2(100., 100.)), None);
    }

    #[test]
    fn a_text_along_a_line_is_hit_near_the_line() {
        let style = layers(label());

        assert_eq!(hit_at(&style, line(), pos2(30., 4.)), LABEL);
        assert_eq!(hit_at(&style, line(), pos2(30., 6.)), None);
    }

    #[test]
    fn a_line_is_hit_within_half_its_width_and_the_tolerance() {
        let style = layers(serde_json::json!([{
            "type": "line",
            "source-layer": "poi",
            "paint": { "line-width": 4 }
        }]));

        assert_eq!(hit_at(&style, line(), pos2(50., 6.5)), NOT_A_LABEL);
        assert_eq!(hit_at(&style, line(), pos2(50., 7.5)), None);
    }

    #[test]
    fn a_line_layer_is_hit_along_an_area_outline_only() {
        let style =
            layers(serde_json::json!([{ "type": "line", "source-layer": "poi", "paint": {} }]));

        assert_eq!(
            hit_at(&style, square_with_a_hole(), pos2(2., 50.)),
            NOT_A_LABEL
        );
        assert_eq!(
            hit_at(&style, square_with_a_hole(), pos2(42., 50.)),
            NOT_A_LABEL
        );
        assert_eq!(hit_at(&style, square_with_a_hole(), pos2(20., 50.)), None);
    }

    #[test]
    fn a_fill_is_hit_inside_the_area_but_not_its_holes() {
        let style = layers(serde_json::json!([{
            "type": "fill",
            "source-layer": "poi",
            "paint": { "fill-color": "#00ff00" }
        }]));

        assert_eq!(
            hit_at(&style, square_with_a_hole(), pos2(20., 50.)),
            NOT_A_LABEL
        );
        assert_eq!(hit_at(&style, square_with_a_hole(), pos2(50., 50.)), None);
        assert_eq!(hit_at(&style, square_with_a_hole(), pos2(150., 50.)), None);
    }

    #[test]
    fn a_fill_without_a_color_is_not_hit() {
        let style =
            layers(serde_json::json!([{ "type": "fill", "source-layer": "poi", "paint": {} }]));

        assert_eq!(hit_at(&style, square_with_a_hole(), pos2(20., 50.)), None);
    }

    #[test]
    fn a_circle_layer_is_not_hit_as_it_is_not_drawn() {
        let style = Style {
            layers: vec![StyleLayer::Circle {
                source: None,
                source_layer: "poi".into(),
                filter: None,
            }],
            ..Default::default()
        };

        assert_eq!(hit_at(&style, point(), pos2(100., 100.)), None);
    }

    #[test]
    fn a_feature_of_another_source_layer_is_not_hit() {
        let style = layers(serde_json::json!([{
            "type": "symbol",
            "source-layer": "water_name",
            "layout": { "text-field": "Odra" }
        }]));

        assert_eq!(hit_at(&style, point(), pos2(100., 100.)), None);
    }

    #[test]
    fn a_feature_the_filter_leaves_out_is_not_hit() {
        let style = layers(serde_json::json!([{
            "type": "symbol",
            "source-layer": "poi",
            "filter": ["==", ["get", "kind"], "volcano"],
            "layout": { "text-field": "Śnieżka" }
        }]));

        assert_eq!(hit_at(&style, point(), pos2(100., 100.)), None);
    }

    #[test]
    fn the_topmost_layer_is_the_hit() {
        let style = layers(serde_json::json!([
            { "type": "fill", "source-layer": "poi", "paint": { "fill-color": "#00ff00" } },
            { "type": "line", "source-layer": "poi", "paint": {} }
        ]));

        assert_eq!(
            hit_at(&style, square_with_a_hole(), pos2(1., 50.)),
            Some(Hit {
                label: false,
                layer: 1
            })
        );
    }

    /// Features found in an untiled source.
    mod untiled {
        use super::super::*;
        use crate::{FeatureLayer, MemorySource, StyledSources};

        const ZOOM: f64 = 15.0;

        fn rynek() -> Position {
            Position::new(17.0321, 51.1101)
        }

        /// `position`, moved right by `x` and down by `y` points on the screen.
        fn moved(position: Position, x: f64, y: f64) -> Position {
            let pixels = MercatorProjection.project(position, ZOOM);
            MercatorProjection.unproject(Pixels::new(pixels.x() + x, pixels.y() + y), ZOOM)
        }

        fn place(position: Position, name: &str) -> Feature {
            Feature::new(position).with_property("name", name)
        }

        /// Names of places, as text, and areas, filled.
        fn places(source: MemorySource) -> StyledSources {
            let style: Style = serde_json::from_value(serde_json::json!({
                "layers": [
                    {
                        "type": "fill",
                        "source-layer": "areas",
                        "paint": { "fill-color": "#808080" }
                    },
                    {
                        "type": "symbol",
                        "source-layer": "places",
                        "layout": { "text-field": ["get", "name"] }
                    }
                ]
            }))
            .unwrap();
            StyledSources::new(style, egui::Context::default()).with_source("journal", source)
        }

        fn names(found: &[FoundFeature]) -> Vec<&crate::Value> {
            found
                .iter()
                .map(|found| &found.feature.properties["name"])
                .collect()
        }

        #[test]
        fn a_feature_is_found_as_it_is() {
            let feature = place(rynek(), "Rynek");
            let source =
                MemorySource::new(vec![FeatureLayer::new("places", vec![feature.clone()])]);

            assert_eq!(
                places(source).features_at(rynek(), ZOOM),
                [FoundFeature {
                    source: "journal".to_owned(),
                    source_layer: "places".to_owned(),
                    feature,
                }]
            );
        }

        #[test]
        fn a_feature_is_found_within_the_tolerance_only() {
            let source = MemorySource::new(vec![FeatureLayer::new(
                "places",
                vec![place(rynek(), "Rynek")],
            )]);
            let mut places = places(source);

            assert_eq!(places.features_at(moved(rynek(), 5.0, 0.0), ZOOM).len(), 1);
            assert!(
                places
                    .features_at(moved(rynek(), 7.0, 0.0), ZOOM)
                    .is_empty()
            );
        }

        #[test]
        fn an_area_is_found_far_from_its_corners() {
            let corner = |x, y| moved(rynek(), x, y);
            let area = Polygon::new(
                LineString::from(vec![
                    corner(-1000., -1000.),
                    corner(1000., -1000.),
                    corner(1000., 1000.),
                    corner(-1000., 1000.),
                    corner(-1000., -1000.),
                ]),
                Vec::new(),
            );
            let source = MemorySource::new(vec![FeatureLayer::new(
                "areas",
                vec![Feature::new(area).with_property("name", "Wrocław")],
            )]);

            assert_eq!(
                names(&places(source).features_at(rynek(), ZOOM)),
                [&crate::Value::from("Wrocław")]
            );
        }

        #[test]
        fn of_features_drawn_by_the_same_layer_the_last_drawn_is_first() {
            let source = MemorySource::new(vec![FeatureLayer::new(
                "places",
                vec![place(rynek(), "Rynek"), place(rynek(), "Ratusz")],
            )]);

            assert_eq!(
                names(&places(source).features_at(rynek(), ZOOM)),
                [&crate::Value::from("Ratusz"), &crate::Value::from("Rynek")]
            );
        }

        #[test]
        fn only_the_part_of_a_multi_point_under_the_position_is_found() {
            let far = moved(rynek(), 100.0, 0.0);
            let both = geo_types::MultiPoint::new(vec![far, rynek()]);
            let source = MemorySource::new(vec![FeatureLayer::new(
                "places",
                vec![Feature::new(both).with_property("name", "Rynek")],
            )]);

            let found = places(source).features_at(rynek(), ZOOM);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].feature.geometry, Geometry::Point(rynek()));
        }

        #[test]
        fn new_data_of_a_source_is_found() {
            let source = MemorySource::new(vec![FeatureLayer::new("places", Vec::new())]);
            let mut places = places(source.clone());
            assert!(places.features_at(rynek(), ZOOM).is_empty());

            source.set(vec![FeatureLayer::new(
                "places",
                vec![place(rynek(), "Rynek")],
            )]);
            assert_eq!(places.features_at(rynek(), ZOOM).len(), 1);
        }
    }

    /// Features found in a whole tile, through a source.
    #[cfg(feature = "mvt")]
    mod tiled {
        use super::super::*;
        use crate::{Value, sources::Attribution};

        const TILE: TileId = TileId {
            x: 8967,
            y: 5477,
            zoom: 14,
        };

        /// OpenMapTiles' tile of Wrocław's center, and no other.
        struct Wroclaw {
            tile_size: u32,
            max_zoom: u8,
        }

        impl Wroclaw {
            fn data() -> bytes::Bytes {
                bytes::Bytes::from_static(include_bytes!(
                    "../benches/wroclaw-14-8967-5477-openmaptiles.mvt"
                ))
            }
        }

        impl TiledSource for Wroclaw {
            fn data(&mut self, tile_id: TileId) -> TileData {
                if tile_id == TILE {
                    TileData::Ready(Arc::new(SourceData::Encoded(Self::data())))
                } else {
                    TileData::Missing
                }
            }

            fn attribution(&self) -> Attribution {
                Attribution {
                    text: "",
                    url: "",
                    logo_light: None,
                    logo_dark: None,
                }
            }

            fn tile_size(&self) -> u32 {
                self.tile_size
            }

            fn max_zoom(&self) -> u8 {
                self.max_zoom
            }
        }

        /// Names of points of interest, as text.
        fn poi_names() -> Style {
            serde_json::from_value(serde_json::json!({
                "layers": [{
                    "type": "symbol",
                    "source-layer": "poi",
                    "layout": { "text-field": ["get", "name"] }
                }]
            }))
            .unwrap()
        }

        /// The only point of `geometry`, which MVTs give as a `MultiPoint`.
        fn only_point<T: geo::CoordNum>(geometry: &Geometry<T>) -> Option<geo_types::Point<T>> {
            match geometry {
                Geometry::Point(point) => Some(*point),
                Geometry::MultiPoint(points) if points.0.len() == 1 => Some(points.0[0]),
                _ => None,
            }
        }

        /// The first point of interest with a name inside the tile, not in its buffer, and where it
        /// is.
        fn named_poi() -> (Value, Position) {
            let decoded =
                crate::tiles::mvt::decode(&Wroclaw::data(), |name| name == "poi", 14, 512).unwrap();
            let (geometry, context) = decoded
                .iter()
                .filter(|layer| layer.name == "poi")
                .flat_map(|layer| &layer.features)
                .find(|(geometry, context)| {
                    only_point(geometry).is_some_and(|point| {
                        (0.0..512.0).contains(&point.x()) && (0.0..512.0).contains(&point.y())
                    }) && context.properties().contains_key("name")
                })
                .unwrap();

            let point = only_point(&in_lon_lat(geometry, TILE, 512)).unwrap();
            (
                context.properties()["name"].clone(),
                Position::new(point.x(), point.y()),
            )
        }

        /// Names of the points of interest found at `position`, with the map at `zoom`.
        fn names_at(source: &mut Wroclaw, position: Position, zoom: f64) -> Vec<Value> {
            let style = poi_names();
            in_tiles(source, "openmaptiles", &style, &[0], position, zoom)
                .into_iter()
                .map(|(_, found)| {
                    assert_eq!(found.source_layer, "poi");
                    found.feature.properties["name"].clone()
                })
                .collect()
        }

        #[test]
        fn a_label_is_found_where_it_is() {
            let (name, position) = named_poi();
            let mut source = Wroclaw {
                tile_size: 512,
                max_zoom: 14,
            };

            assert!(names_at(&mut source, position, 15.0).contains(&name));
        }

        #[test]
        fn a_label_is_found_in_tiles_of_any_size() {
            let (name, position) = named_poi();
            let mut source = Wroclaw {
                tile_size: 256,
                max_zoom: 14,
            };

            assert!(names_at(&mut source, position, 14.0).contains(&name));
        }

        #[test]
        fn a_label_is_found_past_the_last_zoom_level() {
            let (name, position) = named_poi();
            let mut source = Wroclaw {
                tile_size: 512,
                max_zoom: 14,
            };

            assert!(names_at(&mut source, position, 18.0).contains(&name));
        }

        #[test]
        fn a_label_is_found_where_a_lower_zoom_level_stands_in() {
            let (name, position) = named_poi();
            let mut source = Wroclaw {
                tile_size: 512,
                max_zoom: 16,
            };

            assert!(names_at(&mut source, position, 17.0).contains(&name));
        }

        #[test]
        fn a_label_is_not_found_away_from_it() {
            let (name, position) = named_poi();
            let mut source = Wroclaw {
                tile_size: 512,
                max_zoom: 14,
            };

            // About 50 points away on the screen.
            let away = Position::new(position.x() + 0.002, position.y());
            assert!(!names_at(&mut source, away, 15.0).contains(&name));
        }

        #[test]
        fn found_features_are_in_longitude_and_latitude() {
            let (_, position) = named_poi();
            let mut source = Wroclaw {
                tile_size: 512,
                max_zoom: 14,
            };
            let style = poi_names();

            let found = in_tiles(&mut source, "openmaptiles", &style, &[0], position, 15.0);
            let nearest = found
                .iter()
                .filter_map(|(_, found)| only_point(&found.feature.geometry))
                .map(|point| (point.x() - position.x()).abs() + (point.y() - position.y()).abs())
                .fold(f64::INFINITY, f64::min);

            assert!(nearest < 1e-6, "nothing found at {position:?}");
        }

        /// Labels are above everything else, then each layer above those before it.
        #[test]
        fn features_of_a_styled_source_are_found_topmost_first() {
            let (name, position) = named_poi();
            let fill = |source_layer: &str| {
                serde_json::json!({
                    "type": "fill",
                    "source-layer": source_layer,
                    "paint": { "fill-color": "#808080" }
                })
            };
            let style: Style = serde_json::from_value(serde_json::json!({
                "layers": [
                    {
                        "type": "symbol",
                        "source-layer": "poi",
                        "layout": { "text-field": ["get", "name"] }
                    },
                    fill("landcover"),
                    fill("landuse"),
                    fill("building")
                ]
            }))
            .unwrap();
            let source = Wroclaw {
                tile_size: 512,
                max_zoom: 14,
            };
            let mut styled = crate::StyledSources::new(style, egui::Context::default())
                .with_tiled_source("openmaptiles", source);

            let found = styled.features_at(position, 15.0);
            assert!(found.iter().all(|found| found.source == "openmaptiles"));
            assert!(
                found
                    .iter()
                    .any(|found| found.feature.properties.get("name") == Some(&name))
            );

            let order = ["poi", "building", "landuse", "landcover"];
            let ranks: Vec<usize> = found
                .iter()
                .map(|found| {
                    order
                        .iter()
                        .position(|layer| *layer == found.source_layer)
                        .unwrap()
                })
                .collect();
            assert!(ranks.is_sorted(), "found out of order: {ranks:?}");
            assert!(ranks.iter().any(|rank| *rank > 0), "only labels were found");
        }

        /// An app's places drawn over the map come before the map's own labels.
        #[test]
        fn an_untiled_source_drawn_over_a_tiled_one_comes_first() {
            let (name, position) = named_poi();
            let style: Style = serde_json::from_value(serde_json::json!({
                "layers": [
                    {
                        "type": "symbol",
                        "source": "openmaptiles",
                        "source-layer": "poi",
                        "layout": { "text-field": ["get", "name"] }
                    },
                    {
                        "type": "symbol",
                        "source": "journal",
                        "source-layer": "places",
                        "layout": { "text-field": ["get", "name"] }
                    }
                ]
            }))
            .unwrap();
            let place = Feature::new(position).with_property("name", "Mine");
            let journal =
                crate::MemorySource::new(vec![crate::FeatureLayer::new("places", vec![place])]);
            let mut styled = crate::StyledSources::new(style, egui::Context::default())
                .with_tiled_source(
                    "openmaptiles",
                    Wroclaw {
                        tile_size: 512,
                        max_zoom: 14,
                    },
                )
                .with_source("journal", journal);

            let found = styled.features_at(position, 15.0);
            let sources: Vec<&str> = found.iter().map(|found| found.source.as_str()).collect();
            assert_eq!(sources.first(), Some(&"journal"));
            assert!(
                found
                    .iter()
                    .any(|found| found.feature.properties.get("name") == Some(&name))
            );
        }

        /// Its tiles never arrive.
        struct Loading;

        impl TiledSource for Loading {
            fn data(&mut self, _tile_id: TileId) -> TileData {
                TileData::Loading
            }

            fn attribution(&self) -> Attribution {
                Wroclaw {
                    tile_size: 512,
                    max_zoom: 14,
                }
                .attribution()
            }
        }

        /// Of the buildings the tile merges into one feature, only the one clicked is found.
        #[test]
        fn only_the_part_of_a_merged_feature_under_the_position_is_found() {
            use geo::InteriorPoint as _;

            let decoded =
                crate::tiles::mvt::decode(&Wroclaw::data(), |name| name == "building", 14, 512)
                    .unwrap();
            let building = decoded
                .iter()
                .filter(|layer| layer.name == "building")
                .flat_map(|layer| &layer.features)
                .find_map(|(geometry, _)| match geometry {
                    Geometry::MultiPolygon(buildings) if buildings.0.len() > 1 => {
                        buildings.0.first().cloned()
                    }
                    _ => None,
                })
                .unwrap();
            let inside = Geometry::Point(building.interior_point().unwrap());
            let Geometry::Point(inside) = in_lon_lat(&inside, TILE, 512) else {
                unreachable!()
            };

            let style: Style = serde_json::from_value(serde_json::json!({
                "layers": [{
                    "type": "fill",
                    "source-layer": "building",
                    "paint": { "fill-color": "#808080" }
                }]
            }))
            .unwrap();
            let mut source = Wroclaw {
                tile_size: 512,
                max_zoom: 14,
            };
            let position = Position::new(inside.x(), inside.y());

            let found = in_tiles(&mut source, "openmaptiles", &style, &[0], position, 15.0);
            let geometries: Vec<_> = found
                .into_iter()
                .map(|(_, found)| found.feature.geometry)
                .collect();
            // Other features, such as parts of the building of other heights, can be there too.
            let expected = in_lon_lat(&Geometry::Polygon(building), TILE, 512);
            assert!(geometries.contains(&expected));
            assert!(
                geometries
                    .iter()
                    .all(|geometry| matches!(geometry, Geometry::Polygon(_)))
            );
        }

        #[test]
        fn a_tile_which_is_not_ready_has_nothing() {
            let (_, position) = named_poi();
            let style = poi_names();
            assert!(in_tiles(&mut Loading, "loading", &style, &[0], position, 15.0).is_empty());
        }
    }
}
