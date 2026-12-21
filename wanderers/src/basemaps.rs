//! Maps the places can be drawn on top of.

use std::path::{Path, PathBuf};

use walkers::sources::Attribution;
use walkers::{
    DemEncoding, Detail, Float, HttpOptions, HttpSource, Paint, Palette, PmTilesSource, Style,
    StyleLayer, StyledSources, Waymark, json, sources,
};
use walkers_extras::pmtiles_files;

use crate::overlay::Overlay;

/// What OpenFreeMap's tiles are called in the styles drawing them.
const OPENMAPTILES: &str = "openmaptiles";

/// What Protomaps' tiles are called in the styles drawing them.
const PROTOMAPS: &str = "protomaps";

type Build = Box<dyn Fn(&egui::Context, &Overlay) -> StyledSources>;

/// How light a basemap is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Light,
    Dark,
}

/// Basemaps to choose from, each a style drawn from its sources, with the places over it. Each is
/// built when first needed, and kept from then on.
pub struct Basemaps {
    egui_ctx: egui::Context,
    overlay: Overlay,
    available: Vec<Basemap>,
    selected: usize,
}

struct Basemap {
    name: String,
    tone: Tone,
    build: Build,

    /// `None` until first needed.
    built: Option<StyledSources>,
}

impl Basemaps {
    fn new(egui_ctx: egui::Context, overlay: Overlay) -> Self {
        Self {
            egui_ctx,
            overlay,
            available: Vec::new(),
            selected: 0,
        }
    }

    /// The first one added is selected.
    fn add(
        &mut self,
        name: impl Into<String>,
        tone: Tone,
        build: impl Fn(&egui::Context, &Overlay) -> StyledSources + 'static,
    ) {
        self.available.push(Basemap {
            name: name.into(),
            tone,
            build: Box::new(build),
            built: None,
        });
    }

    pub fn len(&self) -> usize {
        self.available.len()
    }

    /// Of the one at `index`. Empty if there is none.
    pub fn name(&self, index: usize) -> &str {
        self.available
            .get(index)
            .map_or("", |basemap| &basemap.name)
    }

    /// Index of the selected one.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Of the selected one.
    pub fn tone(&self) -> Tone {
        self.available
            .get(self.selected)
            .map_or(Tone::Dark, |basemap| basemap.tone)
    }

    pub fn select(&mut self, index: usize) {
        if index < self.available.len() {
            self.selected = index;
        }
    }

    /// The one at `index`, built if it was not yet.
    pub fn get_mut(&mut self, index: usize) -> Option<&mut StyledSources> {
        let basemap = self.available.get_mut(index)?;
        Some(
            basemap.built.get_or_insert_with(|| {
                (basemap.build)(&self.egui_ctx, &self.overlay.on(basemap.tone))
            }),
        )
    }

    pub fn selected_mut(&mut self) -> Option<&mut StyledSources> {
        self.get_mut(self.selected)
    }

    /// Of the selected one. Empty until it is first built.
    pub fn attributions(&self) -> Vec<Attribution> {
        self.available
            .get(self.selected)
            .and_then(|basemap| basemap.built.as_ref())
            .map(StyledSources::attributions)
            .unwrap_or_default()
    }
}

/// Tiles are cached between runs, so that the tile server is not hit more than needed.
fn http_options() -> HttpOptions {
    HttpOptions {
        cache: cache_dir(),
        ..Default::default()
    }
}

fn cache_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|home| home.join(".cache")))?;
    Some(base.join("wanderers").join("tiles"))
}

