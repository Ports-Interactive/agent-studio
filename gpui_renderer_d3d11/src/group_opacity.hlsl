#include "shaders.hlsl"

// Blends the frame kept from where a group began back over the group, as much of it as the blend
// factor says: what is left of the group is its opacity.

cbuffer GroupOpacityUniforms: register(b2) {
    float4 group_area;  // left, top, width, height
};

Texture2D<float4> kept_frame: register(t0);

float4 group_opacity_vertex(uint vertex_id: SV_VertexID): SV_Position {
    float2 corner = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
    return to_device_position_impl(group_area.xy + corner * group_area.zw);
}

float4 group_opacity_fragment(float4 position: SV_Position): SV_Target {
    return kept_frame.Load(int3(position.xy, 0));
}
