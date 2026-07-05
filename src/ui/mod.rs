//! UI 模块
//!
//! Phase 1 最小闭环：
//! - 相机、ClearColor、星空背景
//! - `WorldManagement` 下的 Lobby 占位界面
//! - `ActivePlay` 下的叙事面板 + 选择面板 + 呼吸光效
//!
//! 状态切换默认显示 Lobby；按空格键可在 `WorldManagement` 与 `ActivePlay` 之间临时切换，
//! 方便视觉验证。

pub mod animation;
pub mod camera;
pub mod choice_panel;
pub mod narrative_scene;
pub mod starfield;
pub mod theme;
pub mod world_management;

use bevy::prelude::*;

use crate::GameState;
use animation::{breathing_pulse_system, fade_up_system};
use camera::spawn_camera;
use starfield::{spawn_starfield, twinkle_system};
use theme::AkashaTheme;
use world_management::{despawn_world_management_ui, spawn_world_management_ui};

use narrative_scene::{despawn_narrative_scene, spawn_narrative_scene};

/// 全屏 UI 根节点实体。所有状态 UI 都挂接在此根节点下。
#[derive(Resource, Debug, Reflect)]
pub struct UiRoot {
    pub entity: Entity,
}

/// 中文字体 Handle，供所有 TextFont 引用。
#[derive(Resource, Debug, Reflect)]
pub struct ChineseFont(pub Handle<Font>);

/// UI 主插件。
pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        // 显式插入主题资源，避免任何系统读取时 "Resource does not exist"
        app.insert_resource(AkashaTheme::default());

        // 在插件构建阶段即创建 UI 根节点和星空背景，确保在首次状态转换（StateTransition）
        // 之前就存在。因为 Bevy 在第一帧会先跑 StateTransition → OnEnter(初始状态)，
        // 然后才是 PreStartup / Startup，所以不能把 UiRoot 的创建延后到 Startup。
        let theme = AkashaTheme::default();
        let root_entity = app
            .world_mut()
            .spawn((
                AkashaTheme::root_style(),
                BackgroundColor(AkashaTheme::hero_background().0),
            ))
            .id();

        app.insert_resource(UiRoot { entity: root_entity });

        // 加载中文字体（SimHei），供所有 TextFont 引用
        let asset_server = app.world_mut().resource_mut::<AssetServer>();
        let font_handle = asset_server.load("fonts/simhei.ttf");
        app.insert_resource(ChineseFont(font_handle));

        // 星空背景作为根节点的子节点
        let world = app.world_mut();
        spawn_starfield(&mut world.entity_mut(root_entity), &theme);

        app.init_resource::<narrative_scene::NarrativeScene>()
            .init_resource::<world_management::WorldManagementUI>()
            .add_systems(Startup, spawn_camera)
            // Menu 界面（世界管理入口）
            .add_systems(OnEnter(GameState::Menu), spawn_world_management_ui)
            .add_systems(OnExit(GameState::Menu), despawn_world_management_ui)
            // ActivePlay 叙事场景
            .add_systems(OnEnter(GameState::ActivePlay), spawn_narrative_scene)
            .add_systems(OnExit(GameState::ActivePlay), despawn_narrative_scene)
            // 常驻动画系统
            .add_systems(
                Update,
                (
                    fade_up_system,
                    breathing_pulse_system,
                    twinkle_system,
                    debug_state_toggle,
                    debug_inspect_ui,
                ),
            );
    }
}

/// 调试：每秒打印一次 UI 根节点与相机的状态，确认 layout/可见性是否正确。
fn debug_inspect_ui(
    ui_root: Res<UiRoot>,
    time: Res<Time>,
    mut last: Local<f32>,
    nodes: Query<(&Node, Option<&BackgroundColor>, Option<&bevy::ui::ComputedNode>, Option<&bevy::ui::ComputedUiTargetCamera>, Option<&Visibility>, Option<&InheritedVisibility>, Option<&bevy::ui::ComputedUiRenderTargetInfo>), With<bevy::ui::Node>>,
    children: Query<&Children>,
    cameras: Query<(Entity, Option<&bevy::ui::IsDefaultUiCamera>, Option<&Visibility>, Option<&InheritedVisibility>, Option<&ViewVisibility>, Option<&bevy::camera::Camera>, Option<&bevy::camera::RenderTarget>), With<bevy::camera::Camera>>,
) {
    let t = time.elapsed_secs();
    if t - *last < 2.0 {
        return;
    }
    *last = t;

    eprintln!("[DEBUG-UI] UiRoot entity = {:?}", ui_root.entity);
    if let Ok((node, bg, computed, target_cam, vis, inherited, rt_info)) = nodes.get(ui_root.entity) {
        eprintln!(
            "[DEBUG-UI] root node: width={:?} height={:?} bg={:?} computed={:?} target_cam={:?} vis={:?} inherited={:?} rt_info={:?}",
            node.width, node.height, bg.map(|b| b.0), computed.map(|c| c.size()), target_cam.map(|c| c.get()), vis.map(|v| format!("{:?}", v)), inherited.map(|v| format!("{:?}", v)), rt_info
        );
    } else {
        eprintln!("[DEBUG-UI] UiRoot entity has no Node component!");
    }

    if let Ok(k) = children.get(ui_root.entity) {
        eprintln!("[DEBUG-UI] root has {} children", k.len());
    } else {
        eprintln!("[DEBUG-UI] root has no Children component");
    }

    for (e, default_cam, vis, inherited, view_vis, cam, rt) in cameras.iter() {
        eprintln!("[DEBUG-UI] REAL camera {:?}: IsDefaultUiCamera={} Visibility={:?} Inherited={:?} ViewVisibility={:?} target={:?} output_mode={:?} order={:?} is_active={:?}",
            e, default_cam.is_some(), vis, inherited, view_vis,
            rt.map(|r| format!("{:?}", r)),
            cam.map(|c| format!("{:?}", c.output_mode)),
            cam.map(|c| c.order),
            cam.map(|c| c.is_active));
    }
}

/// 临时调试：按空格键在 Menu 与 ActivePlay 之间切换。
fn debug_state_toggle(
    state: Res<State<GameState>>,
    mut next_state: ResMut<NextState<GameState>>,
    keys: Res<ButtonInput<KeyCode>>,
) {
    if keys.just_pressed(KeyCode::Space) {
        match state.get() {
            GameState::Menu => next_state.set(GameState::ActivePlay),
            GameState::ActivePlay => next_state.set(GameState::Menu),
            GameState::Loading => {}
        }
    }
}

