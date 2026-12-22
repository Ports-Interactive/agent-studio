// Backdrop blurs, in the passes gpui::BackdropBlurUniforms describes: the part
// of the frame an element covers, reduced, blurred along x and then y, and
// drawn back enlarged under the element's tint. Every pass covers its viewport.
//
// The build script compiles this as one with shaders.metal, which comes first.

struct BackdropBlurUniforms {
  float4 region;       // left, top, width, height read and drawn over in the frame
  float4 shape;        // left, top, width, height of the element
  float4 radii;        // top left, top right, bottom right, bottom left
  float4 tint;         // straight sRGB
  float4 reduced;      // the reduced picture's size: whole, then as it is
  float4 pass;         // the axis blurred along, the reduction, the opacity
  float4 sample_count;
  float4 samples[16];  // distance, weight
};

struct BackdropBlurFragmentInput {
  float4 position [[position]];
};

vertex BackdropBlurFragmentInput backdrop_blur_vertex(
    uint vertex_id [[vertex_id]]) {
  float2 unit_vertex = float2(float(vertex_id & 1u), 0.5 * float(vertex_id & 2u));
  return BackdropBlurFragmentInput{
      float4(unit_vertex * float2(2., -2.) + float2(-1., 1.), 0., 1.)};
}

float4 backdrop_sample(texture2d<float> picture, float2 position) {
  constexpr sampler picture_sampler(mag_filter::linear, min_filter::linear);
  float2 size = float2(float(picture.get_width()), float(picture.get_height()));
  return picture.sample(picture_sampler, position / size, level(0.));
}

// The average of the square of the frame a pixel stands for.
fragment float4 backdrop_reduce_fragment(
    BackdropBlurFragmentInput input [[stage_in]],
    constant BackdropBlurUniforms *uniforms [[buffer(0)]],
    texture2d<float> frame [[texture(0)]]) {
  float4 region = uniforms->region;
  float reduction = uniforms->pass.z;
  float2 corner = region.xy + floor(input.position.xy) * reduction;
  float2 low = region.xy + 0.5;
  float2 high = region.xy + region.zw - 0.5;
  if (reduction < 1.5) {
    return backdrop_sample(frame, clamp(corner + 0.5, low, high));
  }
  // Each sample lies between four pixels and reads their average.
  int across = int(reduction * 0.5 + 0.5);
  float4 sum = float4(0.);
  for (int y = 0; y < across; y++) {
    for (int x = 0; x < across; x++) {
      float2 between = corner + float2(float(x), float(y)) * 2. + 1.;
      sum += backdrop_sample(frame, clamp(between, low, high));
    }
  }
  return sum / float(across * across);
}

// A place in the reduced picture, mirrored at its edges, as Chromium does
// (SkTileMode::kMirror).
float2 backdrop_mirror(float2 position, float4 reduced) {
  float2 edge = reduced.zw;
  float2 along = fmod(fabs(position), 2. * edge);
  return clamp(min(along, 2. * edge - along), float2(0.5), reduced.xy - 0.5);
}

fragment float4 backdrop_blur_fragment(
    BackdropBlurFragmentInput input [[stage_in]],
    constant BackdropBlurUniforms *uniforms [[buffer(0)]],
    texture2d<float> picture [[texture(0)]]) {
  float2 position = input.position.xy;
  float4 reduced = uniforms->reduced;
  float4 sum = backdrop_sample(picture, position) * uniforms->samples[0].y;
  int count = int(uniforms->sample_count.x);
  for (int index = 1; index < count; index++) {
    float2 offset = uniforms->pass.xy * uniforms->samples[index].x;
    float4 both =
        backdrop_sample(picture, backdrop_mirror(position + offset, reduced)) +
        backdrop_sample(picture, backdrop_mirror(position - offset, reduced));
    sum += both * uniforms->samples[index].y;
  }
  return sum;
}

// The blurred picture under the tint, through the element's rounded corners,
// faded by its opacity. The frame holds premultiplied colors, and so does the
// result.
fragment float4 backdrop_composite_fragment(
    BackdropBlurFragmentInput input [[stage_in]],
    constant BackdropBlurUniforms *uniforms [[buffer(0)]],
    texture2d<float> picture [[texture(0)]]) {
  float2 position =
      (input.position.xy - uniforms->region.xy) / uniforms->pass.z;
  float4 blurred = backdrop_sample(
      picture, clamp(position, float2(0.5), uniforms->reduced.xy - 0.5));
  float4 tint = uniforms->tint;
  float4 color = float4(tint.rgb * tint.a, tint.a) + blurred * (1. - tint.a);

  float4 shape = uniforms->shape;
  Bounds_ScaledPixels bounds;
  bounds.origin.x = shape.x;
  bounds.origin.y = shape.y;
  bounds.size.width = shape.z;
  bounds.size.height = shape.w;
  float4 radii = uniforms->radii;
  Corners_ScaledPixels corner_radii;
  corner_radii.top_left = radii.x;
  corner_radii.top_right = radii.y;
  corner_radii.bottom_right = radii.z;
  corner_radii.bottom_left = radii.w;
  float distance = quad_sdf(input.position.xy, bounds, corner_radii);
  return color * (saturate(0.5 - distance) * uniforms->pass.w);
}

// The picture as it is, pixel for pixel.
fragment float4 backdrop_copy_fragment(
    BackdropBlurFragmentInput input [[stage_in]],
    texture2d<float> picture [[texture(0)]]) {
  return picture.read(uint2(input.position.xy));
}
