// Flat shapes whose positions are already screen coordinates from -1 to 1.

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var chart: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var chart_sampler: sampler;

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
    // Place in the picture of the map, or negative for shapes with a color of their own.
    @location(2) part: vec2<f32>,
}

struct Point {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) part: vec2<f32>,
}

@vertex
fn vertex(in: Vertex) -> Point {
    return Point(vec4(in.position.xy, 1.0, 1.0), in.color, in.part);
}

@fragment
fn fragment(in: Point) -> @location(0) vec4<f32> {
    let picture = textureSampleLevel(chart, chart_sampler, max(in.part, vec2(0.0)), 0.0);
    // At the edges of the picture the place may lie slightly below zero.
    return select(in.color, picture, in.part.x > -0.5);
}
