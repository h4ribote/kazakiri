// Flat shapes whose positions are already screen coordinates from -1 to 1.

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
}

struct Point {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
}

@vertex
fn vertex(in: Vertex) -> Point {
    return Point(vec4(in.position.xy, 1.0, 1.0), in.color);
}

@fragment
fn fragment(in: Point) -> @location(0) vec4<f32> {
    return in.color;
}
