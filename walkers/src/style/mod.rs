mod third_party;
pub mod waymark;

use color::Rgba8;
use egui::Color32;
use log::warn;
use serde::Deserialize;
pub use serde_json::{Value, json};
use std::{collections::HashMap, sync::LazyLock};
use thiserror::Error;

use crate::{
    expression::Context,
    styled_sources::Drawn,
    text::{Font, Fonts},
};

/// Style for rendering vector maps.
///
/// It is based on MapLibre's style specification, but only a small subset is supported.
/// Most notably, Walkers only read `layers` section of the style and applies it to the
/// [`crate::Tiles`] it is used with. In spite that, it should be possible to deserialize most
/// of the MapLibre's styles using `serde`, as unknown JSON/YAML fields are simply ignored.
///
/// <https://maplibre.org/maplibre-style-spec/>
#[derive(Deserialize)]
pub struct Style {
    pub layers: Vec<StyleLayer>,

    /// Icons, by name, each drawn as its shapes one over another.
    #[serde(default)]
    pub icons: HashMap<String, Vec<IconShape>>,

    /// Fonts which layers name in their `text-font`. egui's default ones, unless set.
    #[serde(skip, default = "default_fonts")]
    pub fonts: Vec<Font>,
}

/// egui's default fonts: Ubuntu Light, then Noto Emoji and egui's emoji icons for what it lacks.
pub(crate) static DEFAULT_FONTS: LazyLock<Fonts> = LazyLock::new(|| {
    let font = |name: &str, bytes: &'static [u8]| {
        Font::new(name, bytes).expect("egui's default fonts are readable")
    };
    Fonts::new([
        font("Ubuntu Light", epaint_default_fonts::UBUNTU_LIGHT),
        font("Noto Emoji", epaint_default_fonts::NOTO_EMOJI_REGULAR),
        font("Emoji Icon Font", epaint_default_fonts::EMOJI_ICON),
    ])
});

fn default_fonts() -> Vec<Font> {
    DEFAULT_FONTS.iter().cloned().collect()
}

/// Draws raster tiles as they are, and nothing else.
impl Default for Style {
    fn default() -> Self {
        Self {
            layers: vec![StyleLayer::Raster {
                source: None,
                paint: Paint::default(),
            }],
            icons: HashMap::new(),
            fonts: default_fonts(),
        }
    }
}

impl Style {
    /// Name of the source each layer draws from, if it says, and what it draws.
    pub(crate) fn layer_sources(
        &self,
    ) -> impl ExactSizeIterator<Item = (Option<&str>, Option<Drawn>)> {
        self.layers
            .iter()
            .map(|layer| (layer.source(), layer.drawn()))
    }

    /// Fonts which a layer of `layout` draws its text in: those it names, or all the style's if it
    /// names none the style has.
    pub(crate) fn fonts_of(&self, layout: &Layout) -> Fonts {
        let named: Vec<Font> = layout
            .font_names()
            .into_iter()
            .flatten()
            .filter_map(|name| self.fonts.iter().find(|font| font.name() == name))
            .cloned()
            .collect();
        if named.is_empty() {
            Fonts::new(self.fonts.iter().cloned())
        } else {
            Fonts::new(named)
        }
    }

    /// Paint of the background, which only the first layer can be.
    pub(crate) fn background(&self) -> Option<&Paint> {
        match self.layers.first() {
            Some(StyleLayer::Background { paint, .. }) => Some(paint),
            _ => None,
        }
    }
}

/// Which layer, or layers, of a vector tile a style layer draws from.
///
/// MapLibre names exactly one. Walkers also takes a list, for schemas which spread one concept
/// over several layers, and treats an empty name or an empty list as "all of them".
#[derive(Deserialize, Debug, Clone)]
#[serde(untagged)]
pub enum SourceLayer {
    One(String),
    Many(Vec<String>),
}

