# What's here

Click anywhere on the map to see what the style draws there: shops and their names, roads,
buildings, parks. Everything found is highlighted in orange. Click where the style draws nothing
to clear it. The tiles are [OpenFreeMap](https://openfreemap.org)'s, drawn with Waymark.

<iframe class="demo" src="demos/index.html#whats-here" loading="lazy"></iframe>

## Finding features

`StyledSources::features_at` gives the features the style draws at a position, with the map at a
zoom level. Labels come first, then each layer above the ones under it. A feature counts only
where a layer of the style draws it. A line or a label is found a few points around it, and an
area anywhere inside it.

Each one is a `FoundFeature`. It says which source and which of its layers the feature comes
from. Its `feature` has the properties, and the geometry in longitude and latitude. Tiles often
merge features with the same properties into one, such as all the buildings of the same height.
Of those, only the part nearest to the position is given.

The map borrows the `StyledSources` while it is shown, so the click is turned into a
position inside `show`, and the map is asked about it afterwards. The zoom comes from
`MapMemory`.

```rust,noplayground
{{#include ../../demos/src/whats_here.rs:ui}}
```

Only tiled sources are looked at for now, and only the tiles they already have.

## Highlighting

The highlight is the app's own data, in a `MemorySource`. The style draws it with a see-through
fill and line, under the basemap's labels.

```rust,noplayground
{{#include ../../demos/src/whats_here.rs:new}}
```

To highlight what was found, the features are copied from the `FoundFeature`s into the
`MemorySource`. The map draws from a clone of the source, and clones share their features, so
the next frame shows them.
A road or a river is cut where its tile ends, so only the piece in the tile which was clicked is
highlighted.

```rust,noplayground
{{#include ../../demos/src/whats_here.rs:highlight}}
```

[Full source](https://github.com/podusowski/walkers/blob/main/demos/src/whats_here.rs)
