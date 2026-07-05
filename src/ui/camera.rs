//! 相机与渲染层初始化
//!
//! Spawn 2D 相机并标记为 `IsDefaultUiCamera`，使 Bevy UI 渲染管线能自动关联渲染目标。

use bevy::prelude::*;

use super::theme::AkashaTheme;

/// Startup 系统：初始化相机与清屏色。
pub fn spawn_camera(
    mut commands: Commands,
    clear_color: Option<ResMut<ClearColor>>,
    theme: Res<AkashaTheme>,
) {
    // 窗口清屏色 = 深蓝黑底
    if let Some(mut clear_color) = clear_color {
        clear_color.0 = theme.bg;
    }

    // 2D 相机：必须标记 `IsDefaultUiCamera`，否则 UI 渲染管线找不到渲染目标。
    commands.spawn((Camera2d, IsDefaultUiCamera));
}
