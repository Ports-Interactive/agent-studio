#include "shaders.hlsl"

// Backdrop blurs, in the passes gpui::BackdropBlurUniforms describes: the part of the frame an
// element covers, reduced, blurred along x and then y, and drawn back enlarged under the
// element's tint.

cbuffer BackdropBlurUniforms: register(b2) {
    float4 backdrop_region;       // left, top, width, height read and drawn over in the frame
    float4 backdrop_shape;        // left, top, width, height of the element
    float4 backdrop_radii;        // top left, top right, bottom right, bottom left
    float4 backdrop_tint;         // straight, in the display's colors
    float4 backdrop_reduced;      // the reduced picture's size: whole, then as it is
    float4 backdrop_pass;         // the axis blurred along, the reduction, the opacity
    float4 backdrop_sample_count;
    float4 backdrop_samples[16];  // distance, weight
};

struct BackdropBlurInput {
    float4 position: SV_Position;
};

float2 backdrop_corner(uint vertex_id) {
    return float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
}

float4 backdrop_sample(float2 position) {
    float2 size;
    t_sprite.GetDimensions(size.x, size.y);
    return t_sprite.SampleLevel(s_sprite, position / size, 0.0);
}

// Covers the target's viewport, which is the reduced picture.
BackdropBlurInput backdrop_reduce_vertex(uint vertex_id: SV_VertexID) {
    BackdropBlurInput output;
    output.position = float4(backdrop_corner(vertex_id) * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    return output;
}

// The average of the square of the frame a pixel stands for.
float4 backdrop_reduce_fragment(BackdropBlurInput input): SV_Target {
    float reduction = backdrop_pass.z;
    float2 corner = backdrop_region.xy + floor(input.position.xy) * reduction;
    float2 low = backdrop_region.xy + 0.5;
    float2 high = backdrop_region.xy + backdrop_region.zw - 0.5;
    if (reduction < 1.5) {
        return backdrop_sample(clamp(corner + 0.5, low, high));
    }
    // Each sample lies between four pixels and reads their average.
    int across = int(reduction * 0.5 + 0.5);
    float4 sum = float4(0.0, 0.0, 0.0, 0.0);
    [loop]
    for (int y = 0; y < across; y++) {
        [loop]
        for (int x = 0; x < across; x++) {
            float2 between = corner + float2(float(x), float(y)) * 2.0 + 1.0;
            sum += backdrop_sample(clamp(between, low, high));
        }
    }
    return sum / float(across * across);
}

BackdropBlurInput backdrop_blur_vertex(uint vertex_id: SV_VertexID) {
    return backdrop_reduce_vertex(vertex_id);
}

// A place in the reduced picture, mirrored at its edges, as Chromium does (SkTileMode::kMirror).
float2 backdrop_mirror(float2 position) {
    float2 edge = backdrop_reduced.zw;
    float2 along = fmod(abs(position), 2.0 * edge);
    return clamp(min(along, 2.0 * edge - along), 0.5, backdrop_reduced.xy - 0.5);
}

float4 backdrop_blur_fragment(BackdropBlurInput input): SV_Target {
    float2 position = input.position.xy;
    float4 sum = backdrop_sample(position) * backdrop_samples[0].y;
    int count = int(backdrop_sample_count.x);
    [loop]
    for (int index = 1; index < count; index++) {
        float2 offset = backdrop_pass.xy * backdrop_samples[index].x;
        float4 both = backdrop_sample(backdrop_mirror(position + offset))
            + backdrop_sample(backdrop_mirror(position - offset));
        sum += both * backdrop_samples[index].y;
    }
    return sum;
}

BackdropBlurInput backdrop_composite_vertex(uint vertex_id: SV_VertexID) {
    BackdropBlurInput output;
    output.position = to_device_position_impl(
        backdrop_region.xy + backdrop_corner(vertex_id) * backdrop_region.zw);
    return output;
}

// The blurred picture under the tint, through the element's rounded corners, faded by its
// opacity. The frame holds premultiplied colors, and so does the result.
float4 backdrop_composite_fragment(BackdropBlurInput input): SV_Target {
    float2 position = (input.position.xy - backdrop_region.xy) / backdrop_pass.z;
    float4 blurred = backdrop_sample(clamp(position, 0.5, backdrop_reduced.xy - 0.5));
    float4 tint = float4(backdrop_tint.rgb * backdrop_tint.a, backdrop_tint.a);
    float4 color = tint + blurred * (1.0 - tint.a);

    Bounds shape;
    shape.origin = backdrop_shape.xy;
    shape.size = backdrop_shape.zw;
    Corners radii;
    radii.top_left = backdrop_radii.x;
    radii.top_right = backdrop_radii.y;
    radii.bottom_right = backdrop_radii.z;
    radii.bottom_left = backdrop_radii.w;
    float distance = quad_sdf(input.position.xy, shape, radii);
    return color * (saturate(0.5 - distance) * backdrop_pass.w);
}
