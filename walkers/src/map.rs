use egui::{
    DragPanButtons, InnerResponse, PointerButton, Response, Sense, Ui, UiBuilder, Vec2, Widget,
    emath::NumExt as _,
};

use crate::{
    Canvas, Layer, MapMemory, MercatorProjection, Options, Plugin, Position, Projection, Projector,
    Tiles, ZOrder, center::Center, position::shifted,
};

struct LayerEntry<'a> {
    layer: Box<dyn Layer + 'a>,
    transparency: f32,
}

/// The actual map widget. Instances are to be created on each frame, as all necessary state is
/// stored in [`Tiles`] and [`MapMemory`].
///
/// # Examples
///
/// ```
/// # use walkers::{Map, Tiles, MapMemory, Position, lon_lat};
///
/// fn update(ui: &mut egui::Ui, tiles: &mut dyn Tiles, map_memory: &mut MapMemory) {
///     ui.add(Map::new(
///         Some(tiles), // `None`, if you don't want to show any tiles.
///         map_memory,
///         lon_lat(17.03664, 51.09916)
///     ));
/// }
/// ```
///
/// Initially, the map follows `my_position` argument which is typically fed by a GPS sensor or
/// other geo-localization method. If user drags the map, it enters a "detached state". You can use
/// [`MapMemory`]'s methods to change the state programmatically.
pub struct Map<'a, 'b, 'c> {
    projection: &'a dyn Projection,
    layers: Vec<LayerEntry<'b>>,
    memory: &'a mut MapMemory,
    my_position: Position,
    plugins: Vec<Box<dyn Plugin + 'c>>,
    options: Options,
}

impl<'a, 'b, 'c> Map<'a, 'b, 'c> {
    pub fn new(
        tiles: Option<&'b mut dyn Tiles>,
        memory: &'a mut MapMemory,
        my_position: Position,
    ) -> Self {
        let layers = tiles
            .map(|tiles| LayerEntry {
                layer: Box::new(tiles),
                transparency: 1.0,
            })
            .into_iter()
            .collect();

        Self {
            projection: &MercatorProjection,
            layers,
            memory,
            my_position,
            plugins: Vec::default(),
            options: Options::default(),
        }
    }

    /// Set the projection used to draw the map. [`MercatorProjection`] is used by default.
    pub fn with_projection(mut self, projection: &'a dyn Projection) -> Self {
        self.projection = projection;
        self
    }

    /// Add plugin to the drawing pipeline. Plugins allow drawing custom shapes on the map.
    pub fn with_plugin(mut self, plugin: impl Plugin + 'c) -> Self {
        self.plugins.push(Box::new(plugin));
        self
    }

    /// Add a layer, such as [`Tiles`].
    pub fn with_layer(mut self, layer: impl Layer + 'b, transparency: f32) -> Self {
        self.layers.push(LayerEntry {
            layer: Box::new(layer),
            transparency,
        });
        self
    }

    /// Set whether map should perform zoom gesture.
    ///
    /// Zoom is typically triggered by the mouse wheel while holding <kbd>ctrl</kbd> key on native
    /// and web, and by pinch gesture on Android.
    pub fn zoom_gesture(mut self, enabled: bool) -> Self {
        self.options.zoom_gesture_enabled = enabled;
        self
    }

    /// Specify which pointer buttons can be used to pan by clicking and dragging.
    pub fn drag_pan_buttons(mut self, buttons: DragPanButtons) -> Self {
        self.options.drag_pan_buttons = buttons;
        self
    }

    /// Change how far to zoom in/out.
    /// Default value is 2.0
    pub fn zoom_speed(mut self, speed: f64) -> Self {
        self.options.zoom_speed = speed;
        self
    }

    /// Set whether to enable double click primary mouse button to zoom
    pub fn double_click_to_zoom(mut self, enabled: bool) -> Self {
        self.options.double_click_to_zoom = enabled;
        self
    }

    /// Set whether to enable double click secondary mouse button to zoom out
    pub fn double_click_to_zoom_out(mut self, enabled: bool) -> Self {
        self.options.double_click_to_zoom_out = enabled;
        self
    }

