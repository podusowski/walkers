//! Waymark, Walkers' style for OpenFreeMap, or anything else following the OpenMapTiles schema.
//!
//! <https://openmaptiles.org/schema/>

use std::collections::HashMap;

use color::{AlphaColor, Srgb};

use super::{
    Color, Dasharray, Filter, Float, IconShape, Layout, Paint, Style, StyleLayer, Value,
    exponential_zoom_interpolation, json, linear_zoom_interpolation,
};

/// What a style source of OpenMapTiles is called, as MapLibre styles usually call it.
const SOURCE: &str = "openmaptiles";

/// Waymark, Walkers' style for the OpenMapTiles schema, drawing from a source called
/// `openmaptiles`, and optionally relief and contour lines from sources of elevation.
///
/// ```
/// # use walkers::{Waymark, Palette};
/// let palette = Palette {
///     contour: "#006400".into(),
///     ..Palette::dark()
/// };
/// let style = Waymark::new(palette)
///     .hillshade("terrain")
///     .contours("terrain")
///     .build();
/// ```
#[derive(Clone, Debug)]
pub struct Waymark {
    palette: Palette,
    detail: Detail,
    hillshade: Option<String>,
    contours: Option<String>,
}

impl Waymark {
    /// In the colors of `palette`.
    pub fn new(palette: Palette) -> Self {
        Self {
            palette,
            detail: Detail::full(),
            hillshade: None,
            contours: None,
        }
    }

    /// Drawing what crowds the map from afar only from the zoom levels in `detail`.
    pub fn detail(mut self, detail: Detail) -> Self {
        self.detail = detail;
        self
    }

    /// With the elevation of `source` shaded into relief, over land and water.
    pub fn hillshade(mut self, source: impl Into<String>) -> Self {
        self.hillshade = Some(source.into());
        self
    }

    /// With contour lines of the elevation of `source`, over land, water and relief. The major
    /// ones are thicker, and labelled with their elevation.
    pub fn contours(mut self, source: impl Into<String>) -> Self {
        self.contours = Some(source.into());
        self
    }

    pub fn build(self) -> Style {
        build(&self.palette, &self.detail, self.hillshade, self.contours)
    }
}

impl From<Waymark> for Style {
    fn from(waymark: Waymark) -> Self {
        waymark.build()
    }
}

impl Style {
    /// [`Waymark`] in its light palette.
    #[deprecated(note = "use `Waymark::new(Palette::light()).build()`")]
    pub fn openmaptiles_basemap_light() -> Self {
        Waymark::new(Palette::light()).build()
    }

    /// [`Waymark`] in its dark palette.
    #[deprecated(note = "use `Waymark::new(Palette::dark()).build()`")]
    pub fn openmaptiles_basemap_dark() -> Self {
        Waymark::new(Palette::dark()).build()
    }
}

/// Text size for a city, town or village label, growing with zoom and with how big the place is.
///
/// OpenMapTiles keeps `city`, `town` and `village` apart as classes. Its `rank` is a placement
/// priority counting *down* with importance — Berlin is 2, Wrocław 7, and the villages around it
/// 11 to 15 — so it is the class, not the rank, which sizes a label.
fn settlement_text_size() -> Float {
    let sizes = |city: u32, town: u32, village: u32| {
        json!([
            "match",
            ["get", "class"],
            "city",
            city,
            "town",
            town,
            village
        ])
    };

    Float(json!([
        "interpolate",
        ["linear"],
        ["zoom"],
        2,
        sizes(13, 8, 8),
        4,
        sizes(15, 10, 10),
        6,
        sizes(17, 13, 11),
        8,
        sizes(18, 14, 11),
        10,
        sizes(20, 15, 12),
        15,
        sizes(22, 17, 13)
    ]))
}

/// Colors of a [`Waymark`].
#[derive(Clone, Debug)]
pub struct Palette {
    /// Land.
    pub background: Color,
    /// Railways.
    pub rail: Color,
    /// The dashes inside railways.
    pub rail_tie: Color,
    /// Tram lines.
    pub tram: Color,
    /// Parks, forests, farmland and other green land.
    pub forest: Color,
    /// Allotments, village greens and playgrounds.
    pub urban_green: Color,
    /// Piers.
    pub pier: Color,
    /// Outlines of tunnels.
    pub tunnel_casing: Color,
    /// Hospitals, zoos, airports and pedestrian areas.
    pub landuse_dark: Color,
    /// Beaches.
    pub bridge: Color,
    /// Tunnels and buildings.
    pub structure: Color,
    /// Paths and tracks.
    pub path: Color,
    /// Cycleways.
    pub cycleway: Color,
    /// Runways and taxiways.
    pub muted: Color,
    /// Motorways.
    pub highway: Color,
    /// Other roads.
    pub road: Color,
    /// Labels on land: of roads, places and house numbers. Also the badges of motorway exits.
    pub label: Color,
    /// The halo of labels on land, and around peaks.
    pub label_halo: Color,
    /// Water.
    pub water: Color,
    /// Labels of water.
    pub water_label: Color,
    /// The halo of water labels.
    pub water_label_halo: Color,
    /// Country borders.
    pub border: Color,
    /// Stations and stops, and their labels.
    pub station: Color,
    /// Peaks, and their labels.
    pub peak: Color,
    /// Shadows of the relief.
    pub hillshade_shadow: Color,
    /// Highlights of the relief.
    pub hillshade_highlight: Color,
    /// Accents of the relief, on its steepest slopes.
    pub hillshade_accent: Color,
    /// Contour lines, the minor ones more transparent than the major ones.
    pub contour: Color,
    /// Labels of contour lines.
    pub contour_label: Color,
    /// The halo of contour labels.
    pub contour_label_halo: Color,
}

impl Palette {
    /// Light on dark.
    pub fn dark() -> Self {
        Self {
            background: "#000000".into(),
            rail_tie: "#6d6d6d".into(),
            tram: "#2d2d2d".into(),
            rail: "#3c3c3c".into(),
            forest: "#061009".into(),
            urban_green: "#000c00".into(),
            pier: "#0a0a0a".into(),
            tunnel_casing: "#101010".into(),
            landuse_dark: "#191919".into(),
            bridge: "#1f1f1f".into(),
            structure: "#292929".into(),
            path: "#5a4a3a".into(),
            cycleway: "#74463a".into(),
            muted: "#333333".into(),
            highway: "#352121".into(),
            road: "#464646".into(),
            label: "#a0a0a0".into(),
            label_halo: "#000000".into(),
            water: "#161e31".into(),
            water_label: "#134164".into(),
            water_label_halo: "#0d1526".into(),
            border: "#a0a0a0".into(),
            station: "#98b07a".into(),
            peak: "#b59a6a".into(),
            hillshade_shadow: "#000000".into(),
            hillshade_highlight: "#ffffff".into(),
            hillshade_accent: "#000000".into(),
            contour: "#334433".into(),
            contour_label: "rgba(51, 68, 51, 0.8)".into(),
            contour_label_halo: "rgba(0, 0, 0, 0.6)".into(),
        }
    }

    /// Dark on light.
    pub fn light() -> Self {
        Self {
            background: "#f2f2f0".into(),
            rail_tie: "#000000".into(),
            tram: "#000000".into(),
            rail: "#c4c4c4".into(),
            forest: "#86a180".into(),
            urban_green: "#e2f0df".into(),
            pier: "#8c8c8c".into(),
            tunnel_casing: "#595959".into(),
            landuse_dark: "#e0e0e0".into(),
            bridge: "#bfbfbf".into(),
            structure: "#5b5b5b".into(),
            path: "#4c3316".into(),
            cycleway: "#b86b6b".into(),
            muted: "#b3b3b3".into(),
            highway: "#bb5f5f".into(),
            road: "#4a4a4a".into(),
            label: "#242424".into(),
            label_halo: "#ffffff".into(),
            water: "#88b2e2".into(),
            water_label: "#2f6690".into(),
            water_label_halo: "#ffffff".into(),
            border: "#242424".into(),
            station: "#3f5934".into(),
            peak: "#6b5330".into(),
            hillshade_shadow: "#000000".into(),
            hillshade_highlight: "#ffffff".into(),
            hillshade_accent: "#000000".into(),
            contour: "#334433".into(),
            contour_label: "rgba(51, 68, 51, 0.8)".into(),
            contour_label_halo: "rgba(255, 255, 255, 0.6)".into(),
        }
    }

    /// [`Palette::light`], faded, so that what is drawn over it stands out.
    pub fn soft_light() -> Self {
        Self::light().contrast(0.3, 0.7)
    }

    /// [`Palette::dark`], faded, so that what is drawn over it stands out.
    pub fn soft_dark() -> Self {
        Self::dark().contrast(0.7, 0.7)
    }

    /// With each color moved toward the background, to `shapes` of its contrast for lines and
    /// areas, and to `text` of it for labels and landmarks. Halos stay as they are.
    fn contrast(self, shapes: f32, text: f32) -> Self {
        let background = &self.background;
        let shape = |color: Color| toward(background, &color, shapes);
        let text = |color: Color| toward(background, &color, text);
        Self {
            rail: shape(self.rail),
            rail_tie: shape(self.rail_tie),
            tram: shape(self.tram),
            forest: shape(self.forest),
            urban_green: shape(self.urban_green),
            pier: shape(self.pier),
            tunnel_casing: shape(self.tunnel_casing),
            landuse_dark: shape(self.landuse_dark),
            bridge: shape(self.bridge),
            structure: shape(self.structure),
            path: shape(self.path),
            cycleway: shape(self.cycleway),
            muted: shape(self.muted),
            highway: shape(self.highway),
            road: shape(self.road),
            label: text(self.label),
            label_halo: self.label_halo,
            water: shape(self.water),
            water_label: text(self.water_label),
            water_label_halo: self.water_label_halo,
            // Thin, so faded only as much as labels.
            border: text(self.border),
            station: text(self.station),
            peak: text(self.peak),
            hillshade_shadow: shape(self.hillshade_shadow),
            hillshade_highlight: shape(self.hillshade_highlight),
            hillshade_accent: shape(self.hillshade_accent),
            contour: shape(self.contour),
            contour_label: text(self.contour_label),
            contour_label_halo: self.contour_label_halo,
            background: self.background.clone(),
        }
    }
}

