// Covers the viewport with a picture as it is, pixel for pixel: the frame's own,
// on into its target, or one kept from where a group that fades began, back over
// the group. The backdrop blurs' passes cover theirs with the same vertex
// shader.
//
// The build script compiles this as one with the other shaders.

struct PictureFragmentInput {
  float4 position [[position]];
};

vertex PictureFragmentInput cover_viewport_vertex(
    uint vertex_id [[vertex_id]]) {
  float2 unit_vertex = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
  return PictureFragmentInput{
      float4(unit_vertex * float2(2., -2.) + float2(-1., 1.), 0., 1.)};
}

fragment float4 copy_picture_fragment(
    PictureFragmentInput input [[stage_in]],
    texture2d<float> picture [[texture(0)]]) {
  return picture.read(uint2(input.position.xy));
}