impl SourceLayer {
    /// Whether a tile layer of this name should be drawn.
    pub fn matches(&self, name: &str) -> bool {
        match self {
            SourceLayer::One(one) => one.is_empty() || one == name,
            SourceLayer::Many(many) => many.is_empty() || many.iter().any(|it| it == name),
        }
    }

    /// Matching everything is intended for sparse overlay tiles. Pointing dense basemap rules
    /// at it would scan every layer of every tile.
    pub fn is_all(&self) -> bool {
        match self {
            SourceLayer::One(one) => one.is_empty(),
            SourceLayer::Many(many) => many.is_empty(),
        }
    }
}

impl std::fmt::Display for SourceLayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SourceLayer::One(one) => write!(f, "'{one}'"),
            SourceLayer::Many(many) => write!(f, "{many:?}"),
        }
    }
}

impl From<&str> for SourceLayer {
    fn from(name: &str) -> Self {
        SourceLayer::One(name.to_owned())
    }
}

impl From<String> for SourceLayer {
    fn from(name: String) -> Self {
        SourceLayer::One(name)
    }
}

impl<const N: usize> From<[&str; N]> for SourceLayer {
    fn from(names: [&str; N]) -> Self {
        SourceLayer::Many(names.iter().map(|name| (*name).to_owned()).collect())
    }
}

impl From<&[&str]> for SourceLayer {
    fn from(names: &[&str]) -> Self {
        SourceLayer::Many(names.iter().map(|name| (*name).to_owned()).collect())
    }
}

/// One layer of a [`Style`].
///
/// `source` names the source the layer draws from, among those of a [`crate::StyledSources`].
/// When there is only one source, every layer draws from it, whatever it names.
#[derive(Deserialize, Debug)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum StyleLayer {
    Background {
        #[serde(default)]
        source: Option<String>,
        paint: Paint,
    },
    #[serde(rename_all = "kebab-case")]
    Fill {
        #[serde(default)]
        source: Option<String>,
        source_layer: SourceLayer,
        filter: Option<Filter>,
        paint: Paint,
    },
    #[serde(rename_all = "kebab-case")]
    Line {
        #[serde(default)]
        source: Option<String>,
        source_layer: SourceLayer,
        filter: Option<Filter>,
        paint: Paint,
    },
    #[serde(rename_all = "kebab-case")]
    Symbol {
        #[serde(default)]
        source: Option<String>,
        source_layer: SourceLayer,
        minzoom: Option<f32>,
        filter: Option<Filter>,
        layout: Layout,
        paint: Option<Paint>,
    },
    Circle {
        #[serde(default)]
        source: Option<String>,
        source_layer: SourceLayer,
        filter: Option<Filter>,
    },
    /// Shades elevation into relief, following MapLibre's `standard` method. Draws from a source
    /// made `with_elevation`, such as [`crate::sources::Mapterhorn`].
    Hillshade {
        #[serde(default)]
        source: Option<String>,
        #[serde(default)]
        paint: Paint,
    },
    /// Contour lines of elevation, labelled where `layout` has a `text-field`, and left out where
    /// `line-opacity` is 0.
    ///
    /// Each elevation is one feature, with `ele` in meters, and `level`, which is 1 for major lines
    /// and 0 for the others. By the zoom level of the elevation tiles, they are 200 meters apart at
    /// zoom 9, every 1000 major, down to 5 meters from zoom 16, every 25 major, and there are none
    /// below zoom 9.
    #[serde(rename_all = "kebab-case")]
    Contour {
        #[serde(default)]
        source: Option<String>,
        filter: Option<Filter>,
        #[serde(default)]
        layout: Layout,
        paint: Option<Paint>,
    },
    /// Draws raster tiles as they are.
    Raster {
        #[serde(default)]
        source: Option<String>,
        #[serde(default)]
        paint: Paint,
    },
    FillExtrusion,
}