/// `color` mixed with `background`, keeping `contrast` of it: 1 is `color` and 0 is `background`.
/// Its opacity stays as it is.
fn toward(background: &Color, color: &Color, contrast: f32) -> Color {
    let rgba = |color: &Color| {
        let css = color.0.as_str().expect("palette colors are CSS strings");
        css.parse::<AlphaColor<Srgb>>()
            .expect("palette colors are valid CSS")
            .to_rgba8()
    };
    let (background, color) = (rgba(background), rgba(color));
    let mix = |from: u8, to: u8| (to as f32 + (from as f32 - to as f32) * contrast).round() as u8;
    let (r, g, b) = (
        mix(color.r, background.r),
        mix(color.g, background.g),
        mix(color.b, background.b),
    );
    format!("#{r:02x}{g:02x}{b:02x}{:02x}", color.a)
        .as_str()
        .into()
}

/// From which zoom level a [`Waymark`] draws what crowds the map from afar.
///
/// ```
/// # use walkers::{Detail, Palette, Waymark};
/// let detail = Detail {
///     peaks: 8.0,
///     ..Detail::quiet()
/// };
/// let style = Waymark::new(Palette::soft_light()).detail(detail).build();
/// ```
#[derive(Clone, Debug)]
pub struct Detail {
    /// Names of regions, such as states and provinces.
    pub regions: f32,
    /// Places named in their own language. Further out, they are named in English where they
    /// have an English name.
    pub local_names: f32,
    /// Country borders at their full width. Further out, they are thinner.
    pub borders: f32,
    /// Neighbourhoods, suburbs and quarters.
    pub neighbourhoods: f32,
    /// Peaks, and their names.
    pub peaks: f32,
    /// The heights of peaks.
    pub peak_heights: f32,
    /// Railway stations.
    pub stations: f32,
    /// Motorway exits.
    pub exits: f32,
    /// Paths and tracks.
    pub paths: f32,
    /// Tram lines.
    pub tram_lines: f32,
}

impl Detail {
    /// Everything, from as far out as there is anything to draw.
    pub fn full() -> Self {
        Self {
            regions: 0.0,
            local_names: 0.0,
            borders: 0.0,
            neighbourhoods: 0.0,
            peaks: 0.0,
            peak_heights: 0.0,
            stations: 0.0,
            exits: 0.0,
            paths: 0.0,
            tram_lines: 0.0,
        }
    }

    /// Less from afar, so that what is drawn over the map stands out.
    pub fn quiet() -> Self {
        Self {
            regions: 5.0,
            local_names: 6.0,
            borders: 6.0,
            neighbourhoods: 13.0,
            peaks: 10.0,
            peak_heights: 12.0,
            stations: 12.0,
            exits: 13.0,
            paths: 15.0,
            tram_lines: 15.0,
        }
    }
}

/// The name of a place, in English further out than `local_names`, where it has one.
fn place_name(local_names: f32) -> Value {
    json!([
        "case",
        ["<", ["zoom"], local_names],
        ["coalesce", ["get", "name:en"], ["get", "name"]],
        ["get", "name"]
    ])
}

/// OpenMapTiles spreads land use over three layers.
const LANDUSE: [&str; 3] = ["landcover", "landuse", "park"];

const ROAD_WIDTH: [(f64, f64); 5] = [
    (3.0, 0.0),
    (6.0, 0.66),
    (12.0, 0.96),
    (15.0, 2.0),
    (18.0, 11.0),
];

const PATH_FACTOR: f64 = 0.5;
const MINOR_ROAD_FACTOR: f64 = 1.0;
const MAJOR_ROAD_FACTOR: f64 = 1.5;
const MOTORWAY_FACTOR: f64 = 2.5;
const RAIL_FACTOR: f64 = 0.5;
const TRAM_FACTOR: f64 = 0.3;

const HALO_WIDTH: f64 = 1.5;
/// How far a label's halo fades out over, in pixels. Twice its width, so that it fades from the
/// text outwards, like a shadow.
const HALO_BLUR: f64 = 2.0 * HALO_WIDTH;

const MINOR_CONTOUR_WIDTH: f64 = 0.6;
const MAJOR_CONTOUR_WIDTH: f64 = 1.2;
const MINOR_CONTOUR_OPACITY: f64 = 0.3;
const MAJOR_CONTOUR_OPACITY: f64 = 0.5;

const SMALL_TEXT: f64 = 10.0;
const TEXT: f64 = 12.0;
const LARGE_TEXT: f64 = 14.0;

fn road_width(factor: f64) -> Float {
    exponential_zoom_interpolation(1.6, &ROAD_WIDTH.map(|(zoom, width)| (zoom, width * factor)))
}

/// Width of a railway inside its casing. Up to zoom 12, it is a third of a motorway, which its
/// casing, a pixel wide each side of a line thinner than that, makes as wide as one.
fn rail_width() -> Float {
    let stops = ROAD_WIDTH.map(|(zoom, width)| {
        if zoom <= 12.0 {
            (zoom, width * MOTORWAY_FACTOR / 3.0)
        } else {
            (zoom, width * RAIL_FACTOR)
        }
    });
    exponential_zoom_interpolation(1.6, &stops)
}

/// Width of a casing: its line, with a pixel either side. That is never wider than the line, so
/// that a line too thin to see does not get a casing which is not.
fn casing_width(line: Value) -> Float {
    Float(json!(["+", line, ["*", 2, ["min", 1, line]]]))
}

/// Dash and gap of an unpaved road, in widths of the road.
const UNPAVED_ROAD_DASHES: [f64; 2] = [2.0, 1.0];

/// Dashes for an unpaved road, and none for a paved road or one of unknown surface.
fn surface_dashes() -> Dasharray {
    Dasharray(json!([
        "match",
        ["get", "surface"],
        "unpaved",
        ["literal", UNPAVED_ROAD_DASHES],
        ["literal", []]
    ]))
}

/// Paths and tracks, dashed in `color`, and cycleways, solid in `cycleway_color`.
fn path_paint(color: &Color, cycleway_color: &Color) -> Paint {
    Paint {
        line_color: Some(Color(json!([
            "match",
            ["get", "subclass"],
            "cycleway",
            cycleway_color.0,
            color.0
        ]))),
        line_width: Some(road_width(PATH_FACTOR)),
        line_dasharray: Some(Dasharray(json!([
            "match",
            ["get", "subclass"],
            "cycleway",
            ["literal", []],
            ["literal", [6, 2]]
        ]))),
        ..Default::default()
    }
}

/// Relief shaded from `hillshade`, and contour lines traced from `contours`, under them the minor
/// ones.
fn relief(
    palette: &Palette,
    hillshade: Option<String>,
    contours: Option<String>,
) -> Vec<StyleLayer> {
    let hillshade = hillshade.map(|source| StyleLayer::Hillshade {
        source: Some(source),
        paint: Paint {
            hillshade_shadow_color: Some(palette.hillshade_shadow.clone()),
            hillshade_highlight_color: Some(palette.hillshade_highlight.clone()),
            hillshade_accent_color: Some(palette.hillshade_accent.clone()),
            ..Default::default()
        },
    });

    let contours = contours.into_iter().flat_map(|source| {
        let contour = |level: i32, opacity: f64, layout, paint: Paint| StyleLayer::Contour {
            source: Some(source.clone()),
            filter: Some(Filter(json!(["==", ["get", "level"], level]))),
            layout,
            paint: Some(Paint {
                line_color: Some(palette.contour.clone()),
                line_opacity: Some(Float(json!(opacity))),
                ..paint
            }),
        };

        [
            contour(
                0,
                MINOR_CONTOUR_OPACITY,
                Layout::default(),
                Paint {
                    line_width: Some(Float(json!(MINOR_CONTOUR_WIDTH))),
                    ..Default::default()
                },
            ),
            contour(
                1,
                MAJOR_CONTOUR_OPACITY,
                Layout {
                    text_field: Some(json!(["to-string", ["get", "ele"]])),
                    text_size: Some(Float(json!(TEXT))),
                    ..Default::default()
                },
                Paint {
                    line_width: Some(Float(json!(MAJOR_CONTOUR_WIDTH))),
                    text_color: Some(palette.contour_label.clone()),
                    text_halo_color: Some(palette.contour_label_halo.clone()),
                    text_halo_width: Some(Float(json!(HALO_WIDTH))),
                    text_halo_blur: Some(Float(json!(HALO_BLUR))),
                    ..Default::default()
                },
            ),
        ]
    });

    hillshade.into_iter().chain(contours).collect()
}

