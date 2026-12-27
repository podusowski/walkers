# Changelog

All notable changes to the `walkers` crate will be documented in this file. `walkers_extras` is a
playground and can change or break at any time without an entry here.

## Unreleased

* New `StyledSources::features_at`, which gives the features the style draws at a position,
  topmost first.
* New `Palette::soft_light()` and `Palette::soft_dark()`, faded versions of `Palette::light()` and
  `Palette::dark()`, so that what is drawn over the map stands out.
* `Waymark` no longer draws country borders at sea.
* New `Detail`, from which zoom level a `Waymark` draws what crowds the map from afar: region
  names, local rather than English names, full-width borders, neighbourhoods, peaks and their
  heights, stations, motorway exits, paths and tram lines. `Detail::full()` is the default and
  draws as before. `Detail::quiet()` leaves more out. Set with `Waymark::detail`.
* The mouse wheel over something beside the map, such as a side panel, no longer zooms or pans
  the map.
* Labels are drawn by Walkers, with smooth halos of any width.
* New `Style::fonts`, egui's default fonts unless set. A layer picks them by name with
  `text-font`.
* `text-halo-blur` is read from the style.
* Breaking: labels no longer use the fonts set with `egui::Context::set_fonts`. Add them to
  `Style::fonts` instead.
* Breaking: `place_symbols` no longer takes an `egui::Context`. `Placed::text` is a `GlyphRun`,
  and `render_symbol` takes `Fonts`. A `Style` struct literal needs `fonts` or
  `..Default::default()`.

## 0.68.0

* `egui` updated to 0.38.

## 0.67.0

* New `contour` style layer, which traces elevation into contour lines, labelled where it has a
  `text-field`. Each line has `ele` and `level` (1 for major lines) to style it by. A tile is not
  traced more than 5 zoom levels past its own, as where a much shallower one stands in for those
  a source is missing.
* New `Elevation`, which reads the elevation at a position from a source made `with_elevation`,
  falling back to lower zoom levels where the source has no tile.
* New `DemEncoding::decode`, which unpacks a pixel into meters.
* New `TileId::at`, the tile a position is on at a zoom level, and where on it.
* New `Waymark`, which builds Walkers' style for OpenMapTiles in the colors of a `Palette`, such
  as `Palette::light()` or `Palette::dark()`, optionally with relief and contour lines from a
  source of elevation.
* `Waymark` draws unpaved roads dashed.
* New `Style::icons`, which a symbol layer puts on points by its `icon-image`. An icon is a list
  of `IconShape`s, polygons and lines painted as `fill` and `line` layers paint them, with the
  same paint properties. A `Style` written as a struct literal now needs `icons`, or
  `..Default::default()`.
* `Waymark` draws peaks, stations, tram and bus stops, and motorway exits with icons, so they no
  longer depend on which fonts the app has.
* `Waymark` places the names of settlements and countries before peaks, stations and stops.
* `symbol` layers support `symbol-sort-key`, which orders the symbols of a layer across all
  tiles. `Waymark` places higher peaks first.
* `Waymark` draws railways so that they show from afar: as wide as motorways up to zoom 12, with
  their edges standing out from the background, and their ties farther apart below zoom 14.
* Expressions support `step`.
* `Color` can be made from a CSS color string, such as `"#ff0000".into()`.
* `Style::openmaptiles_basemap_light` and `Style::openmaptiles_basemap_dark` are deprecated in favor
  of `Waymark::new(Palette::light()).build()` and `Waymark::new(Palette::dark()).build()`.
* Elevation needs the `vector` feature, as only style layers draw it: `SourceData::Elevation`,
  `DemEncoding`, `with_elevation` and `Mapterhorn` are not there without it.
* With `zoom_with_ctrl(false)`, the mouse wheel zooms as fast as it does with <kbd>ctrl</kbd>,
  no matter the frame rate. It used to zoom many times slower on fast displays.
* `line` layers draw the outlines of polygons, around the outside and every hole. They used to
  skip polygons.
* New `Source`, for data which does not come in tiles, added to a `StyledSources` with
  `with_source`. Its features are styled every frame, between the layers of the other sources,
  and their labels are placed together with theirs.