impl StyleLayer {
    /// Name of the source the layer draws from, if it says.
    pub fn source(&self) -> Option<&str> {
        match self {
            StyleLayer::Background { source, .. }
            | StyleLayer::Fill { source, .. }
            | StyleLayer::Line { source, .. }
            | StyleLayer::Symbol { source, .. }
            | StyleLayer::Circle { source, .. }
            | StyleLayer::Hillshade { source, .. }
            | StyleLayer::Contour { source, .. }
            | StyleLayer::Raster { source, .. } => source.as_deref(),
            StyleLayer::FillExtrusion => None,
        }
    }

    /// What the layer makes of elevation, if anything.
    fn drawn(&self) -> Option<Drawn> {
        match self {
            StyleLayer::Hillshade { .. } => Some(Drawn::Relief),
            StyleLayer::Contour { .. } => Some(Drawn::Contours),
            _ => None,
        }
    }
}

#[derive(Deserialize, Default, Debug)]
#[serde(rename_all = "kebab-case")]
pub struct Paint {
    pub background_color: Option<Color>,
    pub fill_color: Option<Color>,
    /// <https://maplibre.org/maplibre-style-spec/layers/>#fill-opacity
    pub fill_opacity: Option<Float>,
    pub line_width: Option<Float>,
    /// <https://maplibre.org/maplibre-style-spec/layers/>#line-color
    pub line_color: Option<Color>,
    /// <https://maplibre.org/maplibre-style-spec/layers/>#line-opacity
    pub line_opacity: Option<Float>,
    /// <https://maplibre.org/maplibre-style-spec/layers/>#line-dasharray
    pub line_dasharray: Option<Dasharray>,
    /// <https://maplibre.org/maplibre-style-spec/layers/>#text-color
    pub text_color: Option<Color>,
    /// <https://maplibre.org/maplibre-style-spec/layers/>#text-halo-color
    pub text_halo_color: Option<Color>,
    /// <https://maplibre.org/maplibre-style-spec/layers/>#text-halo-width
    pub text_halo_width: Option<Float>,
    /// How far the halo fades out over, in pixels.
    pub text_halo_blur: Option<Float>,
    /// <https://maplibre.org/maplibre-style-spec/layers/>#raster-opacity
    pub raster_opacity: Option<Float>,
    /// <https://maplibre.org/maplibre-style-spec/layers/>#hillshade-illumination-direction
    pub hillshade_illumination_direction: Option<Float>,
    /// <https://maplibre.org/maplibre-style-spec/layers/>#hillshade-exaggeration
    pub hillshade_exaggeration: Option<Float>,
    /// <https://maplibre.org/maplibre-style-spec/layers/>#hillshade-shadow-color
    pub hillshade_shadow_color: Option<Color>,
    /// <https://maplibre.org/maplibre-style-spec/layers/>#hillshade-highlight-color
    pub hillshade_highlight_color: Option<Color>,
    /// <https://maplibre.org/maplibre-style-spec/layers/>#hillshade-accent-color
    pub hillshade_accent_color: Option<Color>,
}

