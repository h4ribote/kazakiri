// Wires as ribbons that face the camera. They are never thinner than about a pixel, and become transparent instead.

import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::view_transformations::{position_world_to_clip, position_world_to_view};
@if(DISTANCE_FOG) import bevy_pbr::render::mesh_view_bindings::fog;
@if(DISTANCE_FOG) import bevy_pbr::render::pbr_functions::apply_fog;
import package::kazakiri::clearing::{Clearing, left};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> clearing: Clearing;
// Brightness relative to the day.
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> light: f32;

const RADIUS: f32 = 0.018;
const COLOR: vec3<f32> = vec3(0.022, 0.022, 0.024);

struct Vertex {
    @builtin(instance_index) instance: u32,
    @location(0) position: vec3<f32>,
    @location(1) along: vec3<f32>,
    // Edge of the ribbon, -1 or 1.
    @location(2) side: f32,
}

struct Point {
    @builtin(position) position: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) alpha: f32,
}

@vertex
fn vertex(in: Vertex) -> Point {
    let middle = (mesh_functions::get_world_from_local(in.instance) * vec4(in.position, 1.0)).xyz;
    let sight = middle - view.world_position.xyz;
    let distance = length(sight);
    let pixel = 2.0 * distance / (view.clip_from_view[1][1] * view.viewport.w);
    let half = max(RADIUS, 0.6 * pixel);
    let across = cross(in.along, sight);
    let world = middle + across / max(length(across), 1e-4) * half * in.side;
    let alpha = pow(RADIUS / half, 0.75) * (1.0 - smoothstep(0.45, 1.0, distance / f32(constants::REACH)));
    return Point(position_world_to_clip(world), world, alpha);
}

@fragment
fn fragment(in: Point) -> @location(0) vec4<f32> {
    var color = vec4(COLOR * light, 1.0);
    @if(DISTANCE_FOG) {
        color = apply_fog(fog, color, in.world, view.world_position.xyz, in.position.xy);
    }
    return vec4(color.rgb, in.alpha * left(clearing, position_world_to_view(in.world), in.world.y - view.world_position.y));
}
