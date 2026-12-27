// The room between the outside camera and the unit that it shows, in which everything else dissolves.

struct Clearing {
    // Where the room ends, in the space of the camera.
    end: vec3<f32>,
    // Half width at the camera. Zero means that there is no room.
    near: f32,
    // Half width and half height at the end.
    size: vec2<f32>,
    // Share of the width from the middle in which nothing at all is left.
    core: f32,
    // Height of the floor above the camera at the camera and at the end. What lies below stays, such as a pier.
    floor: vec2<f32>,
}

// Share of a thing that is left at a place in the space of the camera and at a height above the camera, from 0 in the room to 1 outside of it.
fn left(room: Clearing, place: vec3<f32>, height: f32) -> f32 {
    if room.near == 0.0 {
        return 1.0;
    }
    let along = clamp(dot(place, room.end) / max(dot(room.end, room.end), 1e-3), 0.0, 1.0);
    let size = mix(vec2(room.near), room.size, along);
    let away = (place - room.end * along) / vec3(size, max(size.x, size.y));
    let below = 1.0 - smoothstep(0.0, 0.5, height - mix(room.floor.x, room.floor.y, along));
    return max(smoothstep(room.core, 1.0, length(away)), below);
}

// Threshold from 0 to 1 that spreads evenly over neighboring pixels.
fn threshold(pixel: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(floor(pixel), vec2(0.06711056, 0.00583715))));
}