#[derive(Debug, Error)]
enum StyleError {
    #[error(transparent)]
    Expression(#[from] crate::expression::Error),
    #[error("invalid type")]
    InvalidType,
    #[error(transparent)]
    Parsing(#[from] color::ParseError),
}

#[derive(Deserialize, Debug, Clone)]
pub struct Color(pub Value);

impl From<&str> for Color {
    fn from(css: &str) -> Self {
        Self(Value::String(css.to_owned()))
    }
}

impl Color {
    pub fn evaluate(&self, context: &Context) -> Color32 {
        match self.try_evaluate(context) {
            Ok(color) => color,
            Err(err) => {
                warn!("{err}");
                Color32::MAGENTA
            }
        }
    }

    fn try_evaluate(&self, context: &Context) -> Result<Color32, StyleError> {
        match context.evaluate(&self.0)? {
            Value::String(color) => {
                let color: color::AlphaColor<color::Srgb> = color.parse()?;
                let Rgba8 { r, g, b, a } = color.to_rgba8();
                Ok(Color32::from_rgba_unmultiplied(r, g, b, a))
            }
            _ => Err(StyleError::InvalidType),
        }
    }
}

#[derive(Deserialize, Debug)]
pub struct Float(pub Value);

impl Float {
    pub fn evaluate(&self, context: &Context) -> f32 {
        match self.try_evaluate(context) {
            Ok(value) => value,
            Err(err) => {
                warn!("{err}");
                0.5
            }
        }
    }

    fn try_evaluate(&self, context: &Context) -> Result<f32, StyleError> {
        match context.evaluate(&self.0)? {
            Value::Number(num) => Ok(num.as_f64().ok_or(StyleError::InvalidType)? as f32),
            _ => Err(StyleError::InvalidType),
        }
    }
}

/// A dash/gap pattern for lines. Values are in units of the line's width, per the
/// MapLibre spec, e.g. `[2, 1]` draws a dash twice as long as the gap.
#[derive(Deserialize, Debug)]
pub struct Dasharray(pub Value);

impl Dasharray {
    pub fn evaluate(&self, context: &Context) -> Option<Vec<f32>> {
        match self.try_evaluate(context) {
            Ok(pattern) => Some(pattern),
            Err(err) => {
                warn!("{err}");
                None
            }
        }
    }

    fn try_evaluate(&self, context: &Context) -> Result<Vec<f32>, StyleError> {
        // A plain array of numbers, e.g. `[2, 1]`, is not a valid expression on its own
        // (expressions are arrays starting with an operator string), so it must be
        // recognized before falling back to `Context::evaluate`.
        let value = match &self.0 {
            Value::Array(values) if values.first().is_some_and(Value::is_number) => self.0.clone(),
            other => context.evaluate(other)?,
        };

        match value {
            Value::Array(values) => values
                .iter()
                .map(|v| v.as_f64().map(|f| f as f32).ok_or(StyleError::InvalidType))
                .collect(),
            _ => Err(StyleError::InvalidType),
        }
    }
}

/// Build an `["interpolate", ["linear"], ["zoom"], ...]` expression from its stops.
pub fn linear_zoom_interpolation(stops: &[(f64, f64)]) -> Float {
    zoom_interpolation(json!(["linear"]), stops)
}

/// Build an `["interpolate", ["exponential", base], ["zoom"], ...]` expression from its stops.
pub fn exponential_zoom_interpolation(base: f64, stops: &[(f64, f64)]) -> Float {
    zoom_interpolation(json!(["exponential", base]), stops)
}

fn zoom_interpolation(interpolation_type: Value, stops: &[(f64, f64)]) -> Float {
    let mut expression = vec![json!("interpolate"), interpolation_type, json!(["zoom"])];

    for &(zoom, value) in stops {
        expression.push(json!(zoom));
        expression.push(json!(value));
    }

    Float(json!(expression))
}

#[derive(Deserialize, Debug)]
pub struct Filter(pub Value);

impl Filter {
    /// Match this filter against feature properties.
    pub fn matches(&self, context: &Context) -> bool {
        match context.evaluate(&self.0) {
            Ok(Value::Bool(b)) => b,
            other => {
                warn!("Expected filter to evaluate to boolean, got: {other:?}");
                false
            }
        }
    }
}

/// A shape of an icon, painted as `fill` and `line` layers paint the map. Points are in points
/// from where the icon stands, with y pointing down.
#[derive(Deserialize, Debug)]
pub struct IconShape {
    #[serde(flatten)]
    pub geometry: IconGeometry,

    #[serde(flatten)]
    pub paint: Paint,
}

/// Points of an icon's shape, and whether they are filled or drawn as a line.
#[derive(Deserialize, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum IconGeometry {
    /// Corners of a polygon, filled as by a `fill` layer.
    Fill(Vec<[f32; 2]>),

    /// A line through the points, drawn as by a `line` layer.
    Line(Vec<[f32; 2]>),
}

impl IconShape {
    /// A polygon filled with one color.
    pub fn fill(corners: Vec<[f32; 2]>, color: impl Into<Color>) -> Self {
        Self {
            geometry: IconGeometry::Fill(corners),
            paint: Paint {
                fill_color: Some(color.into()),
                ..Default::default()
            },
        }
    }