    /// Sets the zoom behaviour
    ///
    /// When enabled zoom is done with mouse wheel while holding <kbd>ctrl</kbd> key on native
    /// and web. Panning is done with mouse wheel without <kbd>ctrl</kbd> key
    ///
    /// When disabled, zooming can be done without holding <kbd>ctrl</kbd> key
    /// but panning with mouse wheel is disabled
    ///
    /// Has no effect on Android
    pub fn zoom_with_ctrl(mut self, enabled: bool) -> Self {
        self.options.zoom_with_ctrl = enabled;
        self
    }

    /// Set if we can pan with mouse wheel.
    /// By default, panning is disabled when zooming with ctrl is disabled.
    /// Allow to disable panning even when zooming with ctrl is enabled.
    pub fn panning(mut self, enabled: bool) -> Self {
        self.options.panning = enabled;
        self
    }

    /// Set the threshold for pulling the map back to `my_position` when dragged.
    ///
    /// It can be used to prevent the map from being accidentally detached when the user clicks on
    /// something causing a small drag.
    pub fn pull_to_my_position_threshold(mut self, threshold: f32) -> Self {
        self.options.pull_to_my_position_threshold = threshold;
        self
    }

    /// Show the map widget inside a [`egui::Ui`].
    pub fn show<R>(
        mut self,
        ui: &mut Ui,
        add_contents: impl FnOnce(&mut Ui, &Response, &Projector, &MapMemory) -> R,
    ) -> InnerResponse<R> {
        let (rect, mut response) =
            ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());

        let mut changed = self.handle_gestures(ui, &response);

        // Clamped, so that a single long frame does not teleport the map.
        let delta_time = ui.input(|reader| reader.stable_dt).at_most(0.1);

        let zoom = self.memory.zoom;
        changed |= self.memory.center_mode.update_movement(
            delta_time,
            self.my_position,
            self.projection,
            zoom.into(),
        );

        if changed {
            response.mark_changed();
            ui.request_repaint();
        }

        let projector = Projector::new(
            response.rect,
            self.projection,
            self.memory,
            self.my_position,
        );
        let painter = ui.painter().with_clip_rect(rect);
        let mut canvas = Canvas::new();

        for (index, mut entry) in self.layers.into_iter().enumerate() {
            canvas.z_order = ZOrder::new(index);
            canvas.transparency = entry.transparency;
            entry.layer.draw(&mut canvas, &projector);
        }

        // Before the plugins and the closure, so that it goes below what they paint with egui.
        canvas.paint(&painter);

        // Run plugins.
        for (idx, plugin) in self.plugins.into_iter().enumerate() {
            let mut child_ui = ui.new_child(UiBuilder::new().max_rect(rect).id_salt(idx));
            plugin.run(&mut child_ui, &response, &projector, self.memory);
        }

        let mut child_ui = ui.new_child(UiBuilder::new().max_rect(rect).id_salt("inner"));
        let inner = add_contents(&mut child_ui, &response, &projector, self.memory);

        InnerResponse { inner, response }
    }
}

