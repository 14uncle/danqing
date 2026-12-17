//! @author 十四叔
//! @date 2026/07/17

//! 渲染层:wgpu 上下文 (实例 / 适配器 / 设备 / 队列 /surface)。
//!
//! 本模块是允许接触图形 API 的适配层之一，对上层暴露
//! "清屏 + 绘制一帧矩形"的能力; 文本管线在后续模块中加入。

mod background;
mod image;
mod linear;
mod rect;
mod text;

pub use background::{BackgroundConfig, BackgroundFrame, BackgroundPipeline, ScaleMode};
pub use image::{ImageBatch, ImagePipeline};
pub use linear::LinearRgba;
// 仅测试消费（dropdown 的弹层层序断言）；非测试构建里没有引用方。
#[cfg(test)]
pub(crate) use rect::SOFT_SHADOW_LAYERS;
pub use rect::{DrawTarget, RectBatch, RectPipeline};
pub use text::{TextBatch, TextPipeline};

use std::env;
use std::sync::Arc;

use winit::window::Window as WinitWindow;

use crate::Color;

/// 物理尺寸 ÷scale → 逻辑视口尺寸 (框架内部坐标统一为逻辑像素,
/// 见 docs/specs/hidpi-scale-factor.md)。
///
/// 布局视口 (handler) 与 rect/image pass 的 shader 视口 (render) 共用此一把尺。
/// s=1.0 时逐位恒等 (f64 除法恰为原值)。
pub(crate) fn logical_viewport(phys_w: u32, phys_h: u32, scale: f64) -> (f32, f32) {
    (
        (f64::from(phys_w) / scale) as f32,
        (f64::from(phys_h) / scale) as f32,
    )
}

/// 根据平台选择单一主 backend，避免实例创建时扫描多个后端。
///
/// Windows 固定走 DX12：`Backends::PRIMARY` 会同时拉起 Vulkan 与 DX12
/// 两套后端加载器（各自的驱动 DLL 与分配），常驻内存更高；DX12 在
/// Win10+ 全平台可用、核显驱动最省，单后端与本注释意图一致。
#[cfg(target_os = "windows")]
const DEFAULT_BACKENDS: wgpu::Backends = wgpu::Backends::DX12;
#[cfg(target_os = "macos")]
const DEFAULT_BACKENDS: wgpu::Backends = wgpu::Backends::METAL;
#[cfg(all(unix, not(target_os = "macos")))]
const DEFAULT_BACKENDS: wgpu::Backends = wgpu::Backends::VULKAN;
#[cfg(not(any(
    target_os = "windows",
    target_os = "macos",
    all(unix, not(target_os = "macos"))
)))]
const DEFAULT_BACKENDS: wgpu::Backends = wgpu::Backends::PRIMARY;

/// wgpu 实例标志。
///
/// 默认在 debug/release 均关闭校验层，避免 1~2 秒的启动/关闭延迟。
/// 需要校验层时，设置环境变量 `DANQING_WGPU_VALIDATION=1` 或 `WGPU_VALIDATION=1`。
fn instance_flags() -> wgpu::InstanceFlags {
    let enabled = env::var("DANQING_WGPU_VALIDATION")
        .or_else(|_| env::var("WGPU_VALIDATION"))
        .is_ok_and(|v| v == "1");
    if enabled {
        wgpu::InstanceFlags::debugging()
    } else {
        wgpu::InstanceFlags::empty()
    }
}

