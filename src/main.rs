// 禁用 Windows release 构建的控制台窗口
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use akasha_record::GamePlugin;
use bevy::asset::AssetMetaCheck;
use bevy::ecs::system::NonSendMarker;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy::winit::WINIT_WINDOWS;
use std::io::Cursor;
use winit::window::Icon;

fn main() {
    App::new()
        .insert_resource(ClearColor(Color::linear_rgb(0.04, 0.04, 0.06)))
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "阿卡夏记录 — Akasha Record".to_string(),
                        // 绑定到 `index.html` 中的 `<canvas id="bevy">`
                        canvas: Some("#bevy".to_owned()),
                        fit_canvas_to_parent: true,
                        // 浏览器里不要拦截 F5 / Ctrl+R 等默认事件
                        prevent_default_event_handling: false,
                        ..default()
                    }),
                    ..default()
                })
                .set(AssetPlugin {
                    // wasm 构建没有 .meta 文件，避免每次启动都报错
                    meta_check: AssetMetaCheck::Never,
                    ..default()
                }),
        )
        .add_plugins(GamePlugin)
        .add_systems(Startup, set_window_icon)
        .run();
}

/// 在 Windows / X11 上设置窗口图标。
/// macOS 由系统从 `build/macos/AppIcon.iconset/` 读 .icns，不需此函数。
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn set_window_icon(
    primary_window: Single<Entity, With<PrimaryWindow>>,
    _non_send_marker: NonSendMarker,
) -> Result {
    WINIT_WINDOWS.with_borrow(|windows| {
        let Some(primary) = windows.get_window(*primary_window) else {
            return Err(BevyError::from("No primary window!"));
        };
        let icon_buf = Cursor::new(include_bytes!(
            "../build/macos/AppIcon.iconset/icon_256x256.png"
        ));
        if let Ok(image) = image::load(icon_buf, image::ImageFormat::Png) {
            let image = image.into_rgba8();
            let (width, height) = image.dimensions();
            let rgba = image.into_raw();
            if let Ok(icon) = Icon::from_rgba(rgba, width, height) {
                primary.set_window_icon(Some(icon));
            }
        }
        Ok(())
    })
}
