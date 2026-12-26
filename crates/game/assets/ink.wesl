// Lines and areas on surfaces in the cockpit. Lines are widened on the screen, so that they keep a visible width and soft edges at every distance and angle.

import bevy_pbr::render::mesh_functions::get_world_from_local;
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::view_transformations::position_world_to_clip;

// Narrowest line in pixels.
const THINNEST: f32 = 1.2;
// Opacity of a line that would be much narrower than that.
const FAINTEST: f32 = 0.5;

struct Vertex {
    @builtin(instance_index) instance: u32,
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
    // Direction of the line.
    @location(2) along: vec3<f32>,
    // Side of the line or 0 for areas, its width in metres, and pixels that are added to it.
    @location(3) edge: vec3<f32>,
}

struct Point {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    // Distance from the middle of the line and half of its width in pixels.
    @location(1) @interpolate(linear) edge: vec2<f32>,
}

@vertex
fn vertex(in: Vertex) -> Point {
    let world = get_world_from_local(in.instance);
    let clip = position_world_to_clip((world * vec4(in.position, 1.0)).xyz);
    if in.edge.x == 0.0 {
        return Point(clip, in.color, vec2(0.0, 1.0));
    }
    let size = view.viewport.zw;
    // The step is a small share of the distance, so that it stays precise for marks that lie far away.
    let next = position_world_to_clip((world * vec4(in.position + in.along * clip.w * 0.001, 1.0)).xyz);
    let way = (next.xy / next.w - clip.xy / clip.w) * size;
    let across = normalize(vec2(-way.y, way.x) + vec2(1e-9, 0.0));
    let wide = in.edge.y * view.clip_from_view[1][1] * size.y / 2.0 / clip.w;
    let half_width = (max(wide, THINNEST) + in.edge.z) / 2.0;
    let offset = in.edge.x * (half_width + 0.5);
    let color = vec4(in.color.rgb, in.color.a * clamp(wide / THINNEST, FAINTEST, 1.0));
    return Point(vec4(clip.xy + across * offset * 2.0 / size * clip.w, clip.zw), color, vec2(offset, half_width));
}

@fragment
fn fragment(in: Point) -> @location(0) vec4<f32> {
    return vec4(in.color.rgb, in.color.a * clamp(in.edge.y + 0.5 - abs(in.edge.x), 0.0, 1.0));
}
