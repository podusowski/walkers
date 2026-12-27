//! Where glyphs' distance fields are kept in the GPU's atlas texture. Apart from the GPU, so that
//! it can be tested without one.

use std::collections::HashMap;

use emath::Vec2;

use crate::text::DistanceField;

/// Width and height of the atlas texture, in pixels. WebGL2 allows at least 2048.
pub(crate) const ATLAS_SIZE: u32 = 1024;

/// Left empty between fields, so that sampling one never reads the next.
const GAP: u32 = 1;

/// Where a glyph's field is in the atlas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Slot {
    /// Of the top-left corner, in pixels.
    pub position: [u32; 2],
    pub size: [u32; 2],

    /// From where the glyph starts on its baseline to the field's top-left corner, in field
    /// pixels.
    pub offset: Vec2,
}

/// A row of fields, filled from the left.
struct Shelf {
    y: u32,
    height: u32,
    filled: u32,
}

/// Rectangles packed into the atlas in shelves.
#[derive(Default)]
struct Shelves {
    shelves: Vec<Shelf>,
}

impl Shelves {
    /// The top-left corner of room for `width` by `height`, `None` if there is no more.
    fn insert(&mut self, width: u32, height: u32) -> Option<[u32; 2]> {
        let (width, height) = (width + GAP, height + GAP);

        // Into the first shelf high enough, but not much higher, so that small glyphs do not
        // waste tall shelves.
        if let Some(shelf) = self.shelves.iter_mut().find(|shelf| {
            height <= shelf.height
                && height * 4 >= shelf.height * 3
                && shelf.filled + width <= ATLAS_SIZE
        }) {
            let position = [shelf.filled, shelf.y];
            shelf.filled += width;
            return Some(position);
        }

        let y = self
            .shelves
            .last()
            .map_or(0, |shelf| shelf.y + shelf.height);
        if y + height > ATLAS_SIZE || width > ATLAS_SIZE {
            return None;
        }

        self.shelves.push(Shelf {
            y,
            height,
            filled: width,
        });
        Some([0, y])
    }
}

/// Which glyphs are in the atlas and where. Nothing is taken out on its own: once the atlas is
/// full, it is emptied and filled again with what is drawn from then on.
#[derive(Default)]
pub(crate) struct Atlas {
    shelves: Shelves,

    /// By glyph key. `None` for glyphs with nothing to draw.
    slots: HashMap<u64, Option<Slot>>,

    /// The last frame something was drawn from the atlas. Its slots are in use until the frame
    /// is over, so the atlas cannot be emptied before.
    used_in: Option<u64>,

    /// How many times the atlas was emptied. Slots from before are wrong.
    pub(crate) generation: u64,
}

impl Atlas {
    /// Where each of `glyphs` is, in the same order, putting in those which are not there yet.
    /// `field` makes a glyph's distance field, and `write` puts it into the texture at a slot.
    /// `None` for glyphs with nothing to draw, and for those which do not fit.
    pub(crate) fn slots(
        &mut self,
        glyphs: &[u64],
        frame: u64,
        field: impl Fn(u64) -> Option<DistanceField>,
        mut write: impl FnMut(&DistanceField, Slot),
    ) -> Vec<Option<Slot>> {
        let mut slots = self.try_slots(glyphs, &field, &mut write);

        // What was drawn earlier in this frame still points into the atlas.
        if slots.contains(&Err(Full)) && self.used_in != Some(frame) {
            log::debug!("The glyph atlas is full, emptying it.");
            self.shelves = Shelves::default();
            self.slots.clear();
            self.generation += 1;
            slots = self.try_slots(glyphs, &field, &mut write);
        }

        if slots.contains(&Err(Full)) {
            log::warn!("Too many glyphs drawn at once to fit the atlas. Some are left out.");
        }

        self.used_in = Some(frame);
        slots.into_iter().map(|slot| slot.ok().flatten()).collect()
    }

    /// Says that slots taken earlier are drawn from in `frame`.
    pub(crate) fn used_in(&mut self, frame: u64) {
        self.used_in = Some(frame);
    }