fn build(
    palette: &Palette,
    detail: &Detail,
    hillshade: Option<String>,
    contours: Option<String>,
) -> Style {
    // Parking aisles and driveways only from up close, as they cover car parks and housing
    // estates in a mesh of lines.
    let service_road_shown = json!([
        "any",
        ["!", ["in", "service", "parking_aisle", "driveway"]],
        [">=", ["zoom"], 16]
    ]);

    // Service roads are minor roads, as narrow as paths.
    let minor_road_width = json!([
        "match",
        ["get", "class"],
        "service",
        road_width(PATH_FACTOR).0,
        road_width(MINOR_ROAD_FACTOR).0
    ]);

    // Ramps, such as motorway exits, are drawn with their road, as wide as minor roads.
    let with_ramps = |factor| {
        json!([
            "match",
            ["get", "ramp"],
            1,
            road_width(MINOR_ROAD_FACTOR).0,
            road_width(factor).0
        ])
    };
    let major_road_width = with_ramps(MAJOR_ROAD_FACTOR);
    let motorway_width = with_ramps(MOTORWAY_FACTOR);

    let mut layers = vec![
        // background
        StyleLayer::Background {
            source: Some(SOURCE.into()),
            paint: Paint {
                background_color: Some(palette.background.clone()),
                ..Default::default()
            },
        },
        // landuse_park
        StyleLayer::Fill {
            source: Some(SOURCE.into()),
            source_layer: LANDUSE.into(),
            filter: Some(Filter(json!([
                "in",
                "class",
                "national_park",
                "park",
                "public_park",
                "nature_reserve",
                "cemetery",
                "forest",
                "golf_course",
                "wood",
                "farmland",
                "scrub",
                "grassland",
                "grass",
                "military",
                "naval_base",
                "airfield"
            ]))),
            paint: Paint {
                fill_opacity: Some(Float(json!(0.5))),
                fill_color: Some(palette.forest.clone()),
                ..Default::default()
            },
        },
        // landuse_urban_green
        StyleLayer::Fill {
            source: Some(SOURCE.into()),
            source_layer: LANDUSE.into(),
            filter: Some(Filter(json!([
                "in",
                "class",
                "allotments",
                "village_green",
                "playground"
            ]))),
            paint: Paint {
                fill_color: Some(palette.urban_green.clone()),
                ..Default::default()
            },
        },
        // landuse_hospital
        StyleLayer::Fill {
            source: Some(SOURCE.into()),
            source_layer: LANDUSE.into(),
            filter: Some(Filter(json!(["==", "class", "hospital"]))),
            paint: Paint {
                fill_color: Some(palette.landuse_dark.clone()),
                ..Default::default()
            },
        },
        // landuse_beach
        StyleLayer::Fill {
            source: Some(SOURCE.into()),
            source_layer: LANDUSE.into(),
            filter: Some(Filter(json!(["in", "class", "beach"]))),
            paint: Paint {
                fill_color: Some(palette.bridge.clone()),
                ..Default::default()
            },
        },
        // landuse_zoo
        StyleLayer::Fill {
            source: Some(SOURCE.into()),
            source_layer: LANDUSE.into(),
            filter: Some(Filter(json!(["in", "class", "zoo"]))),
            paint: Paint {
                fill_color: Some(palette.landuse_dark.clone()),
                ..Default::default()
            },
        },
        // landuse_aerodrome
        StyleLayer::Fill {
            source: Some(SOURCE.into()),
            source_layer: LANDUSE.into(),
            filter: Some(Filter(json!(["in", "class", "aerodrome"]))),
            paint: Paint {
                fill_color: Some(palette.landuse_dark.clone()),
                ..Default::default()
            },
        },
        // roads_runway
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "transportation".into(),
            filter: Some(Filter(json!([
                "all",
                ["==", "$type", "LineString"],
                ["==", "subclass", "runway"]
            ]))),
            paint: Paint {
                line_color: Some(palette.muted.clone()),
                line_width: Some(linear_zoom_interpolation(&[
                    (10.0, 0.0),
                    (12.0, 4.0),
                    (18.0, 30.0),
                ])),
                ..Default::default()
            },
        },
        // roads_taxiway
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "transportation".into(),
            filter: Some(Filter(json!([
                "all",
                ["==", "$type", "LineString"],
                ["==", "subclass", "taxiway"]
            ]))),
            paint: Paint {
                line_color: Some(palette.muted.clone()),
                line_width: Some(linear_zoom_interpolation(&[
                    (13.0, 0.0),
                    (13.5, 1.0),
                    (15.0, 6.0),
                ])),
                ..Default::default()
            },
        },
        // landuse_runway
        StyleLayer::Fill {
            source: Some(SOURCE.into()),
            source_layer: LANDUSE.into(),
            filter: Some(Filter(json!(["in", "class", "runway", "taxiway"]))),
            paint: Paint {
                fill_color: Some(palette.muted.clone()),
                ..Default::default()
            },
        },
        // water
        StyleLayer::Fill {
            source: Some(SOURCE.into()),
            source_layer: "water".into(),
            filter: Some(Filter(json!(["==", ["geometry-type"], "Polygon"]))),
            paint: Paint {
                fill_color: Some(palette.water.clone()),
                ..Default::default()
            },
        },
        // water_stream, and canals, which are wider
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "waterway".into(),
            filter: Some(Filter(json!(["in", "class", "stream", "canal"]))),
            paint: Paint {
                line_color: Some(palette.water.clone()),
                line_width: Some(Float(json!([
                    "match",
                    ["get", "class"],
                    "canal",
                    linear_zoom_interpolation(&[(12.0, 1.0), (18.0, 8.0)]).0,
                    linear_zoom_interpolation(&[(12.0, 1.0), (18.0, 4.0)]).0
                ]))),
                ..Default::default()
            },
        },
        // water_river
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "waterway".into(),
            filter: Some(Filter(json!(["in", "class", "river"]))),
            paint: Paint {
                line_color: Some(palette.water.clone()),
                line_width: Some(linear_zoom_interpolation(&[
                    (9.0, 0.0),
                    (9.5, 1.0),
                    (18.0, 12.0),
                ])),
                ..Default::default()
            },
        },
        // landuse_pedestrian
        StyleLayer::Fill {
            source: Some(SOURCE.into()),
            source_layer: LANDUSE.into(),
            filter: Some(Filter(json!(["in", "class", "pedestrian", "dam"]))),
            paint: Paint {
                fill_color: Some(palette.landuse_dark.clone()),
                ..Default::default()
            },
        },
        // landuse_pier
        StyleLayer::Fill {
            source: Some(SOURCE.into()),
            source_layer: LANDUSE.into(),
            filter: Some(Filter(json!(["==", "class", "pier"]))),
            paint: Paint {
                fill_color: Some(palette.pier.clone()),
                ..Default::default()
            },
        },
    ];

    // Over land and water, under everything else.
    layers.extend(relief(palette, hillshade, contours));

    layers.extend([
        // roads_tunnels_other_casing
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "transportation".into(),
            filter: Some(Filter(json!([
                "all",
                ["==", "$type", "LineString"],
                ["==", "brunnel", "tunnel"],
                ["in", "class", "path", "track"],
                [">=", ["zoom"], detail.paths]
            ]))),
            paint: Paint {
                line_color: Some(palette.tunnel_casing.clone()),
                line_dasharray: Some(Dasharray(json!([2, 2]))),
                line_width: Some(casing_width(road_width(PATH_FACTOR).0)),
                ..Default::default()
            },
        },
        // roads_tunnels_minor_casing
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "transportation".into(),
            filter: Some(Filter(json!([
                "all",
                ["==", "$type", "LineString"],
                ["==", "brunnel", "tunnel"],
                ["in", "class", "minor", "tertiary", "service"],
                service_road_shown.clone()
            ]))),
            paint: Paint {
                line_color: Some(palette.tunnel_casing.clone()),
                line_dasharray: Some(Dasharray(json!([2, 2]))),
                line_width: Some(casing_width(minor_road_width.clone())),
                ..Default::default()
            },
        },
        // roads_tunnels_major_casing
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "transportation".into(),
            filter: Some(Filter(json!([
                "all",
                ["==", "$type", "LineString"],
                ["==", "brunnel", "tunnel"],
                ["in", "class", "primary", "secondary"]
            ]))),
            paint: Paint {
                line_color: Some(palette.tunnel_casing.clone()),
                line_dasharray: Some(Dasharray(json!([2, 2]))),
                line_width: Some(casing_width(major_road_width.clone())),
                ..Default::default()
            },
        },
        // roads_tunnels_highway_casing
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "transportation".into(),
            filter: Some(Filter(json!([
                "all",
                ["==", "$type", "LineString"],
                ["==", "brunnel", "tunnel"],
                ["in", "class", "motorway", "trunk"]
            ]))),
            paint: Paint {
                line_color: Some(palette.tunnel_casing.clone()),
                line_dasharray: Some(Dasharray(json!([2, 2]))),
                line_width: Some(casing_width(motorway_width.clone())),
                ..Default::default()
            },
        },
        // roads_tunnels_other
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "transportation".into(),
            filter: Some(Filter(json!([
                "all",
                ["==", "$type", "LineString"],
                ["==", "brunnel", "tunnel"],
                ["in", "class", "path", "track"],
                [">=", ["zoom"], detail.paths]
            ]))),
            paint: path_paint(&palette.structure, &palette.structure),
        },
        // roads_tunnels_minor
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "transportation".into(),
            filter: Some(Filter(json!([
                "all",
                ["==", "$type", "LineString"],
                ["==", "brunnel", "tunnel"],
                ["in", "class", "minor", "tertiary", "service"],
                service_road_shown.clone()
            ]))),
            paint: Paint {
                line_color: Some(palette.structure.clone()),
                line_width: Some(Float(minor_road_width.clone())),
                ..Default::default()
            },
        },
        // roads_tunnels_major
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "transportation".into(),
            filter: Some(Filter(json!([
                "all",
                ["==", "$type", "LineString"],
                ["==", "brunnel", "tunnel"],
                ["in", "class", "primary", "secondary"]
            ]))),
            paint: Paint {
                line_color: Some(palette.structure.clone()),
                line_width: Some(Float(major_road_width.clone())),
                ..Default::default()
            },
        },
        // roads_tunnels_highway
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "transportation".into(),
            filter: Some(Filter(json!([
                "all",
                ["==", "$type", "LineString"],
                ["==", "brunnel", "tunnel"],
                ["in", "class", "motorway", "trunk"]
            ]))),
            paint: Paint {
                line_color: Some(palette.structure.clone()),
                line_width: Some(Float(motorway_width.clone())),
                ..Default::default()
            },
        },
        // buildings
        StyleLayer::Fill {
            source: Some(SOURCE.into()),
            source_layer: "building".into(),
            filter: None,
            paint: Paint {
                fill_color: Some(palette.structure.clone()),
                fill_opacity: Some(Float(json!(0.5))),
                ..Default::default()
            },
        },
        // roads_pier
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "transportation".into(),
            filter: Some(Filter(json!([
                "all",
                ["==", "$type", "LineString"],
                ["==", "subclass", "pier"]
            ]))),
            paint: Paint {
                line_color: Some(palette.pier.clone()),
                line_width: Some(linear_zoom_interpolation(&[
                    (12.0, 0.0),
                    (12.5, 0.5),
                    (20.0, 16.0),
                ])),
                ..Default::default()
            },
        },
        // roads_other
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "transportation".into(),
            filter: Some(Filter(json!([
                "all",
                ["==", "$type", "LineString"],
                ["!=", "brunnel", "tunnel"],
                ["!=", "brunnel", "bridge"],
                ["in", "class", "path", "track"],
                ["!=", "subclass", "pier"],
                [">=", ["zoom"], detail.paths]
            ]))),
            paint: path_paint(&palette.path, &palette.cycleway),
        },
        // roads_minor
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "transportation".into(),
            filter: Some(Filter(json!([
                "all",
                ["==", "$type", "LineString"],
                ["!=", "brunnel", "tunnel"],
                ["!=", "brunnel", "bridge"],
                ["in", "class", "minor", "tertiary", "service"],
                service_road_shown.clone()
            ]))),
            paint: Paint {
                line_color: Some(palette.road.clone()),
                line_width: Some(Float(minor_road_width.clone())),
                line_dasharray: Some(surface_dashes()),
                ..Default::default()
            },
        },
        // roads_major
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "transportation".into(),
            filter: Some(Filter(json!([
                "all",
                ["==", "$type", "LineString"],
                ["!=", "brunnel", "tunnel"],
                ["!=", "brunnel", "bridge"],
                ["in", "class", "primary", "secondary"]
            ]))),
            paint: Paint {
                line_color: Some(palette.road.clone()),
                line_width: Some(Float(major_road_width.clone())),
                line_dasharray: Some(surface_dashes()),
                ..Default::default()
            },
        },
        // roads_highway
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "transportation".into(),
            filter: Some(Filter(json!([
                "all",
                ["==", "$type", "LineString"],
                ["!=", "brunnel", "tunnel"],
                ["!=", "brunnel", "bridge"],
                ["in", "class", "motorway", "trunk"]
            ]))),
            paint: Paint {
                line_color: Some(palette.highway.clone()),
                line_width: Some(Float(motorway_width.clone())),
                ..Default::default()
            },
        },
        // roads_rail
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "transportation".into(),
            filter: Some(Filter(json!([
                "all",
                ["==", "$type", "LineString"],
                ["==", "class", "rail"]
            ]))),
            paint: Paint {
                line_color: Some(palette.rail.clone()),
                line_width: Some(casing_width(rail_width().0)),
                ..Default::default()
            },
        },
        // roads_rail_inside
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "transportation".into(),
            filter: Some(Filter(json!([
                "all",
                ["==", "$type", "LineString"],
                ["==", "class", "rail"]
            ]))),
            paint: Paint {
                //line_opacity: Some(Float(json!(0.5))),
                line_color: Some(palette.rail_tie.clone()),
                // Far apart while the railway is thinner than a pixel, to show as ties at all.
                line_dasharray: Some(Dasharray(json!([
                    "step",
                    ["zoom"],
                    ["literal", [8, 8]],
                    14,
                    ["literal", [4, 2]]
                ]))),
                line_width: Some(rail_width()),
                ..Default::default()
            },
        },
        // roads_tram
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "transportation".into(),
            filter: Some(Filter(json!([
                "all",
                ["==", "$type", "LineString"],
                ["==", "class", "transit"],
                [">=", ["zoom"], detail.tram_lines]
            ]))),
            paint: Paint {
                line_color: Some(palette.tram.clone()),
                line_width: Some(road_width(TRAM_FACTOR)),
                ..Default::default()
            },
        },
        // boundaries_country, on land only, as the coast already shows where a country ends
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "boundary".into(),
            filter: Some(Filter(json!([
                "all",
                ["<=", "admin_level", 2],
                ["!=", "maritime", 1]
            ]))),
            paint: Paint {
                line_color: Some(palette.border.clone()),
                // Half as wide three zoom levels out.
                line_width: Some(linear_zoom_interpolation(&[
                    (f64::from(detail.borders) - 3.0, 1.0),
                    (f64::from(detail.borders), 2.0),
                ])),
                ..Default::default()
            },
        },
        // roads_bridges_other
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "transportation".into(),
            filter: Some(Filter(json!([
                "all",
                ["==", "$type", "LineString"],
                ["==", "brunnel", "bridge"],
                ["in", "class", "path", "track"],
                [">=", ["zoom"], detail.paths]
            ]))),
            paint: path_paint(&palette.path, &palette.cycleway),
        },
        // roads_bridges_minor
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "transportation".into(),
            filter: Some(Filter(json!([
                "all",
                ["==", "$type", "LineString"],
                ["==", "brunnel", "bridge"],
                ["in", "class", "minor", "tertiary", "service"],
                service_road_shown.clone()
            ]))),
            paint: Paint {
                line_color: Some(palette.road.clone()),
                line_width: Some(Float(minor_road_width.clone())),
                line_dasharray: Some(surface_dashes()),
                ..Default::default()
            },
        },
        // roads_bridges_major
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "transportation".into(),
            filter: Some(Filter(json!([
                "all",
                ["==", "$type", "LineString"],
                ["==", "brunnel", "bridge"],
                ["in", "class", "primary", "secondary"]
            ]))),
            paint: Paint {
                line_color: Some(palette.road.clone()),
                line_width: Some(Float(major_road_width.clone())),
                line_dasharray: Some(surface_dashes()),
                ..Default::default()
            },
        },
        // roads_bridges_highway
        StyleLayer::Line {
            source: Some(SOURCE.into()),
            source_layer: "transportation".into(),
            filter: Some(Filter(json!([
                "all",
                ["==", "$type", "LineString"],
                ["==", "brunnel", "bridge"],
                ["in", "class", "motorway", "trunk"]
            ]))),
            paint: Paint {
                line_color: Some(palette.highway.clone()),
                line_width: Some(Float(motorway_width.clone())),
                ..Default::default()
            },
        },
        // house_numbers
        StyleLayer::Symbol {
            source: Some(SOURCE.into()),
            source_layer: "housenumber".into(),
            minzoom: Some(18.0),
            filter: None,
            layout: Layout {
                text_field: Some(json!(["get", "housenumber"])),
                text_size: Some(Float(json!(SMALL_TEXT))),
                ..Default::default()
            },
            paint: Some(Paint {
                text_color: Some(palette.label.clone()),
                text_halo_color: Some(palette.label_halo.clone()),
                text_halo_width: Some(Float(json!(HALO_WIDTH))),
                text_halo_blur: Some(Float(json!(HALO_BLUR))),
                ..Default::default()
            }),
        },
        // water_waterway_label
        StyleLayer::Symbol {
            source: Some(SOURCE.into()),
            source_layer: "waterway".into(),
            minzoom: None,
            filter: Some(Filter(json!(["in", "class", "river", "stream"]))),
            layout: Layout {
                text_field: Some(json!(["get", "name"])),
                text_size: Some(Float(json!(TEXT))),
                ..Default::default()
            },
            paint: Some(Paint {
                text_color: Some(palette.water_label.clone()),
                text_halo_color: Some(palette.water_label_halo.clone()),
                text_halo_width: Some(Float(json!(HALO_WIDTH))),
                text_halo_blur: Some(Float(json!(HALO_BLUR))),
                ..Default::default()
            }),
        },
        // roads_labels_minor
        StyleLayer::Symbol {
            source: Some(SOURCE.into()),
            source_layer: "transportation_name".into(),
            minzoom: None,
            filter: Some(Filter(json!([
                "in", "class", "minor", "tertiary", "path", "service", "track"
            ]))),
            layout: Layout {
                text_field: Some(json!(["get", "name"])),
                text_size: Some(Float(json!(TEXT))),
                ..Default::default()
            },
            paint: Some(Paint {
                text_color: Some(palette.label.clone()),
                text_halo_color: Some(palette.label_halo.clone()),
                text_halo_width: Some(Float(json!(HALO_WIDTH))),
                text_halo_blur: Some(Float(json!(HALO_BLUR))),
                ..Default::default()
            }),
        },
        // water_label_ocean
        StyleLayer::Symbol {
            source: Some(SOURCE.into()),
            source_layer: "water_name".into(),
            minzoom: None,
            filter: Some(Filter(json!([
                "in", "class", "sea", "ocean", "bay", "strait", "fjord"
            ]))),
            layout: Layout {
                text_field: Some(json!(["get", "name"])),
                text_size: Some(Float(json!(TEXT))),
                ..Default::default()
            },
            paint: Some(Paint {
                text_color: Some(palette.water_label.clone()),
                text_halo_color: Some(palette.water_label_halo.clone()),
                text_halo_width: Some(Float(json!(HALO_WIDTH))),
                text_halo_blur: Some(Float(json!(HALO_BLUR))),
                ..Default::default()
            }),
        },
        // water_label_lakes
        StyleLayer::Symbol {
            source: Some(SOURCE.into()),
            source_layer: "water_name".into(),
            minzoom: None,
            filter: Some(Filter(json!(["in", "class", "lake", "water"]))),
            layout: Layout {
                text_field: Some(json!(["get", "name"])),
                text_size: Some(Float(json!(TEXT))),
                ..Default::default()
            },
            paint: Some(Paint {
                text_color: Some(palette.water_label.clone()),
                text_halo_color: Some(palette.water_label_halo.clone()),
                text_halo_width: Some(Float(json!(HALO_WIDTH))),
                text_halo_blur: Some(Float(json!(HALO_BLUR))),
                ..Default::default()
            }),
        },
        // roads_labels_junction, motorway exits, named under their symbol
        StyleLayer::Symbol {
            source: Some(SOURCE.into()),
            source_layer: "transportation_name".into(),
            minzoom: Some(detail.exits),
            filter: Some(Filter(json!(["==", "subclass", "junction"]))),
            layout: Layout {
                icon_image: Some(json!("junction")),
                text_field: Some(json!(["get", "name"])),
                text_size: Some(Float(json!(SMALL_TEXT))),
                text_anchor: Some(json!("top")),
                text_offset: Some(json!([0, 1.0])),
                ..Default::default()
            },
            paint: Some(Paint {
                text_color: Some(palette.label.clone()),
                text_halo_color: Some(palette.label_halo.clone()),
                text_halo_width: Some(Float(json!(HALO_WIDTH))),
                text_halo_blur: Some(Float(json!(HALO_BLUR))),
                ..Default::default()
            }),
        },
        // roads_labels_major
        StyleLayer::Symbol {
            source: Some(SOURCE.into()),
            source_layer: "transportation_name".into(),
            minzoom: None,
            filter: Some(Filter(json!([
                "all",
                ["in", "class", "motorway", "trunk", "primary", "secondary"],
                ["!=", "subclass", "junction"]
            ]))),
            layout: Layout {
                text_field: Some(json!(["get", "name"])),
                text_size: Some(Float(json!(LARGE_TEXT))),
                ..Default::default()
            },
            paint: Some(Paint {
                text_color: Some(palette.label.clone()),
                text_halo_color: Some(palette.label_halo.clone()),
                text_halo_width: Some(Float(json!(HALO_WIDTH))),
                text_halo_blur: Some(Float(json!(HALO_BLUR))),
                ..Default::default()
            }),
        },
        // places_subplace
        StyleLayer::Symbol {
            source: Some(SOURCE.into()),
            source_layer: "place".into(),
            minzoom: Some(detail.neighbourhoods),
            filter: Some(Filter(json!([
                "in",
                "class",
                "neighbourhood",
                "suburb",
                "quarter"
            ]))),
            layout: Layout {
                text_field: Some(json!(["get", "name"])),
                text_size: Some(linear_zoom_interpolation(&[
                    (11.0, SMALL_TEXT),
                    (14.0, LARGE_TEXT),
                    (18.0, 16.0),
                ])),
                ..Default::default()
            },
            paint: Some(Paint {
                text_color: Some(palette.label.clone()),
                text_halo_color: Some(palette.label_halo.clone()),
                text_halo_width: Some(Float(json!(HALO_WIDTH))),
                text_halo_blur: Some(Float(json!(HALO_BLUR))),
                ..Default::default()
            }),
        },
        // stations, named under their symbol
        StyleLayer::Symbol {
            source: Some(SOURCE.into()),
            source_layer: "poi".into(),
            minzoom: Some(detail.stations),
            filter: Some(Filter(json!([
                "all",
                ["==", "class", "railway"],
                ["in", "subclass", "station", "halt"]
            ]))),
            layout: Layout {
                icon_image: Some(json!("station")),
                text_field: Some(json!(["get", "name"])),
                text_size: Some(Float(json!(TEXT))),
                text_anchor: Some(json!("top")),
                text_offset: Some(json!([0, 1.0])),
                ..Default::default()
            },
            paint: Some(Paint {
                text_color: Some(palette.station.clone()),
                text_halo_color: Some(palette.label_halo.clone()),
                text_halo_width: Some(Float(json!(HALO_WIDTH))),
                text_halo_blur: Some(Float(json!(HALO_BLUR))),
                ..Default::default()
            }),
        },
        // tram_stops, named under their symbol
        StyleLayer::Symbol {
            source: Some(SOURCE.into()),
            source_layer: "poi".into(),
            minzoom: Some(16.0),
            filter: Some(Filter(json!([
                "all",
                ["==", "class", "railway"],
                ["==", "subclass", "tram_stop"]
            ]))),
            layout: Layout {
                icon_image: Some(json!("tram_stop")),
                text_field: Some(json!(["get", "name"])),
                text_size: Some(Float(json!(SMALL_TEXT))),
                text_anchor: Some(json!("top")),
                text_offset: Some(json!([0, 1.0])),
                ..Default::default()
            },
            paint: Some(Paint {
                text_color: Some(palette.station.clone()),
                text_halo_color: Some(palette.label_halo.clone()),
                text_halo_width: Some(Float(json!(HALO_WIDTH))),
                text_halo_blur: Some(Float(json!(HALO_BLUR))),
                ..Default::default()
            }),
        },
        // bus_stops, named under their symbol
        StyleLayer::Symbol {
            source: Some(SOURCE.into()),
            source_layer: "poi".into(),
            minzoom: Some(16.0),
            filter: Some(Filter(json!(["==", "class", "bus"]))),
            layout: Layout {
                icon_image: Some(json!("bus_stop")),
                text_field: Some(json!(["get", "name"])),
                text_size: Some(Float(json!(SMALL_TEXT))),
                text_anchor: Some(json!("top")),
                text_offset: Some(json!([0, 1.0])),
                ..Default::default()
            },
            paint: Some(Paint {
                text_color: Some(palette.station.clone()),
                text_halo_color: Some(palette.label_halo.clone()),
                text_halo_width: Some(Float(json!(HALO_WIDTH))),
                text_halo_blur: Some(Float(json!(HALO_BLUR))),
                ..Default::default()
            }),
        },
        // peaks, a symbol on the peak itself, named under it
        StyleLayer::Symbol {
            source: Some(SOURCE.into()),
            source_layer: "mountain_peak".into(),
            minzoom: Some(detail.peaks),
            filter: Some(Filter(json!(["in", "class", "peak", "volcano"]))),
            layout: Layout {
                icon_image: Some(json!("peak")),
                text_field: Some(json!([
                    "case",
                    ["<", ["zoom"], detail.peak_heights],
                    ["get", "name"],
                    ["!has", "ele"],
                    ["get", "name"],
                    ["!has", "name"],
                    ["concat", ["get", "ele"], " m"],
                    ["concat", ["get", "name"], "\n", ["get", "ele"], " m"]
                ])),
                text_size: Some(Float(json!(TEXT))),
                text_anchor: Some(json!("top")),
                text_offset: Some(json!([0, 0.7])),
                // Highest first, and those without an elevation last.
                symbol_sort_key: Some(Float(json!(["-", ["coalesce", ["get", "ele"], 0]]))),
                ..Default::default()
            },
            paint: Some(Paint {
                text_color: Some(palette.peak.clone()),
                text_halo_color: Some(palette.label_halo.clone()),
                text_halo_width: Some(Float(json!(HALO_WIDTH))),
                text_halo_blur: Some(Float(json!(HALO_BLUR))),
                ..Default::default()
            }),
        },
        // Regions, settlements and countries last, so their labels are placed before any other.
        // places_region
        StyleLayer::Symbol {
            source: Some(SOURCE.into()),
            source_layer: "place".into(),
            minzoom: Some(detail.regions),
            filter: Some(Filter(json!(["==", "class", "state"]))),
            layout: Layout {
                text_field: Some(place_name(detail.local_names)),
                text_size: Some(linear_zoom_interpolation(&[(3.0, 11.0), (7.0, 16.0)])),
                ..Default::default()
            },
            paint: Some(Paint {
                text_color: Some(palette.label.clone()),
                text_halo_color: Some(palette.label_halo.clone()),
                text_halo_width: Some(Float(json!(HALO_WIDTH))),
                text_halo_blur: Some(Float(json!(HALO_BLUR))),
                ..Default::default()
            }),
        },
        // places_locality
        StyleLayer::Symbol {
            source: Some(SOURCE.into()),
            source_layer: "place".into(),
            minzoom: None,
            filter: Some(Filter(json!(["in", "class", "city", "town", "village"]))),
            layout: Layout {
                text_field: Some(place_name(detail.local_names)),
                text_size: Some(settlement_text_size()),
                // Keeps villages from packing edge to edge, the curve being Protomaps' own.
                text_padding: Some(linear_zoom_interpolation(&[
                    (5.0, 3.0),
                    (8.0, 7.0),
                    (12.0, 11.0),
                ])),
                ..Default::default()
            },
            paint: Some(Paint {
                text_color: Some(palette.label.clone()),
                text_halo_color: Some(palette.label_halo.clone()),
                text_halo_width: Some(Float(json!(HALO_WIDTH))),
                text_halo_blur: Some(Float(json!(HALO_BLUR))),
                ..Default::default()
            }),
        },
        // places_country
        StyleLayer::Symbol {
            source: Some(SOURCE.into()),
            source_layer: "place".into(),
            minzoom: None,
            filter: Some(Filter(json!(["==", "class", "country"]))),
            layout: Layout {
                text_field: Some(json!(["get", "name:en"])),
                text_size: Some(Float(json!(18.0))),
                ..Default::default()
            },
            paint: Some(Paint {
                text_color: Some(palette.label.clone()),
                text_halo_color: Some(palette.label_halo.clone()),
                text_halo_width: Some(Float(json!(HALO_WIDTH))),
                text_halo_blur: Some(Float(json!(HALO_BLUR))),
                ..Default::default()
            }),
        },
    ]);

    let icons = HashMap::from([
        (
            "peak".to_string(),
            vec![
                // Twice as wide as the halo, as the triangle covers half of it.
                IconShape::line(
                    vec![[0.0, -5.0], [6.0, 5.0], [-6.0, 5.0], [0.0, -5.0]],
                    palette.label_halo.clone(),
                    2.0 * HALO_WIDTH as f32,
                ),
                IconShape::fill(
                    vec![[0.0, -5.0], [6.0, 5.0], [-6.0, 5.0]],
                    palette.peak.clone(),
                ),
            ],
        ),
        (
            "station".to_string(),
            badge(8.5, train(), &palette.station, &palette.background),
        ),
        (
            "tram_stop".to_string(),
            badge(7.0, tram(), &palette.station, &palette.background),
        ),
        (
            "bus_stop".to_string(),
            badge(7.0, bus(), &palette.station, &palette.background),
        ),
        (
            "junction".to_string(),
            badge(7.0, arrow(), &palette.label, &palette.background),
        ),
    ]);

    Style {
        layers,
        icons,
        ..Default::default()
    }
}