* New `MemorySource`, an app's own `Feature`s in longitude and latitude, grouped in
  `FeatureLayer`s, and drawn anew whenever they are replaced. Clones share them.
* `Waymark` draws a halo around peaks, as around their names, so that they stand out from relief
  and contour lines.
* `symbol` layers put their icon along lines too, every `symbol-spacing` pixels, 250 unless the
  layer says, each turned the way the line goes there. A `Layout` written as a struct literal
  now needs `symbol_spacing`, or `..Default::default()`.
* `TiledSource` and `Source` are `Send + Sync`, so that `HttpTiles`, `PmTiles` and
  `StyledSources` are again, as they were before 0.66.0.

## 0.66.0

* Tiles a server does not have, answering with an error, are drawn from a lower zoom level.
* Fix GPU memory growing until wgpu ran out of it, with layers which make new drawables every
  frame, such as `GeoJsonLayer` and `KmlLayer`.
* New `StyledSources`, which draws one `Style` from several named sources, such as the new
  `HttpSource` and `PmTilesSource`.
* Style layers have an optional `source`.
* `TileSource` is renamed to `TileUrls`. The old name still works.
* Raster style layers support `raster-opacity`.
* Raster tiles are drawn only by a `raster` style layer. `Style::default()` has one, so raster tile
  servers work as before, but a style without one no longer draws them.
* New `hillshade` style layer, which shades elevation into relief. It draws from an `HttpSource` or
  `PmTilesSource` made `with_elevation`.
* New `Mapterhorn` source, with elevation of the whole world.
* Raster tiles can be WebP.
* PMTiles files are read up to the max zoom their header gives, instead of always zoom 15.
* Walkers' own basemap styles support only the OpenMapTiles schema, such as OpenFreeMap's.
  `Style::protomaps_basemap_light` and `Style::protomaps_basemap_dark` are removed.
* Fix the map slowing down when zoomed in far past the last zoom level of its source.
* `Projector::clip_rect` is renamed to `Projector::map_rect`. The old name still works.
* `+`, `-`, `*`, `/`, `min` and `max` expressions are supported.
* Fix tunnels in Walkers' own basemap styles, whose dashed casing was hidden under the road.
* Zoomed in past the last zoom level of a source, styles keep following the map's zoom, so that,
  for example, roads keep growing wider.
* Fix the map slowing down with many labels, such as zoomed out over a dense area. Placing them
  took a time growing with the square of their number.
* Fix a panic on a label with no finite position or angle, such as an empty one on a line of no
  length.
* Labels of points support `text-anchor` and `text-offset`, and `Text` has an `anchor` and an
  `offset`. `Layout` has fields for them, so one built without `..Default::default()` has to
  name them.
* Lines of a label are centred on each other.
* Walkers' own basemap styles draw paths and tracks dashed, cycleways, trams, service roads and
  ramps each in their own way, and mark peaks, motorway exits, stations, and tram and bus stops
  with a symbol. Peaks show their height.
* Fix railway stations missing from Walkers' own basemap styles, and ramps drawn twice.

## 0.65.0

* New `vector` feature for drawing styled vector geometry, without MVT decoding. `mvt` enables it.
* `mercator` module is no longer public. Use `MercatorProjection` instead of `mercator::project`.
* Fix a panic when egui's parallel tessellation is enabled (#650).
* New `Layer` trait for what the map draws onto its `Canvas`. `Map::with_layer` takes any `Layer`,
  and `Tiles` are one. Layers are drawn in the order they were added.
* `Map::show`'s closure no longer gets a `Canvas`. Draw onto it from a `Layer` instead.
* Style's `Layer` is renamed to `StyleLayer`.

## 0.64.0

* `concat` and `to-string` expressions are supported.
* Allow opting out of using `aws-lc-rs` as rustls provider
* Map projection is pluggable with `Map::with_projection`. `MercatorProjection` is the default.
* `Map::show`'s closure gets a `Canvas`, which takes drawables and texts for the map to draw.
* New `Projector::zoom`.
* `to_shapes` is removed. Drawables go onto the `Canvas` instead.

## 0.63.0

* `egui` updated to 0.37.

## 0.62.0

