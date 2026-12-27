#![doc = include_str!("../README.md")]
#![deny(clippy::unwrap_used, rustdoc::broken_intra_doc_links)]

mod canvas;
mod center;
mod io;
mod jobs;
mod layer;
mod map;
mod memory;
mod options;
mod plugin;
#[cfg(feature = "vector")]
mod style;
#[cfg(feature = "vector")]
mod symbol;
#[cfg(feature = "vector")]
mod text;

#[cfg(not(feature = "vector"))]
mod style {
    /// Dummy style, used when `vector` feature is not enabled.
    #[derive(Default)]
    pub struct Style;

    impl Style {
        /// It has no layers.
        pub(crate) fn layer_sources(
            &self,
        ) -> impl ExactSizeIterator<Item = (Option<&str>, Option<crate::styled_sources::Drawn>)>
        {
            std::iter::empty()
        }
    }
}

mod egui_backend;
#[cfg(feature = "vector")]
mod elevation;

#[cfg(feature = "vector")]
mod expression;
mod position;
mod projection;
#[cfg(feature = "vector")]
mod query;
#[cfg(feature = "vector")]
mod render;
pub mod sources;
mod styled_sources;
mod tiles;
#[cfg(feature = "vector")]
mod untiled;
mod z_order;
mod zoom;

pub use canvas::Canvas;
#[cfg(feature = "vector")]
pub use canvas::Drawables;
#[cfg(feature = "vector")]
pub use egui_backend::wgpu::install_renderer;
#[cfg(feature = "vector")]
pub use elevation::Elevation;
#[cfg(feature = "vector")]
pub use expression::Context;
pub use geo_types;
pub use io::tiles_io::Stats;
pub use io::{HeaderValue, MaxParallelDownloads, http::HttpOptions};
pub use layer::Layer;
pub use map::Map;
pub use memory::MapMemory;
pub use options::Options;
pub use plugin::Plugin;
pub use position::{Pixels, Position, lat_lon, lon_lat};
pub use projection::{MercatorProjection, Projection, Projector};
#[cfg(feature = "vector")]
pub use render::drawable::{Drawable, GlyphRun, Line, Mesh, Vertex};
#[cfg(feature = "vector")]
pub use render::{
    fill::render as render_fill, fill::tessellate_polygon, line::render as render_line,
    symbol::render as render_symbol,
};
pub use style::Style;
#[cfg(feature = "vector")]
pub use style::waymark::{Detail, Palette, Waymark};
#[cfg(feature = "vector")]
pub use style::{
    Color, Dasharray, Filter, Float, IconGeometry, IconShape, Layout, Paint, SourceLayer,
    StyleLayer, Value, exponential_zoom_interpolation, json, linear_zoom_interpolation,
};
#[cfg(feature = "vector")]
pub use styled_sources::FoundFeature;
pub use styled_sources::StyledSources;
#[cfg(feature = "vector")]
pub use symbol::{Anchor, Placed, Placement, Symbol, Text, place_symbols};
#[cfg(feature = "vector")]
pub use text::{Font, Fonts, Glyph, InvalidFont};
pub use tiles::http::{HttpSource, HttpTiles};
#[cfg(feature = "pmtiles")]
pub use tiles::pmtiles::{PmTiles, PmTilesSource};
#[cfg(feature = "vector")]
pub use tiles::source::{DemEncoding, Feature, FeatureLayer, MemorySource, Source};
pub use tiles::source::{SourceData, TileData, TiledSource};
pub use tiles::{Tile, TileId, TilePiece, Tiles};
pub use z_order::ZOrder;
pub use zoom::InvalidZoom;

#[cfg(test)]
mod tests {
    use super::*;

    /// Apps keep these in state that is shared between threads.
    #[test]
    fn layers_are_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}

        assert_send_sync::<HttpTiles>();
        assert_send_sync::<StyledSources>();
        #[cfg(feature = "pmtiles")]
        assert_send_sync::<PmTiles>();
    }
}