    /// A line `width` points wide.
    pub fn line(points: Vec<[f32; 2]>, color: impl Into<Color>, width: f32) -> Self {
        Self {
            geometry: IconGeometry::Line(points),
            paint: Paint {
                line_color: Some(color.into()),
                line_width: Some(Float(Value::from(width))),
                ..Default::default()
            },
        }
    }
}

#[derive(Deserialize, Debug, Default)]
#[serde(rename_all = "kebab-case")]
pub struct Layout {
    /// Name of the style's icon to draw on points, and along lines, turned to point along them.
    pub icon_image: Option<Value>,
    pub text_field: Option<Value>,
    pub text_size: Option<Float>,
    pub text_padding: Option<Float>,
    pub text_anchor: Option<Value>,
    pub text_offset: Option<Value>,
    /// Names of the style's fonts to draw the text in, the first one first.
    pub text_font: Option<Value>,
    /// Lower is placed first, among the symbols of the layer.
    pub symbol_sort_key: Option<Float>,
    /// Distance between icons along a line, in pixels.
    pub symbol_spacing: Option<Float>,
}

impl Layout {
    pub fn text(&self, context: &Context) -> Option<String> {
        evaluate_string(self.text_field.as_ref()?, context)
    }

    /// Names in `text-font`, if it is a list of them.
    fn font_names(&self) -> Option<impl Iterator<Item = &str>> {
        let names = self.text_font.as_ref()?.as_array()?;
        // Anything else is an expression, which is not supported.
        if !names.iter().all(Value::is_string) {
            warn!("Expected text font to be a list of names, got: {names:?}");
            return None;
        }
        Some(names.iter().filter_map(Value::as_str))
    }

    pub fn icon_image(&self, context: &Context) -> Option<String> {
        evaluate_string(self.icon_image.as_ref()?, context)
    }

    pub fn symbol_sort_key(&self, context: &Context) -> f32 {
        self.symbol_sort_key
            .as_ref()
            .map_or(0.0, |key| key.evaluate(context))
    }

    pub fn anchor(&self, context: &Context) -> crate::symbol::Anchor {
        let Some(anchor) = &self.text_anchor else {
            return Default::default();
        };

        match context.evaluate(anchor) {
            Ok(Value::String(name)) => {
                crate::symbol::Anchor::from_name(&name).unwrap_or_else(|| {
                    warn!("Unknown text anchor '{name}'.");
                    Default::default()
                })
            }
            other => {
                warn!("Expected text anchor to evaluate to a string, got: {other:?}");
                Default::default()
            }
        }
    }

