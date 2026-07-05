//! 星空背景层
//!
//! Phase 1 使用固定数量的小 Sprite 模拟星空，配合 `Twinkle` 组件实现呼吸闪烁。
//! 后续可替换为 GPU 粒子或基于 Gizmos 的星座连线。

use bevy::prelude::*;

use super::theme::AkashaTheme;

/// 星星总数。
const STAR_COUNT: usize = 140;

/// 单颗星星的闪烁参数。
#[derive(Component, Clone, Debug, Default, Reflect)]
pub struct Twinkle {
    /// 当前相位（秒）
    pub phase: f32,
    /// 闪烁速度（rad/s 量级）
    pub speed: f32,
    /// 基础不透明度
    pub base_alpha: f32,
}

/// 在指定父节点下生成星空 Sprite 子节点。
///
/// 在插件构建阶段使用（没有 `Commands`，直接操作 World）。
pub fn spawn_starfield(parent: &mut EntityWorldMut<'_>, theme: &AkashaTheme) {
    let mut rng = simple_rng(0x_A5A5_A5A5_2026_0704);

    parent.with_children(|parent| {
        for _ in 0..STAR_COUNT {
            let x = rng.next_f32() * 1280.0 - 640.0;
            let y = rng.next_f32() * 720.0 - 360.0;
            let radius = rng.next_f32() * 1.2 + 0.4;
            let base_alpha = rng.next_f32() * 0.5 + 0.3;
            let speed = rng.next_f32() * 1.5 + 0.8;

            parent.spawn((
                Sprite {
                    color: Color::srgb(1.0, 0.961, 0.875)
                        .with_alpha(base_alpha),
                    custom_size: Some(Vec2::splat(radius * 2.0)),
                    ..Default::default()
                },
                Transform::from_xyz(x, y, -100.0),
                Twinkle {
                    phase: rng.next_f32() * std::f32::consts::TAU,
                    speed,
                    base_alpha,
                },
            ));
        }

        // 全局微亮叠层：让星星整体不显得太散
        parent.spawn((
            Sprite {
                color: theme.bg_soft.with_alpha(0.18),
                custom_size: Some(Vec2::new(1280.0, 720.0)),
                ..Default::default()
            },
            Transform::from_xyz(0.0, 0.0, -50.0),
        ));
    });
}

/// 让星空呼吸闪烁。
pub fn twinkle_system(
    time: Res<Time>,
    mut stars: Query<(&mut Sprite, &Twinkle)>,
) {
    for (mut sprite, twinkle) in stars.iter_mut() {
        let t = twinkle.phase + time.elapsed_secs() * twinkle.speed;
        let pulse = 0.6 + 0.4 * t.sin();
        let alpha = (twinkle.base_alpha * pulse).clamp(0.1, 1.0);
        sprite.color = sprite.color.with_alpha(alpha);
    }
}

// ---------- 简单确定性随机数生成器（避免引入 rand 依赖） ----------

struct SimpleRng {
    state: u64,
}

fn simple_rng(seed: u64) -> SimpleRng {
    SimpleRng { state: seed }
}

impl SimpleRng {
    fn next_u64(&mut self) -> u64 {
        // xorshift64*
        self.state ^= self.state >> 12;
        self.state ^= self.state << 25;
        self.state ^= self.state >> 27;
        self.state.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn next_f32(&mut self) -> f32 {
        let bits = self.next_u64();
        // 取高 23 位尾数，再 or 上 1.0 的指数位，得到 [1,2) 的 f32
        let f = f32::from_bits(((bits >> 41) as u32) | 0x3f80_0000) - 1.0;
        f.clamp(0.0, 1.0)
    }
}