/// 渲染上下文初始化或运行期错误。
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    /// 创建 surface 失败。
    #[error("创建 surface 失败：{0}")]
    CreateSurface(#[from] wgpu::CreateSurfaceError),
    /// 请求适配器失败。
    #[error("请求 GPU 适配器失败：{0}")]
    RequestAdapter(#[from] wgpu::RequestAdapterError),
    /// 请求设备失败。
    #[error("请求 GPU 设备失败：{0}")]
    RequestDevice(#[from] wgpu::RequestDeviceError),
}

/// wgpu 渲染上下文。持有设备、队列、surface 配置与各渲染管线。
pub struct Context {
    /// 渲染目标 surface。
    surface: wgpu::Surface<'static>,
    /// 逻辑设备。
    device: wgpu::Device,
    /// 命令队列。
    queue: wgpu::Queue,
    /// surface 当前配置。
    config: wgpu::SurfaceConfiguration,
    /// 清屏颜色。
    clear_color: Color,
    /// 背景图管线 (可选)。
    background_pipeline: Option<BackgroundPipeline>,
    /// 矩形渲染管线。
    rect_pipeline: RectPipeline,
    /// 文本渲染管线。
    text_pipeline: TextPipeline,
    /// 图像纹理渲染管线。
    image_pipeline: ImagePipeline,
    /// DPI 缩放因子: rect/image 批是**逻辑域** (组件坐标), shader 视口须喂
    /// 逻辑尺寸 (物理 ÷scale); text 批是**物理域** (TextBatch 内部已 ×scale
    /// 栅格化), 喂物理尺寸; background 顶点为归一化坐标, 域无关 (喂物理)。
    scale_factor: f64,
}

impl Context {
    /// 在指定窗口上初始化 wgpu,surface 尺寸取窗口当前物理尺寸。
    ///
    /// 同步入口:内部 `pollster::block_on` 跑 async 初始化。请求适配器时
    /// 传 `compatible_surface: Some(&surface)` —— DX12 后端据此优化 device
    /// 创建(presentation engine 初始化与 format 选择一步到位),省 ~200ms 启动。
    pub fn new(
        window: Arc<WinitWindow>,
        clear_color: Color,
        background: &BackgroundConfig,
    ) -> Result<Self, RenderError> {
        pollster::block_on(Self::new_async(window, clear_color, background))
    }

    async fn new_async(
        window: Arc<WinitWindow>,
        clear_color: Color,
        background: &BackgroundConfig,
    ) -> Result<Self, RenderError> {
        let size = window.inner_size();
        let flags = instance_flags();
        log::info!("创建 wgpu instance：backends={DEFAULT_BACKENDS:?}, flags={flags:?}");
        let mut stage = std::time::Instant::now();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: DEFAULT_BACKENDS,
            flags,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let surface = instance.create_surface(window)?;
        log::info!("instance+surface 耗时：{:?}", stage.elapsed());
        stage = std::time::Instant::now();
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                // 低功耗优先: 避免混合显卡机器唤醒独显的 1~2s 抖动,
                // 且对常驻陪伴类工具更省电; 本框架渲染负载对核显无压力。
                power_preference: wgpu::PowerPreference::LowPower,
                ..Default::default()
            })
            .await?;
        log::info!("request_adapter 耗时：{:?}", stage.elapsed());
        let adapter_info = adapter.get_info();
        log::info!(
            "GPU 适配器：name={}, type={:?}, backend={:?}, vendor=0x{:04x}, device=0x{:04x}, driver={}, driver_info={}",
            adapter_info.name,
            adapter_info.device_type,
            adapter_info.backend,
            adapter_info.vendor,
            adapter_info.device,
            adapter_info.driver,
            adapter_info.driver_info
        );
        stage = std::time::Instant::now();
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("danqing device"),
                // 常驻内存优先: 让分配器减少预留 slack, 换取更低占用;
                // 本框架渲染负载轻, 性能损失可忽略 (核显场景尤甚)。
                memory_hints: wgpu::MemoryHints::MemoryUsage,
                ..Default::default()
            })
            .await?;
        log::info!("request_device 耗时：{:?}", stage.elapsed());

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(wgpu::TextureFormat::is_srgb)
            .unwrap_or(caps.formats[0]);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo, // vsync
            desired_maximum_frame_latency: 2,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
        };
        surface.configure(&device, &config);
        log::info!(
            "surface 已配置：{}x{}, 格式 {format:?}",
            config.width,
            config.height
        );

        stage = std::time::Instant::now();
        let rect_pipeline = RectPipeline::new(&device, format);
        let text_pipeline = TextPipeline::new(
            &device,
            format,
            crate::GlyphAtlas::DEFAULT_SIZE,
            crate::GlyphAtlasSet::DEFAULT_MAX_PAGES as u32,
        );
        let background_pipeline = BackgroundPipeline::new(&device, &queue, format, background);
        let image_pipeline = ImagePipeline::new(&device, format);
        log::info!("渲染管线创建耗时：{:?}", stage.elapsed());

        Ok(Self {
            surface,
            device,
            queue,
            config,
            clear_color,
            background_pipeline: Some(background_pipeline),
            rect_pipeline,
            text_pipeline,
            image_pipeline,
            scale_factor: 1.0,
        })
    }

    /// 设置 DPI 缩放因子 (窗口创建时取 `Window::scale_factor`,
    /// `ScaleFactorChanged` 时更新)。只影响 rect/image pass 的 shader 视口
    /// 换算; 非法值 (非正/非有限) 拒绝。
    pub fn set_scale_factor(&mut self, scale: f64) {
        if !scale.is_finite() || scale <= 0.0 {
            log::warn!("拒绝非法缩放因子: {scale}");
            return;
        }
        self.scale_factor = scale;
    }

    /// 窗口尺寸变化时重建 surface 配置 (0 尺寸最小化期间忽略)。
    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        log::debug!("surface 重建：{width}x{height}");
    }

    /// 动态更新清屏色 (主题切换等场景)。
    pub fn set_clear_color(&mut self, color: crate::Color) {
        self.clear_color = color;
    }

    /// 写入应用层产出的每帧背景状态 (场景选择 / 淡化 / 清屏色)。
    ///
    /// 由 `App::background_frame` 的返回值驱动;未提供时保持配置初始化时的静态背景。
    pub fn set_background_frame(&mut self, frame: BackgroundFrame) {
        if let Some(bg) = self.background_pipeline.as_mut() {
            bg.set_frame(frame);
        }
    }

    /// 渲染一帧：背景图 (如有) → 逐层交替 (矩形 pass → 文本 pass) → 图像 pass。
    /// 批次内经 push_layer 分层的部分, 高层矩形盖住低层文本 (弹层/卡片场景)。
    /// 返回 false 表示出现致命错误，应退出。
    pub fn render(
        &mut self,
        rects: &RectBatch,
        texts: &mut TextBatch,
        images: &mut ImageBatch,
    ) -> bool {
        use wgpu::CurrentSurfaceTexture as CST;
        let frame = match self.surface.get_current_texture() {
            CST::Success(frame) | CST::Suboptimal(frame) => frame,
            CST::Timeout => {
                log::warn!("获取帧超时，跳过本帧");
                return true;
            }
            CST::Occluded => {
                // 窗口被遮挡 / 最小化：跳过本帧
                return true;
            }
            CST::Outdated | CST::Lost => {
                // surface 丢失 / 过期：重建后继续
                self.surface.configure(&self.device, &self.config);
                return true;
            }
            CST::Validation => {
                log::error!("获取帧时出现校验错误，跳过本帧");
                return true;
            }
        };

        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame encoder"),
            });
        // 分域视口 (spec: docs/specs/hidpi-scale-factor.md):
        // text 批与 background 走物理域 (text 实例由 TextBatch 按 px×scale 物理
        // 栅格化; background 顶点归一化, 域无关); rect/image 批是逻辑域 (组件
        // 坐标原样), shader 除法里 scale 自然约掉, 视觉尺寸跨 DPI 不变。
        let target = DrawTarget {
            view: &view,
            width: self.config.width as f32,
            height: self.config.height as f32,
            clear_color: self.clear_color,
        };
        let (logical_w, logical_h) =
            logical_viewport(self.config.width, self.config.height, self.scale_factor);
        let logical_target = DrawTarget {
            view: &view,
            width: logical_w,
            height: logical_h,
            clear_color: self.clear_color,
        };
        let has_background = self
            .background_pipeline
            .as_ref()
            .is_some_and(|bg| bg.has_background());
        if let Some(bg) = self.background_pipeline.as_mut() {
            if bg.has_background() {
                bg.draw(&self.queue, &mut encoder, &target);
            }
        }
        // 逐层交替: 每层 矩形→文本, 高层盖低层; 清屏只在第一层。
        // 上传与绘制分离: write_buffer 统一在 submit 的全部 pass 之前执行,
        // 必须整批一次上传 (逐层上传会被后写覆盖), 各层只按区间绘制。
        let rect_spans = rects.layer_spans();
        let text_spans = texts.layer_spans();
        debug_assert_eq!(
            rect_spans.len(),
            text_spans.len(),
            "push_layer 需在 RectBatch/TextBatch 配对调用: 漏压一侧会静默错乱 \
             (浮层文字滞留在低层, 被浮层自己的矩形盖住)"
        );
        self.rect_pipeline
            .upload(&self.device, &self.queue, rects, &logical_target);
        self.text_pipeline
            .upload(&self.device, &self.queue, texts, &target);
        let layers = rect_spans.len().max(text_spans.len());
        for layer in 0..layers {
            let clear = layer == 0 && !has_background;
            let rect_span = rect_spans.get(layer).cloned().unwrap_or(0..0);
            self.rect_pipeline
                .draw_span(&mut encoder, &logical_target, rect_span, clear);
            if let Some(text_span) = text_spans.get(layer) {
                self.text_pipeline
                    .draw_span(&mut encoder, &target, text_span.clone());
            }
        }
        // 图像纹理 pass
        if !images.is_empty() {
            self.image_pipeline.draw(
                &self.device,
                &self.queue,
                &mut encoder,
                &logical_target,
                images,
            );
        }
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- HiDPI scale 支持 (spec: docs/specs/hidpi-scale-factor.md) ----

    #[test]
    fn logical_viewport_divides_by_scale() {
        assert_eq!(
            logical_viewport(3200, 2000, 2.0),
            (1600.0, 1000.0),
            "200% 缩放: 物理 ÷2 得逻辑视口"
        );
        assert_eq!(
            logical_viewport(1920, 1080, 1.0),
            (1920.0, 1080.0),
            "s=1.0 必须逐位恒等"
        );
        let (w, h) = logical_viewport(2560, 1440, 1.5);
        assert!(
            (w - 1706.6667).abs() < 0.01 && (h - 960.0).abs() < 0.01,
            "150% 缩放: 得 {w}x{h}"
        );
    }
}