    fn try_slots(
        &mut self,
        glyphs: &[u64],
        field: impl Fn(u64) -> Option<DistanceField>,
        mut write: impl FnMut(&DistanceField, Slot),
    ) -> Vec<Result<Option<Slot>, Full>> {
        glyphs
            .iter()
            .map(|&id| {
                if let Some(slot) = self.slots.get(&id) {
                    return Ok(*slot);
                }

                let Some(field) = field(id) else {
                    self.slots.insert(id, None);
                    return Ok(None);
                };

                let position = self.shelves.insert(field.width, field.height).ok_or(Full)?;
                let slot = Slot {
                    position,
                    size: [field.width, field.height],
                    offset: field.offset,
                };
                write(&field, slot);
                self.slots.insert(id, Some(slot));
                Ok(Some(slot))
            })
            .collect()
    }
}

/// There is no room left in the atlas.
#[derive(Debug, PartialEq)]
struct Full;

#[cfg(test)]
mod tests {
    use super::*;

    /// A field `size` pixels wide and high, for any glyph but 0, which has nothing to draw.
    fn field(size: u32) -> impl Fn(u64) -> Option<DistanceField> {
        move |id| {
            (id != 0).then(|| DistanceField {
                width: size,
                height: size,
                offset: Vec2::ZERO,
                pixels: vec![0; (size * size) as usize],
            })
        }
    }

    fn overlap(a: Slot, b: Slot) -> bool {
        let apart = |axis: usize| {
            a.position[axis] + a.size[axis] <= b.position[axis]
                || b.position[axis] + b.size[axis] <= a.position[axis]
        };
        !apart(0) && !apart(1)
    }

    #[test]
    fn fields_do_not_overlap_and_stay_inside() {
        let mut atlas = Atlas::default();
        let glyphs: Vec<u64> = (1..=300).collect();

        // Fields of a few sizes, as glyphs differ.
        let slots: Vec<Slot> = glyphs
            .chunks(100)
            .zip([30, 20, 45])
            .flat_map(|(glyphs, size)| atlas.slots(glyphs, 0, field(size), |_, _| ()))
            .map(|slot| slot.unwrap())
            .collect();

        for (i, a) in slots.iter().enumerate() {
            assert!(a.position[0] + a.size[0] <= ATLAS_SIZE);
            assert!(a.position[1] + a.size[1] <= ATLAS_SIZE);
            for b in &slots[i + 1..] {
                assert!(!overlap(*a, *b), "{a:?} and {b:?}");
            }
        }
    }

    #[test]
    fn a_glyph_is_written_once() {
        let mut atlas = Atlas::default();
        let mut written = 0;

        let first = atlas.slots(&[7, 7], 0, field(30), |_, _| written += 1);
        let again = atlas.slots(&[7], 1, field(30), |_, _| written += 1);

        assert_eq!(written, 1);
        assert_eq!(first[0], first[1]);
        assert_eq!(first[0], again[0]);
    }

    #[test]
    fn a_glyph_with_nothing_to_draw_has_no_slot() {
        let mut atlas = Atlas::default();
        assert_eq!(atlas.slots(&[0], 0, field(30), |_, _| ()), vec![None]);
    }

    /// How many fields `size` pixels wide and high fit in the atlas.
    fn room_for(size: u32) -> u32 {
        (ATLAS_SIZE / (size + GAP)).pow(2)
    }

    #[test]
    fn a_full_atlas_is_emptied_in_the_next_frame() {
        let mut atlas = Atlas::default();
        let all: Vec<u64> = (1..=room_for(100) as u64).collect();
        assert!(
            atlas
                .slots(&all, 0, field(100), |_, _| ())
                .iter()
                .all(Option::is_some)
        );

        let more = room_for(100) as u64 + 1;
        let slots = atlas.slots(&[more], 1, field(100), |_, _| ());

        assert_eq!(slots[0].unwrap().position, [0, 0]);
        assert_eq!(atlas.slots.len(), 1);
        assert_eq!(atlas.generation, 1);
    }

    /// Those drawn earlier in the frame would be drawn with the wrong glyphs.
    #[test]
    fn a_full_atlas_is_not_emptied_in_the_frame_it_is_used() {
        let mut atlas = Atlas::default();
        let all: Vec<u64> = (1..=room_for(100) as u64).collect();
        let before = atlas.slots(&all, 0, field(100), |_, _| ());

        let more = room_for(100) as u64 + 1;
        assert_eq!(
            atlas.slots(&[1, more], 0, field(100), |_, _| ()),
            vec![before[0], None]
        );
    }
}