/// Shapes drawn in a badge's ink, lines drawn in it with their width, and holes then cut out of
/// them in the badge's color, all within 5 points of the middle.
struct Pictogram {
    ink: Vec<Vec<[f32; 2]>>,
    strokes: Vec<(Vec<[f32; 2]>, f32)>,
    holes: Vec<Vec<[f32; 2]>>,
}

/// `pictogram` in `ink` on a rounded square of `color` reaching `half` from where the icon stands
/// to each side, outlined in `ink`.
fn badge(half: f32, pictogram: Pictogram, color: &Color, ink: &Color) -> Vec<IconShape> {
    let outline = HALO_WIDTH as f32;
    let radius = half * 0.35;
    let scale = (half - 1.5) / 5.0;
    let fill = |corners: Vec<[f32; 2]>, color: &Color| IconShape::fill(corners, color.clone());
    let scaled = |polygon: Vec<[f32; 2]>| {
        polygon
            .into_iter()
            .map(|[x, y]| [x * scale, y * scale])
            .collect()
    };

    [
        fill(
            rounded_rect(
                [-half - outline, -half - outline],
                [half + outline, half + outline],
                radius + outline,
            ),
            ink,
        ),
        fill(rounded_rect([-half, -half], [half, half], radius), color),
    ]
    .into_iter()
    .chain(
        pictogram
            .ink
            .into_iter()
            .map(|part| fill(scaled(part), ink)),
    )
    .chain(
        pictogram
            .strokes
            .into_iter()
            .map(|(line, width)| IconShape::line(scaled(line), ink.clone(), width * scale)),
    )
    .chain(
        pictogram
            .holes
            .into_iter()
            .map(|hole| fill(scaled(hole), color)),
    )
    .collect()
}