impl Map<'_, '_, '_> {
    /// Handle user inputs and recalculate everything accordingly. Returns whether something changed.
    fn handle_gestures(&mut self, ui: &mut Ui, response: &Response) -> bool {
        let zoom_delta = self.zoom_delta(ui, response);

        // Zooming and dragging need to be exclusive, otherwise the map will get dragged when
        // pinch gesture is used.
        let changed = if (zoom_delta - 1.0).abs() > 0.001
            && response.contains_pointer()
            && self.options.zoom_gesture_enabled
        {
            // Displacement of mouse pointer relative to widget center
            let offset = input_offset(ui, response);

            // While zooming, we want to keep the location under the mouse pointer fixed on the
            // screen. To achieve this, we first move the location to the widget's center,
            // then adjust zoom level, finally move the location back to the original screen
            // position.
            if let Some(offset) = offset {
                // If map is tracking `my_position` and the input offset is close, just let it be.
                if self.memory.detached().is_some()
                    || offset.length() > self.options.pull_to_my_position_threshold
                {
                    self.memory.center_mode = Center::Exact(shifted(
                        self.projection,
                        self.position(),
                        -offset,
                        self.memory.zoom(),
                    ));
                }
            }

            // Shift by 1 because of the values given by zoom_delta(). Multiple by zoom_speed(defaults to 2.0),
            // because then it felt right with both mouse wheel, and an Android phone.
            self.memory
                .zoom
                .zoom_by((zoom_delta - 1.) * self.options.zoom_speed);

            if let Some(offset) = offset {
                self.memory.center_mode = self.memory.center_mode.clone().shift(
                    offset,
                    self.projection,
                    self.memory.zoom(),
                );
            }

            true
        } else {
            self.memory.center_mode.handle_gestures(
                response,
                self.my_position,
                self.options.pull_to_my_position_threshold,
                self.options.drag_pan_buttons,
                self.projection,
                self.memory.zoom(),
            )
        };

        if response.contains_pointer() && self.options.panning {
            // Panning by scrolling, e.g. two-finger drag on a touchpad. Taking the delta consumes
            // it, so that it's not acted upon again by a container the map is nested in, such as
            // a `ScrollArea`.
            let scroll_delta = ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta));
            if scroll_delta != Vec2::ZERO {
                self.memory.center_mode = Center::Exact(shifted(
                    self.projection,
                    self.position(),
                    scroll_delta,
                    self.memory.zoom(),
                ));
            }
        }

        changed
    }

    /// Calculate the zoom delta based on the input. When zooming without <kbd>ctrl</kbd>, the
    /// scroll delta over the map is consumed and turned into zoom.
    fn zoom_delta(&self, ui: &mut Ui, response: &Response) -> f64 {
        let mut zoom_delta = ui.input(|input| input.zoom_delta()) as f64;

        if self.options.double_click_to_zoom
            && response.contains_pointer()
            && response.double_clicked_by(PointerButton::Primary)
        {
            zoom_delta = 2.0;
        }

        if self.options.double_click_to_zoom_out
            && response.contains_pointer()
            && response.double_clicked_by(PointerButton::Secondary)
        {
            zoom_delta = 0.0;
        }

        if !self.options.zoom_with_ctrl
            && self.options.zoom_gesture_enabled
            && response.contains_pointer()
        {
            // The same as egui does with ctrl + scroll. With ctrl held, the scroll delta is
            // already zero here.
            let speed = ui.options(|options| options.input_options.scroll_zoom_speed);
            let scroll = ui.input_mut(|input| std::mem::take(&mut input.smooth_scroll_delta));
            zoom_delta *= ((speed * (scroll.x + scroll.y)) as f64).exp();
        }

        zoom_delta
    }

    /// Get the real position at the map's center.
    fn position(&self) -> Position {
        self.memory.center_mode.position(self.my_position)
    }
}

impl Widget for Map<'_, '_, '_> {
    fn ui(self, ui: &mut Ui) -> Response {
        self.show(ui, |_, _, _, _| ()).response
    }
}

