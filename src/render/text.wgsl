// 文本渲染管线:实例化字形 quad,采样多页字形图集(u8 alpha,纹理数组)。
//
// 实例:屏幕像素坐标 dst_pos/dst_size、页内图集 uv(0..1 归一化)、页号、
// RGBA 颜色。片元按页号采样纹理数组 R 通道作为覆盖率,与颜色相乘。

struct Uniforms {
    screen_size: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> u: Uniforms;
@group(1) @binding(0)
var atlas_tex: texture_2d_array<f32>;
@group(1) @binding(1)
var atlas_samp: sampler;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) px: vec2<f32>,        // 片段像素坐标(用于裁剪)
    @location(3) clip_min: vec2<f32>,
    @location(4) clip_max: vec2<f32>,
    @location(5) @interpolate(flat) page: u32,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vi: u32,
    @location(0) dst_pos: vec2<f32>,
    @location(1) dst_size: vec2<f32>,
    @location(2) uv_min: vec2<f32>,
    @location(3) uv_max: vec2<f32>,
    @location(4) color: vec4<f32>,
    @location(5) clip_min: vec2<f32>,
    @location(6) clip_max: vec2<f32>,
    @location(7) page: u32,
) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let c = corners[vi];
    let px = dst_pos + c * dst_size;
    let clip = vec4<f32>(
        px.x / u.screen_size.x * 2.0 - 1.0,
        1.0 - px.y / u.screen_size.y * 2.0,
        0.0,
        1.0,
    );
    var out: VsOut;
    out.clip = clip;
    out.uv = mix(uv_min, uv_max, c);
    out.color = color;
    out.px = px;
    out.clip_min = clip_min;
    out.clip_max = clip_max;
    out.page = page;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    // 按 clip 矩形剔除视口外片段(clip_max 不含)
    if in.px.x < in.clip_min.x || in.px.x >= in.clip_max.x
        || in.px.y < in.clip_min.y || in.px.y >= in.clip_max.y {
        discard;
    }
    let coverage = textureSample(atlas_tex, atlas_samp, in.uv, i32(in.page)).r;
    return vec4<f32>(in.color.rgb, in.color.a * coverage);
}
