# GeoJSON

This map shows the street gyms in Wrocław. They are mapped in OpenStreetMap, and the app has
them in a GeoJSON file, built into it.

<iframe class="demo" src="demos/index.html#geojson" loading="lazy"></iframe>

## The data

`include_str!` builds the file into the app, so there is nothing to download or read when it
starts. A `GeoJsonSource`, from `walkers_extras`, turns the parsed GeoJSON into features.

```rust,noplayground
{{#include ../../demos/src/geojson.rs:source}}
```

## Drawing it

A `GeoJsonSource` puts all of its features in one layer. Style layers draw from it by leaving
`source-layer` empty. Here a symbol layer draws each gym as an icon of the style: a dumbbell in an
orange circle, made of four filled shapes.

```rust,noplayground
{{#include ../../demos/src/geojson.rs:style}}
```

## Adding it to the map

The gyms have a `StyledSources` of their own, which the map draws over the basemap.

```rust,noplayground
{{#include ../../demos/src/geojson.rs:new}}
```

```rust,noplayground
{{#include ../../demos/src/geojson.rs:ui}}
```

[Full source](https://github.com/podusowski/walkers/blob/main/demos/src/geojson.rs)