* The deprecated `LocalTiles` is removed. Use `PmTiles` with a local `.pmtiles` file.
* New `OpenTopoMap` tile source.
* `KmlLayer` draws `line` and `fill` layers with their paint, instead of hardcoded colors.
* `render_line` and `render_fill` draw what is inside a `GeometryCollection`, so `GeoJsonLayer`
  draws collections too.
* `KmlLayer` is no longer a `Plugin`. Like `GeoJsonLayer`, it is built once and drawn with
  `render(ui, projector, zoom)` each frame.
* `Tiles::stats` reports the tiles being loaded, for any kind of tiles. `HttpTiles::stats` moved
  there, so `Tiles` has to be in scope to call it.
* New `walkers_extras::Basemaps`, which keeps named stacks of tile layers and builds only the
  selected one.

## 0.61.0

* `walkers::Geometry` is replaced by the re-exported `walkers::geo_types`.
* `symbol` layers support `minzoom`.
* Vector tile decoding optimizations.
* Labels of higher style layers take precedence.
* `symbol` layers support `text-padding`.
* `interpolate` supports `exponential`.
* Dashed lines keep their length when zooming, instead of stretching with the tile.
* `HttpOptions::tls` sets the TLS configuration, e.g. to trust a fixed set of roots instead of
  the platform's trust store.
* `PmTiles` renders tiles at 512px by default instead of 1024px.

## 0.60.0

* `egui` is now a dependency with `default-features = false`, so `walkers` no longer
  pulls in the bundled fonts (`epaint_default_fonts`). Applications using `eframe` still
  get them, since `eframe` enables `default_fonts` by default.
* `reqwest` updated to 0.13, which always verifies certificates with
  `rustls-platform-verifier`. On Android that reads the system trust store over JNI, so the
  verifier has to be initialized with the activity before the first tile is fetched.
* Vector tiles are now drawn using wgpu. This means that egui has to be rendered with wgpu, and
  `walkers::install_renderer` needs to be called on startup. Raster tiles work as before.
* `render_line` and `render_symbol` fill a `Vec<Drawable>`, and `tessellate_polygon` returns
  walkers' own `Mesh`.
* `render_fill` is now public.
* `GeoJsonLayer` now renders `fill` layers.
* Vector tiles now honor the transparency of the layer.
* Fix the map being flinged way too far when the frame rate stutters.
* Fix the map drifting when a drag turns into a pinch gesture.

## 0.59.0

* Fix tile sources with tiles smaller than 256px being rendered as if they were 256px.
* `GeoJsonLayer` now renders `symbol` layers, including their text labels.
* Fix `fill` layers not rendering features made of a single polygon.
* `source_layer` is now a `SourceLayer`, which can name several layers of a vector tile instead
  of one. It still takes a plain name, and an empty one still matches all of them.
* `line-width` is now in screen pixels, so lines are thicker than before.
* Labels are placed against the whole map rather than one tile at a time, so they no longer
  repeat or get cut off at tile boundaries. They are also drawn above every layer.
* A street split into many features is named once rather than once per feature.

## 0.58.0

* `egui` updated to 0.36.
* MSRV increased to 1.95.

## 0.57.0

* An empty `source_layer` now matches features from all layers of a vector tile.
* Fix crash when zooming out close to zoom 0 with tile sources serving tiles larger than 256px.
* Support `line-dasharray` in vector tile styles.
* `Layer`, `Dasharray`, `Layout` and `Layout::text_field` are now public.
* `Map` now consumes the scroll it acts upon, so that parent containers don't act on it as well.
* Dependencies updated, including `kml` 0.14 and `rstar` 0.13.
* The unused `getrandom` dependency was removed.

## 0.56.0

* `egui` updated to 0.35.

## 0.55.0

 * Use `pmtiles` internal decompression handling instead of hand-rolled one.
 * Fix scroll zoom overshooting on slow frames when `zoom_with_ctrl` is disabled.

## 0.54.0

 * Experimental support for `geojson` with very limited capabilities.
 * Fix `interpolate` expression when inputs are expressed as integers and stops as floats.

## 0.53.0

* `egui` updated to 0.34.
* MSRV updated to 1.92.
* Fix for line filters used by OpenFreeMap Bright style.

## 0.52.0

* Faster collision detection algorithm for texts in vector tiles.
* `TileId` is now `Serialize` and `Deserialize` when `serde` feature is enabled.
* `KmlLayer` now uses `kml` crate and for now its functionality is highly reduced. Please raise
  issues if you need any specific feature from previous implementation and whether there is an
  interest in the Kml support in general.

