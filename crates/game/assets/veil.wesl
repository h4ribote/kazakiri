// Models of units that dissolve as a whole, of which the tag of the mesh tells how much of 255 is left, and ships of which only the pixels in the cleared room dissolve.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_functions::get_tag,
    mesh_view_bindings::view,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
    view_transformations::position_world_to_view,
};
import package::kazakiri::clearing::{Clearing, left, threshold};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> clearing: Clearing;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let in_room = left(clearing, position_world_to_view(in.world_position.xyz), in.world_position.y - view.world_position.y);
    if threshold(in.position.xy) >= min(f32(get_tag(in.instance_index)) / 255.0, in_room) {
        discard;
    }
    var surface = pbr_input_from_standard_material(in, is_front);
    surface.material.base_color = alpha_discard(surface.material.flags, surface.material.alpha_cutoff, surface.material.base_color);
    var out: FragmentOutput;
    if (surface.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        out.color = apply_pbr_lighting(surface);
    } else {
        out.color = surface.material.base_color;
    }
    out.color = main_pass_post_lighting_processing(surface, out.color);
    return out;
}
