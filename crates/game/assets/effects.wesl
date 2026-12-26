// Soft sprites of smoke, fire and spray. Colors are premultiplied, so that zero alpha adds light and full alpha covers.

import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::view_transformations::position_world_to_clip;
@if(DISTANCE_FOG) import bevy_pbr::render::mesh_view_bindings::fog;
@if(DISTANCE_FOG) import bevy_pbr::render::pbr_functions::apply_fog;

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
    // Offset from the middle line in radii, then the distances from both ends in radii.
    @location(2) shape: vec4<f32>,
}

struct Point {
    @builtin(position) position: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) shape: vec4<f32>,
}

@vertex
fn vertex(in: Vertex) -> Point {
    return Point(position_world_to_clip(in.position), in.position, in.color, in.shape);
}

@fragment
fn fragment(in: Point) -> @location(0) vec4<f32> {
    // Neighboring pieces of a trail fade into each other around their common end.
    let ends = smoothstep(-1.0, 0.85, in.shape.z) * smoothstep(-1.0, 0.85, in.shape.w);
    let density = (1.0 - smoothstep(0.35, 1.0, length(in.shape.xy))) * ends;
    var color = in.color * density;
    @if(DISTANCE_FOG) {
        let hazy = apply_fog(fog, color, in.world, view.world_position.xyz, in.position.xy).rgb;
        let haze = apply_fog(fog, vec4(0.0), in.world, view.world_position.xyz, in.position.xy).rgb;
        color = vec4(hazy - haze * (1.0 - color.a), color.a);
    }
    return color;
}
