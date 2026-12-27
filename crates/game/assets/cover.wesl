// Things and plants. Positions are scaled by the transform of the square, vertex colors are square roots, and squares that replace each other dissolve in complementary patterns. What stands between the outside camera and its unit dissolves as well.

import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex},
    mesh_functions,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    view_transformations::position_world_to_clip,
};
@if(DISSOLVES) import bevy_pbr::render::mesh_view_bindings::globals;
@if(CLEARS) import bevy_pbr::render::mesh_view_bindings::view;
@if(CLEARS) import bevy_pbr::render::view_transformations::position_world_to_view;
@if(CLEARS) import package::kazakiri::clearing::{Clearing, left};
@if(DISSOLVES || CLEARS) import package::kazakiri::clearing::threshold;

@if(CLEARS) @group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> clearing: Clearing;

@vertex
fn vertex(in: Vertex) -> VertexOutput {
    let vertex = decompress_vertex(in, in.instance_index);
    var out: VertexOutput;
    out.world_position = mesh_functions::mesh_position_local_to_world(mesh_functions::get_world_from_local(in.instance_index), vec4(vertex.position, 1.0));
    out.position = position_world_to_clip(out.world_position.xyz);
    out.world_normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, in.instance_index);
    out.color = vec4(vertex.color.rgb * vertex.color.rgb, 1.0);
    @if(VERTEX_OUTPUT_INSTANCE_INDEX) {
        out.instance_index = in.instance_index;
    }
    return out;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    @if(CLEARS) {
        if threshold(in.position.xy) >= left(clearing, position_world_to_view(in.world_position.xyz), in.world_position.y - view.world_position.y) {
            discard;
        }
    }
    @if(DISSOLVES) {
        // The upper bit tells whether the square vanishes, and the others hold the beginning in milliseconds.
        let tag = mesh_functions::get_tag(in.instance_index);
        var age = globals.time * 1000.0 - f32(tag & 0x7fffffffu);
        // The time starts again after an hour.
        if age < -1800000.0 {
            age += 3600000.0;
        }
        let shown = threshold(in.position.xy) < age / f32(constants::DISSOLVE_MILLISECONDS);
        if shown == (tag >= 0x80000000u) {
            discard;
        }
    }
    let surface = pbr_input_from_standard_material(in, is_front);
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(surface, apply_pbr_lighting(surface));
    return out;
}