## 0.51.0

* `vector_tiles` Cargo feature is now split into `mvt` and `pmtiles`.
* Basic support for vector styling. See `Style` struct for details. You can use it with `Tiles`
  implementations that support vector tiles, e.g. `PmTiles::with_style()`.
* Added `OpenFreeMap` source. Note that OpenFreeMap serves vector tiles and those remain highly
  experimental.
* `LocalTiles` is now deprecated. For local maps, use `PmTiles` with local `.pmtiles` file.

## 0.50.0

* Another round of improvements to experimental vector tile rendering.
* If raster image cannot be decoded, Walkers will try to interpret it as a vector tile. This means
  that raster and mvt are supported in both PmTiles and HTTP tile sources.
* `Texture::from_color_image` is no longer public.
* `Texture` is renamed to `Tile`.
* `TextureWithUv` is renamed to `TilePiece`.

## 0.49.0

* More improvements to experimental vector tile rendering.
* `Map::show` now receives the `egui::Response` just like plugins do.
* KML support in `walkers_extras`. See `kml_viewer` for details.

## 0.48.0

* `rstar` based `GroupedPlaces` implementation, which makes it considerably faster.
* `walkers_extras` is now a separate crate.
* Further work on experimental vector tile rendering.

## 0.47.0

* `egui` updated to 0.33.
* MSRV updated to 1.88.

## 0.46.0

* New `LocalTiles` implementation for loading tiles from a local directory.
* New, highly experimental vector tile rendering using `.pmtiles`. It has very poor performance and
  at this point it should be considered more of a tech demo than a usable feature.
* Removed `Image` plugin.
* Fixed zooming on high refresh rates.

## 0.45.0

* `Map::show()` now passes `&MapMemory` to the closure.

## 0.44.0

* New `Map::show()` function. It takes a closure that can draw custom content on the map. It is
  similar to plugins, but more idiomatic to `egui` which might help to avoid some of the workarounds
  needed in the previous approach.
* `Map::drag_gesture()` is replaced by `Map::drag_pan_buttons()`, which allows configuring which
  mouse buttons can be used for dragging.
* New `MapMemory::animating()` function, which returns whether the map is currently animating.

## 0.43.0

* `egui` updated to 0.32.
* MSRV set to 1.85.

## 0.42.0

* Fixed bug preventing map from entering detached state when `Memory::set_zoom` is called every
  frame.
* New `Map::pull_to_my_position_threshold` function for setting the threshold of the feature
  introduced in 0.40.0. It defaults to `0.0`, meaning that the map will not be pulled at all.

## 0.41.0

* `Plugin::run()` has a new parameter `map_memory`, which allows plugins to access it after it is
  modified by the map.
* `GroupedPlaces` now takes an instance of `Group` (e.g. `LabeledSymbolGroup`), which allows
  groups to be customized.
* `LabeledSymbolGroup` now has the `style` field, which allows changing how the group looks.
* `LabeledSymbol::symbol` is now optional and can have a different types. See `Symbol` enum
  for possible values.
* `LabeledSymbolStyle` has new fields `label_corner_radius` and `symbol_size`.

## 0.40.0

* When map is dragged or zoomed while not being in a detached state, it will get pulled back to
  `my_position`, unless offset reaches a certain threshold.

## 0.39.0

Please note that places plugin family are now being intensively refactored and might change pretty
radically in the next releases.

* `Place` is now renamed to `LabeledSymbol`, which implements a new trait called... `Place`.
* `Style` is now renamed to `LabeledSymbolStyle`.
* `Images` plugin is replaced by `Places`, which simply accepts both `LabeledSymbol` and `Image`.
* New `GroupedPlaces` plugin, which groups multiple instances of `LabeledSymbol` when they are too
  close to each other.
* New `Map::panning` function which can be used to disable panning.

## 0.38.0

* Make slow-down during inertial moves exponential rather than linear.
* `MaxParallelDownloads`, `max_parallel_downloads`'s type is now public, allowing to actually set it.

## 0.37.0

* Support for multiple layers.
* `MapMemory` now implements `serde::Serialize` and `serde::Deserialize` when the `serde` feature is
  enabled.