/// Get the offset of the input (either mouse or touch) relative to the center.
fn input_offset(ui: &mut Ui, response: &Response) -> Option<Vec2> {
    let mouse_offset = response.hover_pos();
    let touch_offset = ui
        .input(|input| input.multi_touch())
        .map(|multi_touch| multi_touch.center_pos);

    // On touch we get both, so make touch the priority.
    touch_offset
        .or(mouse_offset)
        .map(|pos| pos - response.rect.center())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Tile, TileId, TilePiece, lon_lat, sources::Attribution};
    use egui::{ColorImage, Context, RawInput, Rect, Shape, pos2, vec2};

    /// Every tile is a raster with its own texture.
    struct RasterTiles {
        ctx: Context,
    }

    impl Tiles for RasterTiles {
        fn at(&mut self, _tile_id: TileId) -> Option<TilePiece> {
            let texture = self.ctx.load_texture(
                "tile",
                ColorImage::filled([1, 1], egui::Color32::WHITE),
                Default::default(),
            );
            Some(TilePiece::new(
                Tile::Raster(texture),
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            ))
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
            256
        }
    }

    /// egui's parallel tessellation turns a `Shape::Vec` into a single mesh, so meshes with
    /// different textures cannot go inside one.
    #[test]
    fn tiles_are_not_painted_inside_a_shape_vec() {
        let ctx = Context::default();
        let mut tiles = RasterTiles { ctx: ctx.clone() };
        let mut memory = MapMemory::default();

        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1024., 768.))),
            ..Default::default()
        };

        let mut output = ctx.run_ui(input, |ui| {
            ui.add(Map::new(
                Some(&mut tiles),
                &mut memory,
                lon_lat(21.00027, 52.26470),
            ));
        });
        output.textures_delta.clear();

        for clipped in &output.shapes {
            assert!(
                !matches!(clipped.shape, Shape::Vec(_)),
                "painted inside a Shape::Vec"
            );
        }

        let meshes = output
            .shapes
            .iter()
            .filter(|clipped| matches!(clipped.shape, Shape::Mesh(_)))
            .count();
        assert!(meshes > 4, "only {meshes} tiles were painted");
    }

    /// Turn the mouse wheel by one notch over the map's center, wait until the smoothed scroll
    /// settles, and return by how much the zoom changed.
    fn zoom_change_after_wheel_notch(
        zoom_with_ctrl: bool,
        modifiers: egui::Modifiers,
        frame_time: f32,
    ) -> f64 {
        let ctx = Context::default();
        let mut memory = MapMemory::default();
        let start = memory.zoom();
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(1024., 768.));

        let mut frames = vec![
            vec![egui::Event::PointerMoved(screen.center())],
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0., 1.),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers,
            }],
        ];
        frames.extend((0..(2. / frame_time) as usize).map(|_| Vec::new()));

        for (frame, events) in frames.into_iter().enumerate() {
            let input = RawInput {
                screen_rect: Some(screen),
                time: Some(frame as f64 * frame_time as f64),
                predicted_dt: frame_time,
                events,
                ..Default::default()
            };

            let mut output = ctx.run_ui(input, |ui| {
                ui.add(
                    Map::new(None, &mut memory, lon_lat(21.00027, 52.26470))
                        .zoom_with_ctrl(zoom_with_ctrl),
                );
            });
            output.textures_delta.clear();
        }

        memory.zoom() - start
    }

    #[test]
    fn zooming_without_ctrl_does_not_depend_on_frame_rate() {
        let slow = zoom_change_after_wheel_notch(false, egui::Modifiers::NONE, 1. / 30.);
        let fast = zoom_change_after_wheel_notch(false, egui::Modifiers::NONE, 1. / 240.);

        assert!(slow > 0.);
        approx::assert_relative_eq!(slow, fast, max_relative = 0.1);
    }

    #[test]
    fn zooming_without_ctrl_is_as_fast_as_zooming_with_ctrl() {
        let without_ctrl = zoom_change_after_wheel_notch(false, egui::Modifiers::NONE, 1. / 60.);
        let with_ctrl = zoom_change_after_wheel_notch(true, egui::Modifiers::COMMAND, 1. / 60.);

        assert!(with_ctrl > 0.);
        approx::assert_relative_eq!(without_ctrl, with_ctrl, max_relative = 0.05);
    }

    /// Turn the mouse wheel by one notch over a panel beside the map, as in an app with a sidebar,
    /// and give what became of the map.
    fn wheel_notch_beside_the_map(zoom_with_ctrl: bool) -> MapMemory {
        let ctx = Context::default();
        let mut memory = MapMemory::default();
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(1024., 768.));
        let beside = pos2(100., 384.);

        let mut frames = vec![
            vec![egui::Event::PointerMoved(beside)],
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0., 1.),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::NONE,
            }],
        ];
        frames.extend((0..120).map(|_| Vec::new()));

        for (frame, events) in frames.into_iter().enumerate() {
            let input = RawInput {
                screen_rect: Some(screen),
                time: Some(frame as f64 / 60.),
                predicted_dt: 1. / 60.,
                events,
                ..Default::default()
            };

            let mut output = ctx.run_ui(input, |ui| {
                egui::Panel::left("beside")
                    .exact_size(300.)
                    .show(ui, |ui| ui.label("Nothing to scroll here."));
                ui.add(
                    Map::new(None, &mut memory, lon_lat(21.00027, 52.26470))
                        .zoom_with_ctrl(zoom_with_ctrl),
                );
            });
            output.textures_delta.clear();
        }

        memory
    }

    #[test]
    fn the_wheel_beside_the_map_does_not_zoom_it() {
        let memory = wheel_notch_beside_the_map(false);

        assert_eq!(memory.zoom(), MapMemory::default().zoom());
    }

    #[test]
    fn the_wheel_beside_the_map_does_not_pan_it() {
        let memory = wheel_notch_beside_the_map(true);

        assert!(memory.detached().is_none());
    }
}
