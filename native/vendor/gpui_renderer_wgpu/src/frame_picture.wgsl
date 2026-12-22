// Covers its viewport with a picture as it is, pixel for pixel: the frame's own, on into its
// target, or one kept from where a group that fades began, back over the group. The backdrop
// blurs' passes cover theirs with the same vertex shader.

@group(0) @binding(0) var t_picture: texture_2d<f32>;

@vertex
fn vs_cover_viewport(@builtin(vertex_index) vertex_id: u32) -> @builtin(position) vec4<f32> {
    let unit_vertex = vec2<f32>(f32(vertex_id & 1u), 0.5 * f32(vertex_id & 2u));
    return vec4<f32>(unit_vertex * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

@fragment
fn fs_copy(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    return textureLoad(t_picture, vec2<i32>(pixel.xy), 0);
}
