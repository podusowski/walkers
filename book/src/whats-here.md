# What's here

Click anywhere on the map to see what the style draws there: shops and their names, roads,
buildings, parks. The tiles are [OpenFreeMap](https://openfreemap.org)'s, drawn with Waymark.

<iframe class="demo" src="demos/index.html#whats-here" loading="lazy"></iframe>

`StyledSources::features_at` gives the features the style draws at a position, with the map at a
zoom level. Labels come first, then each layer above the ones under it. A feature counts only
where a layer of the style draws it. A line or a label is found a few points around it, and an
area anywhere inside it.

Each one is a `FoundFeature`. It says which source and which of its layers the feature comes
from. Its `feature` has the properties, and the geometry in longitude and latitude.

The map borrows the `StyledSources` while it is shown, so the click is turned into a
position inside `show`, and the map is asked about it afterwards. The zoom comes from
`MapMemory`.

```rust,noplayground
{{#include ../../demos/src/whats_here.rs:ui}}
```

Only tiled sources are looked at for now, and only the tiles they already have.

[Full source](https://github.com/podusowski/walkers/blob/main/demos/src/whats_here.rs)
