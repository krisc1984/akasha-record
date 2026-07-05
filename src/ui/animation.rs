//! fade-up 入场动画与呼吸光效系统

use bevy::color::Alpha;
use bevy::prelude::*;

/// 入场动画组件。
///
/// 会让节点从 `offset_y` 处向上滑入，并同时将 `BackgroundColor` / `BorderColor` /
/// `TextColor` 的 alpha 从 0 渐变到目标值。
#[derive(Component, Clone, Debug, Reflect, Default)]
pub struct FadeUp {
    pub offset_y: f32,
    pub target_offset_y: f32,
    pub duration: f32,
    pub elapsed: f32,
    pub visible: bool,
    /// 首帧捕获的原始背景 alpha
    pub base_bg_alpha: f32,
    /// 首帧捕获的原始边框 alpha
    pub base_border_alpha: f32,
    /// 首帧捕获的原始文字 alpha
    pub base_text_alpha: f32,
}

impl FadeUp {
    pub fn new(duration: f32) -> Self {
        Self {
            offset_y: 24.0,
            target_offset_y: 0.0,
            duration,
            elapsed: 0.0,
            visible: false,
            base_bg_alpha: 1.0,
            base_border_alpha: 1.0,
            base_text_alpha: 1.0,
        }
    }
}

/// 呼吸光效组件（对应 HTML `.stage-status::before` 的脉冲点）。
#[derive(Component, Clone, Debug, Reflect)]
pub struct BreathingPulse {
    /// 动画相位偏移（秒）
    pub phase: f32,
    /// 动画周期（秒），设计稿为 2.1s
    pub period: f32,
    /// 最小缩放
    pub min_scale: f32,
    /// 最大缩放
    pub max_scale: f32,
}

impl Default for BreathingPulse {
    fn default() -> Self {
        Self {
            phase: 0.0,
            period: 2.1,
            min_scale: 0.92,
            max_scale: 1.15,
        }
    }
}

/// 驱动 FadeUp 入场动画：位移 + 透明度。
pub fn fade_up_system(
    time: Res<Time>,
    mut query: Query<(
        &mut FadeUp,
        &mut Transform,
        Option<&mut BackgroundColor>,
        Option<&mut BorderColor>,
        Option<&mut TextColor>,
    )>,
) {
    let dt = time.delta_secs();

    for (mut fade, mut transform, mut bg, mut border, mut text_color) in query.iter_mut() {
        if fade.visible {
            continue;
        }

        // 首帧捕获原始 alpha，作为后续插值的基准
        if fade.elapsed == 0.0 {
            if let Some(bg) = bg.as_ref() {
                fade.base_bg_alpha = bg.0.alpha();
            }
            if let Some(border) = border.as_ref() {
                fade.base_border_alpha = border.top.alpha();
            }
            if let Some(text_color) = text_color.as_ref() {
                fade.base_text_alpha = text_color.0.alpha();
            }
        }

        fade.elapsed += dt;
        let t = (fade.elapsed / fade.duration).clamp(0.0, 1.0);
        // ease-out cubic
        let ease = 1.0 - (1.0 - t).powi(3);

        let opacity = ease;
        let offset_y = fade.offset_y + (fade.target_offset_y - fade.offset_y) * ease;

        transform.translation.y = offset_y;

        if let Some(bg) = bg.as_mut() {
            bg.0 = bg.0.with_alpha(opacity * fade.base_bg_alpha);
        }
        if let Some(border) = border.as_mut() {
            let color = border.top.with_alpha(opacity * fade.base_border_alpha);
            border.top = color;
            border.right = color;
            border.bottom = color;
            border.left = color;
        }
        if let Some(text_color) = text_color.as_mut() {
            text_color.0 = text_color.0.with_alpha(opacity * fade.base_text_alpha);
        }

        if t >= 1.0 {
            fade.visible = true;
        }
    }
}

/// 驱动呼吸光效：缩放脉冲。
pub fn breathing_pulse_system(
    time: Res<Time>,
    mut query: Query<(&BreathingPulse, &mut Transform)>,
) {
    for (pulse, mut transform) in query.iter_mut() {
        let t = (time.elapsed_secs() + pulse.phase) % pulse.period / pulse.period;
        // 0 -> 1 -> 0 的正弦波形
        let wave = (t * std::f32::consts::TAU).sin() * 0.5 + 0.5;
        let scale = pulse.min_scale + (pulse.max_scale - pulse.min_scale) * wave;

        transform.scale = Vec3::splat(scale);
    }
}