/// Front of a train.
fn train() -> Pictogram {
    Pictogram {
        ink: vec![
            rounded_rect([-3.5, -5.0], [3.5, 2.5], 1.8),
            vec![[-2.0, 2.5], [-0.8, 2.5], [-2.2, 5.0], [-3.4, 5.0]],
            vec![[2.0, 2.5], [0.8, 2.5], [2.2, 5.0], [3.4, 5.0]],
        ],
        strokes: vec![],
        holes: vec![
            rect([-2.4, -3.8], [2.4, -1.0]),
            rect([-2.4, 0.3], [-1.2, 1.3]),
            rect([1.2, 0.3], [2.4, 1.3]),
        ],
    }
}

/// Front of a tram, with its pantograph.
fn tram() -> Pictogram {
    Pictogram {
        ink: vec![
            rect([-2.2, -5.2], [2.2, -4.2]),
            rect([-0.5, -4.5], [0.5, -3.0]),
            rounded_rect([-3.0, -3.2], [3.0, 3.0], 1.2),
            rect([-2.6, 3.0], [-1.2, 4.6]),
            rect([1.2, 3.0], [2.6, 4.6]),
        ],
        strokes: vec![],
        holes: vec![
            rect([-2.0, -2.2], [2.0, 0.2]),
            rect([-2.0, 1.2], [-1.0, 2.0]),
            rect([1.0, 1.2], [2.0, 2.0]),
        ],
    }
}