* New setting `HttpOptions::max_parallel_downloads`.

## 0.36.0

* `screen_to_position` is no longer a public function. Use `Projector::unproject` to obtain
  geographical coordinates from screen coordinates relative to the map viewport.
* New `HttpTiles::stats()` function.
* Fixed download attempts of invalid tiles in certain cases.

## 0.35.0

* Fixed zooming on touchscreens so that it follows the center of the touch points.
* `Projector::unproject` is now symmetric to `Projector::project`. Previously its origin was the
  screen center and often needed adjusting.

## 0.34.0

* `egui` updated to 0.31.0

## 0.33.0

* Do not try to download tiles with invalid coordinates.
* `Position` is now a type alias for `geo_types::Point`. Previous `from_lat_lon` and `from_lon_lat`
  methods are now standalone functions called `lat_lon` and `lon_lat`.

## 0.32.0

* `egui` updated to 0.30.0.

## 0.31.0

* Tile download optimized by no longer queueing older requests.
* Interpolation of higher zoom levels is now improved, trying many different levels instead of just
  one.

## 0.30.0

* Add option for changing the zoom speed
* Add options for double click to zoom in and out
* Add option to zoom without holding ctrl on native and web
* Fixed zoom not following cursor if the map wasn't moved.
* Fixed spurious "Error from IO runtime" at shutdown.

## 0.29.0

* Do not set a user agent in wasm build by default.
* Fixed not taking into account the mouse pointer position when scrolling.

## 0.28.0

* Implement panning with touchpad and/or scroll-wheel.

## 0.27.0

* Fixed crash when zoom is maxed far out.
* Add `Project::scale_pixel_per_meter()` to provide the local meter-to-pixel scale.
* Map can be zoomed in farther than what is supported by the tile provider. The max. zoom level
  for which tile images are available can be configured via `TileSource::max_zoom()`.

## 0.26.0

* `HttpTiles` will now attempt to use already downloaded tiles with a lower zoom level as
  placeholders.
* `Tiles::at()` now returns a new `TextureWithUv` instead of `Texture`. This change is relevant
  only for `Tiles` implementers and provides the ability to use part of the texture as a tile.
* Zoom is now represented as `f64` instead of `f32` which makes it consistent with other types.
* `Plugin::run()` has a new signature. Refer to `demo/src/plugins.rs` for usage.

## 0.25.0

* `egui` updated to 0.29.1.

## 0.24.0

* `egui` updated to 0.28.

## 0.23.0

* New functions in `MapMemory` for getting and setting the zoom level: `zoom` and `set_zoom`.
* In-memory cache is now limited to 256 tiles. Previously it grew indefinitely.
* `TilesManager` trait is now called `Tiles` and `Tiles` struct is now called `HttpTiles`.

## 0.22.0

* `egui` updated to 0.27.

## 0.21.0

* New `HttpOptions::user_agent` field. Note that in case of providers like OSM, it is highly
  advised to set it accordingly to the application's name.
  https://operations.osmfoundation.org/policies/tiles/

## 0.20.0

* Fix weird quirks while dragging by small amounts.
* Plugins: Fixed problem of handle clicks after update to egui 0.26
* Map can be zoomed to decimal zoom levels with gestures or scrolling.

## 0.19.0

* `egui` updated to 0.26.

## 0.18.0

* Tiles are now downloaded in parallel.
* `Plugin::draw()` is now called `Plugin::run()` and no longer has `gesture_handled` argument,
  in preference to `egui::Response::changed()`.
* New `Projector::unproject()` function converts screen coordinates to a geographical position.
* New `Projector::new()` allows `Projector` to be used outside plugins.

## 0.17.0

* `egui` updated to 0.25.

## 0.16.0

* `mod providers` is now called `mod sources`, to resemble `trait TileSource`.
* HTTP cache can be now enabled on native platforms (in WASM, is it handled by the browser).
* `TileManager` trait and demonstration of locally generated tiles.
* Zoom and drag gestures can now be disabled.
* Add `gesture_handled` to `Plugin::draw()` to let plugins know if the gesture was handled by the map.

## 0.15.0

* `egui` updated to 0.24. This change requires Rust 1.72 or greater.

