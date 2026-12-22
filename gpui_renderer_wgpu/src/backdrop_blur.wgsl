// Backdrop blurs, in the passes gpui::BackdropBlurUniforms describes: the part of the frame an
// element covers, reduced, blurred along x and then y, and drawn back enlarged under the
// element's tint. Every pass covers its viewport.
//
// A uniform buffer, a texture and a sampler are all this reads, so it serves WebGL as it is.

struct BackdropBlurUniforms {
    region: vec4<f32>,       // left, top, width, height read and drawn over in the frame
    shape: vec4<f32>,        // left, top, width, height of the element
    radii: vec4<f32>,        // top left, top right, bottom right, bottom left
    tint: vec4<f32>,         // straight sRGB
    reduced: vec4<f32>,      // the reduced picture's size: whole, then as it is
    // The next three are the uniforms' `pass`, a word WGSL keeps for itself.
    axis: vec2<f32>,         // the axis blurred along
    reduction: f32,
    opacity: f32,
    sample_count: f32,
    samples: array<vec4<f32>, 16>,  // distance, weight
}

@group(0) @binding(0) var<uniform> blur: BackdropBlurUniforms;
@group(1) @binding(0) var t_picture: texture_2d<f32>;
@group(1) @binding(1) var s_picture: sampler;

@vertex
fn vs_cover_viewport(@builtin(vertex_index) vertex_id: u32) -> @builtin(position) vec4<f32> {
    let unit_vertex = vec2<f32>(f32(vertex_id & 1u), 0.5 * f32(vertex_id & 2u));
    return vec4<f32>(unit_vertex * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

fn picture_at(position: vec2<f32>) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(t_picture));
    return textureSampleLevel(t_picture, s_picture, position / size, 0.0);
}

// The average of the square of the frame a pixel stands for.
@fragment
fn fs_reduce(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    let corner = blur.region.xy + floor(pixel.xy) * blur.reduction;
    let low = blur.region.xy + 0.5;
    let high = blur.region.xy + blur.region.zw - 0.5;
    if (blur.reduction < 1.5) {
        return picture_at(clamp(corner + 0.5, low, high));
    }
    // Each sample lies between four pixels and reads their average.
    let across = i32(blur.reduction * 0.5 + 0.5);
    var sum = vec4<f32>(0.0);
    for (var y = 0; y < across; y++) {
        for (var x = 0; x < across; x++) {
            let between = corner + vec2<f32>(f32(x), f32(y)) * 2.0 + 1.0;
            sum += picture_at(clamp(between, low, high));
        }
    }
    return sum / f32(across * across);
}

// A place in the reduced picture, mirrored at its edges, as Chromium does (SkTileMode::kMirror).
fn mirrored(position: vec2<f32>) -> vec2<f32> {
    let edge = blur.reduced.zw;
    let along = abs(position) % (2.0 * edge);
    return clamp(min(along, 2.0 * edge - along), vec2<f32>(0.5), blur.reduced.xy - 0.5);
}

@fragment
fn fs_blur(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    let position = pixel.xy;
    var sum = picture_at(position) * blur.samples[0].y;
    let count = i32(blur.sample_count);
    for (var index = 1; index < count; index++) {
        let offset = blur.axis * blur.samples[index].x;
        let both = picture_at(mirrored(position + offset)) + picture_at(mirrored(position - offset));
        sum += both * blur.samples[index].y;
    }
    return sum;
}

// The distance from the element's edge, negative inside, as quad_sdf in shaders.wgsl measures it.
fn shape_distance(point: vec2<f32>) -> f32 {
    let half_size = blur.shape.zw / 2.0;
    let center_to_point = point - (blur.shape.xy + half_size);
    let radius = select(
        select(blur.radii.z, blur.radii.y, center_to_point.y < 0.0),
        select(blur.radii.w, blur.radii.x, center_to_point.y < 0.0),
        center_to_point.x < 0.0);
    let corner_center_to_point = abs(center_to_point) - half_size + radius;
    let inside = max(corner_center_to_point.x, corner_center_to_point.y);
    if (radius == 0.0) {
        return inside;
    }
    return length(max(vec2<f32>(0.0), corner_center_to_point)) + min(0.0, inside) - radius;
}

// The blurred picture under the tint, through the element's rounded corners, faded by its
// opacity. The frame holds premultiplied colors, and so does the result.
@fragment
fn fs_composite(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    let position = (pixel.xy - blur.region.xy) / blur.reduction;
    let blurred = picture_at(clamp(position, vec2<f32>(0.5), blur.reduced.xy - 0.5));
    let tint = vec4<f32>(blur.tint.rgb * blur.tint.a, blur.tint.a);
    let color = tint + blurred * (1.0 - tint.a);
    return color * (saturate(0.5 - shape_distance(pixel.xy)) * blur.opacity);
}

// The picture as it is, pixel for pixel.
@fragment
fn fs_copy(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    return textureLoad(t_picture, vec2<i32>(pixel.xy), 0);
}