/// Front of a bus.
fn bus() -> Pictogram {
    Pictogram {
        ink: vec![
            rounded_rect([-3.6, -4.6], [3.6, 3.0], 1.0),
            rect([-3.2, 3.0], [-1.6, 4.6]),
            rect([1.6, 3.0], [3.2, 4.6]),
        ],
        strokes: vec![],
        holes: vec![
            rect([-2.6, -3.6], [2.6, -0.4]),
            rect([-2.6, 1.0], [-1.4, 2.0]),
            rect([1.4, 1.0], [2.6, 2.0]),
        ],
    }
}

/// Arrow pointing up and right.
fn arrow() -> Pictogram {
    Pictogram {
        ink: vec![vec![[4.5, -4.5], [4.5, 1.5], [-1.5, -4.5]]],
        // Ends square, flush with the head's long side.
        strokes: vec![(vec![[-4.0, 4.0], [1.5, -1.5]], 2.3)],
        holes: vec![],
    }
}

/// Rectangle from corner `a` to corner `b`.
fn rect([x0, y0]: [f32; 2], [x1, y1]: [f32; 2]) -> Vec<[f32; 2]> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

/// Rectangle from corner `a` to corner `b`, with its corners rounded to `radius`.
fn rounded_rect([x0, y0]: [f32; 2], [x1, y1]: [f32; 2], radius: f32) -> Vec<[f32; 2]> {
    const STEPS: usize = 4;
    let corners = [
        ([x1 - radius, y0 + radius], -90.0_f32),
        ([x1 - radius, y1 - radius], 0.0),
        ([x0 + radius, y1 - radius], 90.0),
        ([x0 + radius, y0 + radius], 180.0),
    ];
    corners
        .into_iter()
        .flat_map(|([x, y], start)| {
            (0..=STEPS).map(move |step| {
                let angle = (start + 90.0 * step as f32 / STEPS as f32).to_radians();
                [x + radius * angle.cos(), y + radius * angle.sin()]
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expression::Context;
    use serde_json::Value;
    use std::collections::HashMap;

    #[test]
    fn a_color_toward_the_background_keeps_part_of_its_contrast() {
        let color = toward(&"#000000".into(), &"#ffffff".into(), 0.25);
        assert_eq!(color.0, json!("#404040ff"));
    }

    #[test]
    fn a_color_toward_the_background_keeps_its_opacity() {
        let color = toward(&"#000000".into(), &"rgba(255, 255, 255, 0.8)".into(), 0.5);
        assert_eq!(color.0, json!("#808080cc"));
    }

    #[test]
    fn soft_palettes_fade_lines_and_text_but_not_halos() {
        for (palette, soft) in [
            (Palette::light(), Palette::soft_light()),
            (Palette::dark(), Palette::soft_dark()),
        ] {
            assert_ne!(soft.road.0, palette.road.0);
            assert_ne!(soft.label.0, palette.label.0);
            assert_eq!(soft.label_halo.0, palette.label_halo.0);
            assert_eq!(soft.background.0, palette.background.0);
        }
    }

    /// Size the style gives a label, found the way the renderer finds it: the layer which asks
    /// for this source layer and whose filter the feature passes.
    fn label_size(style: &Style, source: &str, properties: Value, zoom: u8) -> f32 {
        let context = Context::new(
            "Point".to_owned(),
            serde_json::from_value::<HashMap<String, Value>>(properties).unwrap(),
            zoom,
        );

        let sizes: Vec<f32> = style
            .layers
            .iter()
            .filter_map(|layer| match layer {
                StyleLayer::Symbol {
                    source_layer,
                    filter,
                    layout,
                    ..
                } if source_layer.matches(source)
                    && filter
                        .as_ref()
                        .is_some_and(|filter| filter.matches(&context)) =>
                {
                    layout
                        .text_size
                        .as_ref()
                        .map(|size| size.evaluate(&context))
                }
                _ => None,
            })
            .collect();

        assert_eq!(
            sizes.len(),
            1,
            "expected one label for {source}, got {sizes:?}"
        );
        sizes[0]
    }

    /// OpenMapTiles' `rank` is a placement priority where 1 is the most prominent — Berlin is 2,
    /// Wrocław 7, and the villages around it 11 to 15. Sizing labels by it drew villages larger
    /// than the city.
    #[test]
    fn a_city_is_labelled_larger_than_a_village() {
        let style = Waymark::new(Palette::light()).build();

        for zoom in [6, 10, 14] {
            assert!(
                label_size(&style, "place", json!({"class": "city", "rank": 7}), zoom)
                    > label_size(
                        &style,
                        "place",
                        json!({"class": "village", "rank": 12}),
                        zoom
                    ),
                "zoom {zoom}"
            );
        }
    }

    #[test]
    fn a_town_is_labelled_between_a_city_and_a_village() {
        let style = Waymark::new(Palette::light()).build();
        let size = |class| label_size(&style, "place", json!({ "class": class, "rank": 11 }), 12);

        assert!(size("city") > size("town"));
        assert!(size("town") > size("village"));
    }

    /// OpenMapTiles keeps house numbers in a layer of their own, only in its zoom 14 tiles. The
    /// label waits for the map, not the tile, to reach zoom 18.
    #[test]
    fn a_house_number_is_labelled_from_zoom_18() {
        let style = Waymark::new(Palette::light()).build();
        let context = Context::new(
            "Point".to_owned(),
            HashMap::from([("housenumber".to_owned(), json!("12a"))]),
            14,
        );

        let labels: Vec<_> = style
            .layers
            .iter()
            .filter_map(|layer| match layer {
                StyleLayer::Symbol {
                    source_layer,
                    filter,
                    layout,
                    minzoom,
                    ..
                } if source_layer.matches("housenumber")
                    && filter
                        .as_ref()
                        .is_none_or(|filter| filter.matches(&context)) =>
                {
                    Some((layout.text(&context), *minzoom))
                }
                _ => None,
            })
            .collect();

        assert_eq!(labels, [(Some("12a".to_owned()), Some(18.0))]);
    }

    /// Every class of road OpenMapTiles has a tunnel of.
    const ROAD_CLASSES: [&str; 9] = [
        "motorway",
        "trunk",
        "primary",
        "secondary",
        "tertiary",
        "minor",
        "service",
        "track",
        "path",
    ];

    /// Widths of the line layers which draw a feature of `source`, in the order they are drawn,
    /// found the way the renderer finds them.
    fn line_widths(style: &Style, source: &str, properties: Value, zoom: u8) -> Vec<f32> {
        let context = Context::new(
            "LineString".to_owned(),
            serde_json::from_value::<HashMap<String, Value>>(properties).unwrap(),
            zoom,
        );

        style
            .layers
            .iter()
            .filter_map(|layer| match layer {
                StyleLayer::Line {
                    source_layer,
                    filter,
                    paint,
                    ..
                } if source_layer.matches(source)
                    && filter
                        .as_ref()
                        .is_none_or(|filter| filter.matches(&context)) =>
                {
                    Some(
                        paint
                            .line_width
                            .as_ref()
                            .map_or(1.0, |width| width.evaluate(&context)),
                    )
                }
                _ => None,
            })
            .collect()
    }

    /// OpenMapTiles has areas in `transportation` too: pedestrian squares, bridges and piers.
    /// Outlined as roads, a square came out ringed with a path's dashes.
    #[test]
    fn roads_are_not_drawn_around_areas() {
        let style = Waymark::new(Palette::light()).build();
        let classes = ROAD_CLASSES.iter().chain(&["bridge", "pier"]);

        for (class, brunnel) in classes
            .flat_map(|class| ["tunnel", "bridge", "ford", ""].map(|brunnel| (class, brunnel)))
        {
            let properties = serde_json::from_value::<HashMap<String, Value>>(json!({
                "class": class,
                "subclass": class,
                "brunnel": brunnel,
            }))
            .unwrap();
            let area = Context::new("Polygon".to_owned(), properties, 16);

            for layer in &style.layers {
                if let StyleLayer::Line {
                    source_layer,
                    filter,
                    ..
                } = layer
                    && source_layer.matches("transportation")
                {
                    assert!(
                        filter.as_ref().is_some_and(|filter| !filter.matches(&area)),
                        "{class} {brunnel} area drawn by {filter:?}"
                    );
                }
            }
        }
    }

    /// A tunnel is drawn as a dashed casing with the road over it, whatever the road. Motorway
    /// and trunk tunnels used to get only the casing.
    #[test]
    fn a_tunnel_has_a_casing_and_a_road() {
        let style = Waymark::new(Palette::light()).build();

        for class in ROAD_CLASSES {
            assert_eq!(
                line_widths(
                    &style,
                    "transportation",
                    json!({"class": class, "brunnel": "tunnel"}),
                    16
                )
                .len(),
                2,
                "{class}"
            );
        }
    }

    #[test]
    fn a_country_border_is_drawn_on_land_but_not_at_sea() {
        let style = Waymark::new(Palette::light()).build();
        let border = |maritime| {
            let properties = json!({"admin_level": 2, "maritime": maritime});
            line_widths(&style, "boundary", properties, 4).len()
        };

        assert_eq!(border(0), 1);
        assert_eq!(border(1), 0);
    }

    fn quiet() -> Style {
        Waymark::new(Palette::light())
            .detail(Detail::quiet())
            .build()
    }

    #[test]
    fn quiet_detail_names_regions_only_from_up_close() {
        let region = json!({"class": "state", "name": "Dolnośląskie"});

        assert!(labels(&quiet(), "place", region.clone(), 4).is_empty());
        assert_eq!(labels(&quiet(), "place", region, 5), ["Dolnośląskie"]);
    }

    #[test]
    fn quiet_detail_names_places_in_english_from_afar() {
        let city = json!({"class": "city", "name": "Wrocław", "name:en": "Wroclaw"});
        let village = json!({"class": "village", "name": "Wilkszyn"});

        assert_eq!(labels(&quiet(), "place", city.clone(), 5), ["Wroclaw"]);
        assert_eq!(labels(&quiet(), "place", city, 6), ["Wrocław"]);
        assert_eq!(labels(&quiet(), "place", village, 5), ["Wilkszyn"]);
    }

    #[test]
    fn quiet_detail_draws_thinner_borders_from_afar() {
        let border = json!({"admin_level": 2, "maritime": 0});

        assert_eq!(line_widths(&quiet(), "boundary", border.clone(), 3), [1.0]);
        assert_eq!(line_widths(&quiet(), "boundary", border, 6), [2.0]);
    }

    #[test]
    fn quiet_detail_shows_peaks_and_then_their_heights_only_from_up_close() {
        let peak = json!({"class": "peak", "name": "Śnieżka", "ele": 1603});

        assert!(symbols(&quiet(), "mountain_peak", peak.clone(), 9).is_empty());
        assert_eq!(
            labels(&quiet(), "mountain_peak", peak.clone(), 10),
            ["Śnieżka"]
        );
        assert_eq!(
            labels(&quiet(), "mountain_peak", peak, 12),
            ["Śnieżka\n1603 m"]
        );
    }

    #[test]
    fn quiet_detail_shows_neighbourhoods_stations_and_exits_only_from_up_close() {
        let features = [
            ("place", json!({"class": "suburb", "name": "Biskupin"}), 13),
            (
                "poi",
                json!({"class": "railway", "subclass": "station", "name": "Wrocław Główny"}),
                12,
            ),
            (
                "transportation_name",
                json!({"subclass": "junction", "name": "Wrocław Południe"}),
                13,
            ),
        ];

        for (source, properties, zoom) in features {
            assert!(symbols(&quiet(), source, properties.clone(), zoom - 1).is_empty());
            assert!(!symbols(&quiet(), source, properties, zoom).is_empty());
        }
    }

    #[test]
    fn quiet_detail_draws_paths_and_tram_lines_only_from_up_close() {
        let lines = [
            json!({"class": "path"}),
            json!({"class": "track", "brunnel": "bridge"}),
            json!({"class": "path", "brunnel": "tunnel"}),
            json!({"class": "transit"}),
        ];

        for line in lines {
            assert!(line_widths(&quiet(), "transportation", line.clone(), 14).is_empty());
            assert!(!line_widths(&quiet(), "transportation", line, 15).is_empty());
        }
    }

    /// Each class of road grows, or at least does not shrink, as the map zooms in.
    #[test]
    fn a_road_never_gets_thinner_when_zooming_in() {
        let style = Waymark::new(Palette::light()).build();

        for class in ROAD_CLASSES {
            let widths: Vec<f32> = (0..=22)
                .map(|zoom| {
                    line_widths(&style, "transportation", json!({ "class": class }), zoom)
                        .into_iter()
                        .sum()
                })
                .collect();

            assert!(
                widths.windows(2).all(|pair| pair[0] <= pair[1]),
                "{class}: {widths:?}"
            );
        }
    }

    /// Railways show among roads from afar, and close up are as they were, wide enough for their
    /// ties to show.
    #[test]
    fn a_railway_is_as_wide_as_a_motorway_from_afar() {
        let style = Waymark::new(Palette::light()).build();
        let widest = |class: &str, zoom| {
            line_widths(&style, "transportation", json!({ "class": class }), zoom)
                .into_iter()
                .fold(0.0, f32::max)
        };

        for zoom in [6, 9, 12] {
            let (rail, motorway) = (widest("rail", zoom), widest("motorway", zoom));
            assert!(
                (rail - motorway).abs() < 0.01,
                "zoom {zoom}: {rail} {motorway}"
            );
        }
        for (zoom, width) in [(15, 3.0), (18, 7.5)] {
            let rail = widest("rail", zoom);
            assert!((rail - width).abs() < 0.01, "zoom {zoom}: {rail}");
        }
    }

    /// Ties under a pixel wide only show as ties when far apart.
    #[test]
    fn railway_ties_are_far_apart_from_afar() {
        let style = Waymark::new(Palette::light()).build();
        let ties = |zoom| {
            dashes(&style, "transportation", json!({"class": "rail"}), zoom)
                .into_iter()
                .find(|dashes| !dashes.is_empty())
                .unwrap()
        };

        assert_eq!(ties(12), [8.0, 8.0]);
        assert_eq!(ties(16), [4.0, 2.0]);
    }

    /// The casing is drawn under the road, so only what is wider than the road shows. It used to
    /// be a line a pixel wide, hidden as soon as the road grew past that.
    #[test]
    fn a_tunnel_casing_shows_either_side_of_its_road() {
        let style = Waymark::new(Palette::light()).build();

        for class in ROAD_CLASSES {
            for zoom in [15, 16, 18] {
                let widths = line_widths(
                    &style,
                    "transportation",
                    json!({"class": class, "brunnel": "tunnel"}),
                    zoom,
                );
                let [casing, road] = widths[..] else {
                    panic!("{class} at zoom {zoom}: expected a casing and a road, got {widths:?}");
                };

                assert!(
                    casing >= road + 1.0,
                    "{class} at zoom {zoom}: casing {casing}, road {road}"
                );
            }
        }
    }

    /// Dash patterns of the line layers which draw a feature of `source`, in the order they are
    /// drawn, empty for a solid line. Found the way the renderer finds them.
    fn dashes(style: &Style, source: &str, properties: Value, zoom: u8) -> Vec<Vec<f32>> {
        let context = Context::new(
            "LineString".to_owned(),
            serde_json::from_value::<HashMap<String, Value>>(properties).unwrap(),
            zoom,
        );

        style
            .layers
            .iter()
            .filter_map(|layer| match layer {
                StyleLayer::Line {
                    source_layer,
                    filter,
                    paint,
                    ..
                } if source_layer.matches(source)
                    && filter
                        .as_ref()
                        .is_none_or(|filter| filter.matches(&context)) =>
                {
                    Some(
                        paint
                            .line_dasharray
                            .as_ref()
                            .and_then(|dashes| dashes.evaluate(&context))
                            .unwrap_or_default(),
                    )
                }
                _ => None,
            })
            .collect()
    }

    /// An unpaved road is dashed, on a bridge too, and a paved one, or one of unknown surface,
    /// is solid.
    #[test]
    fn an_unpaved_road_is_dashed() {
        let style = Waymark::new(Palette::light()).build();

        for class in ["primary", "secondary", "tertiary", "minor", "service"] {
            for brunnel in [None, Some("bridge")] {
                let road = |surface: Option<&str>| {
                    let mut properties = json!({ "class": class });
                    if let Some(surface) = surface {
                        properties["surface"] = json!(surface);
                    }
                    if let Some(brunnel) = brunnel {
                        properties["brunnel"] = json!(brunnel);
                    }
                    dashes(&style, "transportation", properties, 16)
                };

                let [unpaved] = &road(Some("unpaved"))[..] else {
                    panic!("{class} {brunnel:?}: expected one line");
                };
                assert!(!unpaved.is_empty(), "{class} {brunnel:?}");
                assert_eq!(
                    road(Some("paved")),
                    [Vec::<f32>::new()],
                    "{class} {brunnel:?}"
                );
                assert_eq!(road(None), [Vec::<f32>::new()], "{class} {brunnel:?}");
            }
        }
    }

    /// A ramp, such as a motorway exit, is drawn once, by its own road: as a casing and a road in
    /// a tunnel, and as one road elsewhere. A ramp layer of their own drew ramps a second time.
    #[test]
    fn a_ramp_is_drawn_once() {
        let style = Waymark::new(Palette::light()).build();
        let drawn = |properties| line_widths(&style, "transportation", properties, 16).len();

        for class in ["motorway", "trunk", "primary", "secondary"] {
            assert_eq!(drawn(json!({"class": class, "ramp": 1})), 1, "{class}");
            assert_eq!(
                drawn(json!({"class": class, "ramp": 1, "brunnel": "bridge"})),
                1,
                "{class} on a bridge"
            );
            assert_eq!(
                drawn(json!({"class": class, "ramp": 1, "brunnel": "tunnel"})),
                2,
                "{class} in a tunnel"
            );
        }
    }

    /// Text and icon which each of the style's symbol layers gives a feature of `source`, at
    /// `zoom`, found the way the renderer finds them.
    fn symbols(
        style: &Style,
        source: &str,
        properties: Value,
        zoom: u8,
    ) -> Vec<(Option<String>, Option<String>)> {
        let context = Context::new(
            "Point".to_owned(),
            serde_json::from_value::<HashMap<String, Value>>(properties).unwrap(),
            zoom,
        );

        style
            .layers
            .iter()
            .filter_map(|layer| match layer {
                StyleLayer::Symbol {
                    source_layer,
                    filter,
                    layout,
                    minzoom,
                    ..
                } if source_layer.matches(source)
                    && minzoom.is_none_or(|minzoom| f32::from(zoom) >= minzoom)
                    && filter
                        .as_ref()
                        .is_none_or(|filter| filter.matches(&context)) =>
                {
                    Some((layout.text(&context), layout.icon_image(&context)))
                }
                _ => None,
            })
            .collect()
    }

    /// Texts which the style's symbol layers give a feature of `source`, at `zoom`.
    fn labels(style: &Style, source: &str, properties: Value, zoom: u8) -> Vec<String> {
        symbols(style, source, properties, zoom)
            .into_iter()
            .filter_map(|(text, _)| text)
            .collect()
    }

    /// Index of the symbol layer which draws a feature of `source`, found the way the renderer
    /// finds it.
    fn symbol_layer(style: &Style, source: &str, properties: Value) -> usize {
        let context = Context::new(
            "Point".to_owned(),
            serde_json::from_value::<HashMap<String, Value>>(properties).unwrap(),
            18,
        );
        style
            .layers
            .iter()
            .position(|layer| {
                matches!(layer, StyleLayer::Symbol { source_layer, filter, .. }
                    if source_layer.matches(source)
                        && filter.as_ref().is_none_or(|filter| filter.matches(&context)))
            })
            .unwrap()
    }

    /// Where peaks collide, the one kept is the highest, whichever tile it is on.
    #[test]
    fn higher_peaks_are_placed_first() {
        let style = Waymark::new(Palette::light()).build();
        let sort_key = |properties: Value| {
            let StyleLayer::Symbol { layout, .. } =
                &style.layers[symbol_layer(&style, "mountain_peak", properties.clone())]
            else {
                unreachable!()
            };
            let context = Context::new(
                "Point".to_owned(),
                serde_json::from_value::<HashMap<String, Value>>(properties).unwrap(),
                12,
            );
            layout.symbol_sort_key(&context)
        };

        let sniezka = sort_key(json!({"class": "peak", "name": "Śnieżka", "ele": 1603}));
        let kravi_hora = sort_key(json!({"class": "peak", "name": "Kraví hora", "ele": 1072}));
        let unmeasured = sort_key(json!({"class": "peak", "name": "Hromovka"}));

        assert!(sniezka < kravi_hora && kravi_hora < unmeasured);
    }

    /// Labels of higher layers are placed first, and a town's name is what tells where the map is.
    #[test]
    fn settlements_and_countries_win_over_peaks_stations_and_stops() {
        let style = Waymark::new(Palette::light()).build();
        let town = symbol_layer(&style, "place", json!({"class": "town", "name": "Karpacz"}));
        let country = symbol_layer(
            &style,
            "place",
            json!({"class": "country", "name": "Poland"}),
        );

        for (source, properties) in [
            ("mountain_peak", json!({"class": "peak", "name": "Śnieżka"})),
            (
                "poi",
                json!({"class": "railway", "subclass": "station", "name": "Karpacz"}),
            ),
            (
                "poi",
                json!({"class": "railway", "subclass": "tram_stop", "name": "Rynek"}),
            ),
            ("poi", json!({"class": "bus", "name": "Rynek"})),
        ] {
            let layer = symbol_layer(&style, source, properties.clone());
            assert!(town > layer && country > layer, "{properties}");
        }
    }

    /// Glyphs drawn as text look different in each font, and some fonts have none of them.
    /// Relief and contour lines run under peaks, which stand out from them by a halo, as their
    /// names do.
    #[test]
    fn a_peak_has_a_halo_like_its_name() {
        use crate::style::IconGeometry;

        let style = Waymark::new(Palette::light()).build();

        match style.icons["peak"].as_slice() {
            [
                IconShape {
                    geometry: IconGeometry::Line(halo),
                    paint,
                },
                IconShape {
                    geometry: IconGeometry::Fill(_),
                    ..
                },
            ] => {
                assert_eq!(halo.first(), halo.last(), "the halo goes all the way round");
                let color = paint.line_color.as_ref().map(|color| &color.0);
                assert_eq!(color, Some(&Palette::light().label_halo.0));
            }
            other => panic!("expected a halo under the triangle, got {other:?}"),
        }
    }

    #[test]
    fn symbols_are_icons_of_the_style_named_by_one_layer() {
        let style = Waymark::new(Palette::light()).build();
        let features = [
            (
                "poi",
                json!({"class": "railway", "subclass": "station", "name": "Wrocław Główny"}),
                "station",
            ),
            (
                "poi",
                json!({"class": "railway", "subclass": "halt", "name": "Wrocław Psie Pole"}),
                "station",
            ),
            (
                "poi",
                json!({"class": "railway", "subclass": "tram_stop", "name": "Rynek"}),
                "tram_stop",
            ),
            ("poi", json!({"class": "bus", "name": "Rynek"}), "bus_stop"),
            (
                "transportation_name",
                json!({"class": "motorway", "subclass": "junction", "name": "Wrocław Lotnisko"}),
                "junction",
            ),
            (
                "mountain_peak",
                json!({"class": "peak", "name": "Śnieżka", "ele": 1603}),
                "peak",
            ),
        ];

        for (source, properties, icon) in features {
            let symbols = symbols(&style, source, properties.clone(), 17);
            assert!(
                matches!(&symbols[..], [(Some(_), Some(found))] if found == icon),
                "{properties}: {symbols:?}"
            );
            assert!(style.icons.contains_key(icon), "{icon}");
        }
    }

    /// OpenMapTiles has railway stations as a `railway` with a `station` subclass. The style
    /// asked for a `station` class, as Protomaps has it, and drew none.
    #[test]
    fn a_railway_station_is_named() {
        let style = Waymark::new(Palette::light()).build();
        let station = json!({"class": "railway", "subclass": "station", "name": "Wrocław Główny"});

        assert!(
            labels(&style, "poi", station, 14).contains(&"Wrocław Główny".to_owned()),
            "{:?}",
            labels(
                &style,
                "poi",
                json!({"class": "railway", "subclass": "station", "name": "Wrocław Główny"}),
                14
            )
        );
    }

    fn relief() -> Style {
        Waymark::new(Palette::light())
            .hillshade("terrain")
            .contours("contours")
            .build()
    }

    #[test]
    fn relief_and_contour_lines_are_over_land_and_water_and_under_roads() {
        let style = relief();
        let hillshade = style
            .layers
            .iter()
            .position(|layer| matches!(layer, StyleLayer::Hillshade { .. }))
            .unwrap();
        let last_ground = style
            .layers
            .iter()
            .rposition(|layer| {
                matches!(layer, StyleLayer::Fill { source_layer, .. }
                    if source_layer.matches("landuse") || source_layer.matches("water"))
            })
            .unwrap();
        assert_eq!(hillshade, last_ground + 1);
        assert!(matches!(
            &style.layers[hillshade + 1..hillshade + 3],
            [StyleLayer::Contour { .. }, StyleLayer::Contour { .. }]
        ));
        assert!(matches!(
            &style.layers[hillshade + 3],
            StyleLayer::Line { source_layer, .. } if source_layer.matches("transportation")
        ));
    }

    #[test]
    fn relief_and_contour_lines_draw_from_their_sources() {
        let style = relief();
        let sources: Vec<_> = style
            .layer_sources()
            .filter_map(|(source, drawn)| drawn.and(source))
            .collect();
        assert_eq!(sources, ["terrain", "contours", "contours"]);
    }

    #[test]
    fn there_is_no_relief_unless_asked_for() {
        assert!(
            Waymark::new(Palette::dark())
                .build()
                .layer_sources()
                .all(|(_, drawn)| drawn.is_none())
        );
    }

    #[test]
    fn contour_lines_are_of_the_palette_color() {
        let style = Waymark::new(Palette {
            contour: "#c80000".into(),
            ..Palette::dark()
        })
        .contours("terrain")
        .build();
        let context = Context::new("LineString".to_owned(), HashMap::new(), 12);

        let lines: Vec<_> = style
            .layers
            .iter()
            .filter_map(|layer| match layer {
                StyleLayer::Contour {
                    paint: Some(paint), ..
                } => Some((
                    paint.line_color.as_ref()?.evaluate(&context),
                    paint.line_opacity.as_ref()?.evaluate(&context),
                )),
                _ => None,
            })
            .collect();

        let red = egui::Color32::from_rgb(200, 0, 0);
        assert_eq!(lines, [(red, 0.3), (red, 0.5)]);
    }
}