/// Maps the places can be drawn on top of, Walkers' own styles first, and OpenFreeMap in
/// Waymark's soft dark colors with relief selected. PMTiles only show up when there is a file for
/// them, and Mapbox only when an access token was given at compile time.
pub fn basemaps(egui_ctx: egui::Context, overlay: Overlay) -> Basemaps {
    let mut basemaps = Basemaps::new(egui_ctx, overlay);

    basemaps.add(
        "OpenFreeMap with relief (dark)",
        Tone::Dark,
        |ctx, overlay| relief(Palette::soft_dark(), ctx, overlay),
    );
    basemaps.add(
        "OpenFreeMap with relief (light)",
        Tone::Light,
        |ctx, overlay| relief(Palette::soft_light(), ctx, overlay),
    );
    basemaps.add("OpenFreeMap (dark)", Tone::Dark, |ctx, overlay| {
        let style = Waymark::new(Palette::soft_dark())
            .detail(Detail::quiet())
            .build();
        http(OPENMAPTILES, sources::OpenFreeMap, style, ctx, overlay)
    });
    basemaps.add("OpenFreeMap (light)", Tone::Light, |ctx, overlay| {
        let style = Waymark::new(Palette::soft_light())
            .detail(Detail::quiet())
            .build();
        http(OPENMAPTILES, sources::OpenFreeMap, style, ctx, overlay)
    });
    basemaps.add(
        "OpenFreeMap over Geoportal",
        Tone::Dark,
        openfreemap_over_geoportal,
    );

    // See `just openfreemap-dolnoslaskie` and `just protomaps-dolnoslaskie` in `walkers` for
    // ways of getting a file. A file follows one schema, so only some of these draw anything:
    // Waymark and OpenFreeMap's style draw OpenMapTiles, and Protomaps' styles draw Protomaps.
    let files = pmtiles_files(Path::new("."));

    add_pmtiles_basemaps(
        &mut basemaps,
        &files,
        &[
            ("dark", OPENMAPTILES, Tone::Dark, || {
                Waymark::new(Palette::soft_dark())
                    .detail(Detail::quiet())
                    .build()
            }),
            ("light", OPENMAPTILES, Tone::Light, || {
                Waymark::new(Palette::soft_light())
                    .detail(Detail::quiet())
                    .build()
            }),
        ],
    );

    basemaps.add("OpenFreeMap (bright)", Tone::Light, |ctx, overlay| {
        let style = Style::openfreemap_bright();
        http(OPENMAPTILES, sources::OpenFreeMap, style, ctx, overlay)
    });
    basemaps.add("OpenStreetMap", Tone::Light, |ctx, overlay| {
        raster(sources::OpenStreetMap, ctx, overlay)
    });
    basemaps.add(
        "OpenStreetMap with Geoportal",
        Tone::Light,
        openstreetmap_with_geoportal,
    );
    basemaps.add("OpenTopoMap", Tone::Light, |ctx, overlay| {
        raster(
            sources::OpenTopoMap(sources::OpenTopoServer::A),
            ctx,
            overlay,
        )
    });
    basemaps.add("Geoportal", Tone::Dark, |ctx, overlay| {
        raster(sources::Geoportal, ctx, overlay)
    });

    add_mapbox_basemaps(&mut basemaps);

    add_pmtiles_basemaps(
        &mut basemaps,
        &files,
        &[
            (
                "bright",
                OPENMAPTILES,
                Tone::Light,
                Style::openfreemap_bright,
            ),
            (
                "Protomaps dark",
                PROTOMAPS,
                Tone::Dark,
                Style::protomaps_dark,
            ),
            (
                "Protomaps dark vis",
                PROTOMAPS,
                Tone::Dark,
                Style::protomaps_dark_vis,
            ),
            (
                "Protomaps light",
                PROTOMAPS,
                Tone::Light,
                Style::protomaps_light,
            ),
        ],
    );

    for path in files {
        let name = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        basemaps.add(
            format!("{name} with Geoportal (Protomaps dark)"),
            Tone::Dark,
            move |ctx, overlay| pmtiles_with_geoportal(&path, ctx, overlay),
        );
    }

    basemaps
}

/// A style's name, what it calls the tiles it draws, how light it is, and how to build it.
type NamedStyle<'a> = (&'a str, &'static str, Tone, fn() -> Style);

/// Each of `files` in each of `styles`, named after the file and the style.
fn add_pmtiles_basemaps(basemaps: &mut Basemaps, files: &[PathBuf], styles: &[NamedStyle]) {
    for path in files {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();

        for &(shade, source, tone, style) in styles {
            let path = path.to_owned();
            basemaps.add(format!("{name} ({shade})"), tone, move |ctx, overlay| {
                pmtiles(&path, source, style(), ctx, overlay)
            });
        }
    }
}

/// A tile server's tiles drawn with `style`, which calls them `name`.
fn http(
    name: &str,
    source: impl sources::TileUrls + Send + Sync + 'static,
    style: Style,
    egui_ctx: &egui::Context,
    overlay: &Overlay,
) -> StyledSources {
    overlay
        .over(style, egui_ctx)
        .with_tiled_source(name, fetched(source, egui_ctx))
}

/// A tile server's raster tiles, as they are.
fn raster(
    source: impl sources::TileUrls + Send + Sync + 'static,
    egui_ctx: &egui::Context,
    overlay: &Overlay,
) -> StyledSources {
    let style = Style {
        layers: vec![raster_layer("tiles", 1.0)],
        ..Default::default()
    };
    http("tiles", source, style, egui_ctx, overlay)
}

/// Tiles of a tile server, fetched with [`http_options`].
fn fetched(
    source: impl sources::TileUrls + Send + Sync + 'static,
    egui_ctx: &egui::Context,
) -> HttpSource {
    HttpSource::new(source, http_options(), egui_ctx.to_owned())
}

/// A PMTiles file drawn with `style`, which calls its tiles `name`.
fn pmtiles(
    path: &Path,
    name: &str,
    style: Style,
    egui_ctx: &egui::Context,
    overlay: &Overlay,
) -> StyledSources {
    let source = PmTilesSource::new(path, egui_ctx.to_owned());
    overlay
        .over(style, egui_ctx)
        .with_tiled_source(name, source)
}

/// Draws the raster tiles of `source`, `opacity` of them showing.
fn raster_layer(source: &str, opacity: f32) -> StyleLayer {
    StyleLayer::Raster {
        source: Some(source.to_owned()),
        paint: Paint {
            raster_opacity: Some(Float(json!(opacity))),
            ..Default::default()
        },
    }
}