## 0.14.0

* Fixed occasional panic when changing tile providers.
* Fixed grabbing mouse events from outside the widget.
* `Position` can be now converted into `geo_types::Point`.

## 0.13.0

* `Position` is no longer a typedef of `geo_types::Point`. There is also a new, more explicit
  way of constructing it - `from_lat_lon`, and `from_lon_lat`.
* If center position is detached, zooming using mouse wheel will now keep location under pointer
  fixed.
* In `Images` plugin, `scale` and `angle` functions are now part of `Image`.
* Allow structs implementing `Provider` to use larger tile sizes.
* Add optional logos to `Attribution` struct.
* Add `Mapbox` provider.
* `Plugin::draw` now has a `Response` parameter, allowing plugins to be interactive.

## 0.12.0

* `egui` updated to 0.23.

## 0.11.0

* `Zoom` type is no longer public, while `InvalidZoom` becomes public.
* `MapMemory::center_mode` is no longer public,
* New `MapMemory::follow_my_position` function.
* Fix occasional disappearing of the map when dragging rapidly.

## 0.10.1

* Brought back the ability to center the map at exact position (`MapMemory::center_at`) after
  making some types private.

## 0.10.0

* `Images` plugin, for putting images at geographical location.
* `Projector` and `MapMemory` are now `Clone`.
* `MapMemory::zoom` is no longer `pub`. Use `MapMemory::zoom_in/out` instead.
* `MapMemory::center_mode::detached()` is no longer `pub`. Use `MapMemory::detached()` instead.
* Fixed weird drag behavior in higher zoom levels.

## 0.9.0

* Tile sources are now defined via `TileSource` trait, instead of `Fn`.
* New `Plugin` trait and `Map::with_plugin` function, which replaces `Map::with_drawer`.
* Example plugin `extras::Places`, which draws markers on the map.

## 0.8.0

* Previous example was split into `demo` library, and `demo_*` integrations.
* Support for WASM.

## 0.7.0

### Breaking

* New `Center` variant - `Inertia`. It means that the map is moving due to inertia and
  soon will stop with `Center` switching to `Exact`. To keep things easy, `Center` now
  has new method `detached`, will returns a position the map is currently at, or `None`
  if it just follows `my_position`.
* `openstreetmap` is now in `walkers::providers` module.
* `osm` example is now called `myapp` and it shows a small windows with an orthophotomap
  layer from <https://geoportal.gov.pl>.

### Added

* New method: `Map::with_drawer`, which provides a simpler API for drawing custom stuff.

## 0.6.0

### Breaking

* `MapCenterMode` is now called `Center`.
* `Zoom` can no longer be dereferenced to `u8`. To obtain a previous value, use `Zoom::round()`.
* Also, `Zoom` is no longer `PartialEq`, nor `Eq`.

### Added

* Zooming using CTRL + mouse wheel or pinch gesture.

### Fixed

* Fixed panic when dragging out of the map's boundaries.

## 0.5.0

### Breaking

* `Tiles::new()` has now two parameters. First, called `source`, being a function transforming
  `TileId` into an URL of a tile provider. This means that it's now possible to specify other
  servers. `openstreeetmap` is a builtin function returning OSM's URL.
* `MapMemory` no longer has `osm` member. Instead, `Map::new`'s `tiles` parameter is now `Option`.

### Fixed

* Optimized how GUI and IO thread talk to each other.
* Handle tile download errors (HTTP statuses, garbage content, etc.) more gracefully. Application
  will remain alive (no `unwrap` or `expect`), but downloads of the failed tiles won't be repeated.

## 0.4.0

### Breaking

* `TileId::position_on_world_bitmap` is now called `project` and it returns `Pixels` .
* `PositionExt::project_with_zoom` is now called `project` and it returns `Pixels` .
* `Tiles::new()` has now a single parameter - `egui_ctx` . It can be obtained from egui's
  `CreationContext` (see the example).

### Fixed

* Fixed calculation of the amount by which map should be scrolled during the screen drag.
* Map did not get repainted when a tile got downloaded in the background, unless some mouse
  movement was made.

## 0.3.0

### Added

* Tokio runtime is now managed by the `MapMemory` so constructing it by hand is no longer necessary.
* Example updated with drawing custom shapes on the map.
