#include "shaders.hlsl"

// Clears the frame where a native view shows, through the view's rounded corners. The view's own
// visual lies beneath the frame, and what is drawn later covers it again.

cbuffer NativeViewUniforms: register(b2) {
    float4 native_view_area;    // left, top, width, height of what shows of it
    float4 native_view_shape;   // left, top, width, height of the whole view
    float4 native_view_radii;   // top left, top right, bottom right, bottom left
};

struct NativeViewInput {
    float4 position: SV_Position;
};

NativeViewInput native_view_erase_vertex(uint vertex_id: SV_VertexID) {
    float2 corner = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
    NativeViewInput output;
    output.position = to_device_position_impl(native_view_area.xy + corner * native_view_area.zw);
    return output;
}

// How much of the pixel the view covers, which the blend state takes away from the frame.
float4 native_view_erase_fragment(NativeViewInput input): SV_Target {
    Bounds shape;
    shape.origin = native_view_shape.xy;
    shape.size = native_view_shape.zw;
    Corners radii;
    radii.top_left = native_view_radii.x;
    radii.top_right = native_view_radii.y;
    radii.bottom_right = native_view_radii.z;
    radii.bottom_left = native_view_radii.w;
    return float4(0.0, 0.0, 0.0, saturate(0.5 - quad_sdf(input.position.xy, shape, radii)));
}