/// OpenStreetMap, with Geoportal's aerial photos faintly over it.
fn openstreetmap_with_geoportal(egui_ctx: &egui::Context, overlay: &Overlay) -> StyledSources {
    let style = Style {
        layers: vec![raster_layer("osm", 1.0), raster_layer("geoportal", 0.25)],
        ..Default::default()
    };

    overlay
        .over(style, egui_ctx)
        .with_tiled_source("osm", fetched(sources::OpenStreetMap, egui_ctx))
        .with_tiled_source("geoportal", fetched(sources::Geoportal, egui_ctx))
}

/// Geoportal's aerial photos, with OpenFreeMap's roads, buildings and labels over them.
fn openfreemap_over_geoportal(egui_ctx: &egui::Context, overlay: &Overlay) -> StyledSources {
    let mut style = Waymark::new(Palette::light()).build();
    style
        .layers
        .insert(ground(&style), raster_layer("geoportal", 1.0));

    overlay
        .over(style, egui_ctx)
        .with_tiled_source(OPENMAPTILES, fetched(sources::OpenFreeMap, egui_ctx))
        .with_tiled_source("geoportal", fetched(sources::Geoportal, egui_ctx))
}

/// Where layers go to be over land and water, but under everything else.
fn ground(style: &Style) -> usize {
    style
        .layers
        .iter()
        .rposition(|layer| {
            matches!(layer, StyleLayer::Fill { source_layer, .. }
                if source_layer.matches("landuse") || source_layer.matches("water"))
        })
        .map_or(0, |index| index + 1)
}

/// OpenFreeMap in the colors of `palette`, quiet from afar, with Mapterhorn's elevation shaded
/// into relief and traced into contour lines.
fn relief(palette: Palette, egui_ctx: &egui::Context, overlay: &Overlay) -> StyledSources {
    let style = Waymark::new(palette)
        .detail(Detail::quiet())
        .hillshade("terrain")
        .contours("terrain")
        .build();

    overlay
        .over(style, egui_ctx)
        .with_tiled_source(OPENMAPTILES, fetched(sources::OpenFreeMap, egui_ctx))
        .with_tiled_source(
            "terrain",
            fetched(sources::Mapterhorn, egui_ctx).with_elevation(DemEncoding::Terrarium),
        )
}

/// A Protomaps file, with Geoportal's aerial photos faintly over it.
fn pmtiles_with_geoportal(
    path: &Path,
    egui_ctx: &egui::Context,
    overlay: &Overlay,
) -> StyledSources {
    let mut style = Style::protomaps_dark();
    style.layers.push(raster_layer("geoportal", 0.25));

    overlay
        .over(style, egui_ctx)
        .with_tiled_source(PROTOMAPS, PmTilesSource::new(path, egui_ctx.to_owned()))
        .with_tiled_source("geoportal", fetched(sources::Geoportal, egui_ctx))
}

/// Mapbox' streets and satellite photos, if an access token was given at compile time.
fn add_mapbox_basemaps(basemaps: &mut Basemaps) {
    let Some(token) = std::option_env!("MAPBOX_ACCESS_TOKEN") else {
        return;
    };

    let styles = [
        (
            "Mapbox streets",
            sources::MapboxStyle::Streets,
            false,
            Tone::Light,
        ),
        (
            "Mapbox satellite",
            sources::MapboxStyle::Satellite,
            true,
            Tone::Dark,
        ),
    ];

    for (name, style, high_resolution, tone) in styles {
        basemaps.add(name, tone, move |ctx, overlay| {
            let source = sources::Mapbox {
                style,
                access_token: token.to_owned(),
                high_resolution,
            };
            raster(source, ctx, overlay)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Vector maps come in both shades, and each is its own entry in the picker.
    #[test]
    fn every_shade_of_a_vector_basemap_is_offered_separately() {
        let basemaps = basemaps(egui::Context::default(), Overlay::default());
        let names: Vec<_> = (0..basemaps.len())
            .map(|index| basemaps.name(index))
            .collect();

        assert!(names.contains(&"OpenFreeMap (light)"));
        assert!(names.contains(&"OpenFreeMap (dark)"));

        // Raster ones have nothing to shade, so they stay single.
        assert_eq!(
            names
                .iter()
                .filter(|name| **name == "OpenStreetMap")
                .count(),
            1
        );
    }

    #[test]
    fn dark_relief_is_selected_at_first() {
        let basemaps = basemaps(egui::Context::default(), Overlay::default());
        assert_eq!(
            basemaps.name(basemaps.selected()),
            "OpenFreeMap with relief (dark)"
        );
    }

    /// Two entries which look the same in the picker would be indistinguishable to click.
    #[test]
    fn basemap_names_are_unique() {
        let basemaps = basemaps(egui::Context::default(), Overlay::default());
        let names: Vec<_> = (0..basemaps.len())
            .map(|index| basemaps.name(index))
            .collect();
        let unique: std::collections::HashSet<_> = names.iter().collect();

        assert_eq!(names.len(), unique.len(), "duplicate names in {names:?}");
    }
}