    /// In the label's font size.
    pub fn offset(&self, context: &Context) -> egui::Vec2 {
        let Some(offset) = &self.text_offset else {
            return egui::Vec2::ZERO;
        };

        // A plain pair of numbers is not an expression, so it has to be told apart first.
        let offset = match offset {
            Value::Array(values) if values.first().is_some_and(Value::is_number) => {
                Ok(offset.clone())
            }
            expression => context.evaluate(expression),
        };

        match offset
            .as_ref()
            .ok()
            .and_then(Value::as_array)
            .map(Vec::as_slice)
        {
            Some([x, y]) if x.is_number() && y.is_number() => egui::vec2(
                x.as_f64().unwrap_or_default() as f32,
                y.as_f64().unwrap_or_default() as f32,
            ),
            _ => {
                warn!("Expected text offset to evaluate to two numbers, got: {offset:?}");
                egui::Vec2::ZERO
            }
        }
    }
}

fn evaluate_string(value: &Value, context: &Context) -> Option<String> {
    match context.evaluate(value) {
        Ok(Value::String(s)) => Some(s),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_style_draws_in_the_default_fonts_unless_told_otherwise() {
        let default: Vec<Font> = DEFAULT_FONTS.iter().cloned().collect();
        let parsed: Style = serde_json::from_value(json!({ "layers": [] })).unwrap();
        assert_eq!(parsed.fonts, default);
        assert_eq!(Style::default().fonts, default);
    }

    #[test]
    fn a_layer_draws_in_the_fonts_it_names_or_else_in_all_of_the_styles() {
        let font = |name| Font::new(name, epaint_default_fonts::HACK_REGULAR).unwrap();
        let style = Style {
            fonts: vec![font("Hack"), font("Wide Hack")],
            ..Default::default()
        };
        let all = ["Hack", "Wide Hack"].as_slice();
        let cases = [
            (None, all),
            (Some(json!(["Wide Hack"])), &["Wide Hack"]),
            // Names the style has no font of are skipped.
            (Some(json!(["Noto Sans", "Hack"])), &["Hack"]),
            (Some(json!(["Noto Sans"])), all),
            // Expressions are not supported.
            (Some(json!(["literal", ["Hack"]])), all),
        ];

        for (text_font, expected) in cases {
            let layout = Layout {
                text_font: text_font.clone(),
                ..Default::default()
            };
            let fonts = style.fonts_of(&layout);
            let names: Vec<&str> = fonts.iter().map(Font::name).collect();
            assert_eq!(names, expected, "{text_font:?}");
        }
    }

    #[test]
    fn test_style_parsing() {
        Style::protomaps_dark();
        Style::protomaps_light();
    }

    /// `Color32` is premultiplied, which is what everything drawing with it counts on.
    #[test]
    fn translucent_color_is_premultiplied() {
        let context = Context::new("None".to_string(), Default::default(), 0);
        let white = Color(json!("rgba(255, 255, 255, 0.5)")).evaluate(&context);

        assert_eq!(white, Color32::from_rgba_unmultiplied(255, 255, 255, 128));
        assert!(white.r() <= white.a());
    }

    #[test]
    fn opaque_color_is_as_written() {
        let context = Context::new("None".to_string(), Default::default(), 0);
        let color = Color(json!("#4a7fb5")).evaluate(&context);

        assert_eq!(color, Color32::from_rgb(0x4a, 0x7f, 0xb5));
    }
}

#[cfg(test)]
mod source_layer_tests {
    use super::*;

    /// A plain name is what every MapLibre style writes, and must keep working.
    #[test]
    fn one_name_matches_only_itself() {
        let one: SourceLayer = "roads".into();
        assert!(one.matches("roads"));
        assert!(!one.matches("transportation"));
        assert!(!one.is_all());
    }

    #[test]
    fn a_list_matches_any_of_its_names() {
        let many: SourceLayer = ["landcover", "landuse", "park"].into();
        assert!(many.matches("landcover"));
        assert!(many.matches("park"));
        assert!(!many.matches("roads"));
        assert!(!many.is_all());
    }

    /// Emptiness has meant "every layer of the tile" since before this type existed.
    #[test]
    fn emptiness_matches_everything() {
        for empty in [SourceLayer::from(""), SourceLayer::Many(Vec::new())] {
            assert!(empty.matches("anything"));
            assert!(empty.is_all());
        }
    }

    #[test]
    fn both_forms_deserialize() {
        let one: SourceLayer = serde_json::from_str(r#""roads""#).unwrap();
        assert!(one.matches("roads"));

        let many: SourceLayer = serde_json::from_str(r#"["roads", "transportation"]"#).unwrap();
        assert!(many.matches("transportation"));
    }
}
