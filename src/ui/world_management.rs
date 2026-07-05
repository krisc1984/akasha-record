//! 世界管理界面 — Phase 1 Lobby 占位
//!
//! 默认状态 `AppState::WorldManagement / WorldManagementState::Lobby` 下显示：
//! 标题、副标题、新建/导入世界占位按钮。

use bevy::prelude::*;

use super::theme::AkashaTheme;
use super::UiRoot;

/// 世界管理 UI Resource
#[derive(Resource, Debug, Default, Reflect)]
pub struct WorldManagementUI {
    pub container_entity: Option<Entity>,
    pub form_entity: Option<Entity>,
    pub list_entity: Option<Entity>,
}

/// 进入 `WorldManagement` 时 spawn Lobby 占位界面。
pub fn spawn_world_management_ui(
    mut commands: Commands,
    theme: Res<AkashaTheme>,
    ui_root: Res<UiRoot>,
    mut ui: ResMut<WorldManagementUI>,
    chinese_font: Res<crate::ui::ChineseFont>,
) {
    clear_world_management_ui(&mut commands, &mut ui);

    let mut container_id = None;
    commands
        .entity(ui_root.entity)
        .with_children(|parent| {
            container_id = Some(
                parent
                    .spawn((
                        Node {
                            width: Val::Percent(100.0),
                            height: Val::Percent(100.0),
                            display: Display::Flex,
                            flex_direction: FlexDirection::Column,
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            row_gap: Val::Px(28.0),
                                ..Default::default()
                        },
                        BackgroundColor(Color::NONE),
                    ))
                    .with_children(|parent| {
                        // eyebrow
                        parent.spawn((
                            Text::new("INFINITE STORY ENGINE"),
                            TextFont {
                                font_size: FontSize::Px(AkashaTheme::eyebrow_font_size()),
                                weight: FontWeight::BOLD,
                                font: FontSource::Handle(chinese_font.0.clone()),
                                ..Default::default()
                            },
                            TextColor(theme.paper_soft),
                            
                        ));

                        // 主标题
                        parent.spawn((
                            Text::new("阿卡夏记录"),
                            TextFont {
                                font_size: FontSize::Px(64.0),
                                weight: FontWeight::BOLD,
                                font: FontSource::Handle(chinese_font.0.clone()),
                                ..Default::default()
                            },
                            TextColor(theme.ink),
                            
                        ));

                        // 副标题
                        parent.spawn((
                            Text::new("让故事发生，而不是让 AI 写故事。"),
                            TextFont {
                                font_size: FontSize::Px(AkashaTheme::body_font_size()),
                                font: FontSource::Handle(chinese_font.0.clone()),
                                ..Default::default()
                            },
                            TextColor(theme.muted),
                            
                        ));

                        // 按钮行
                        parent
                            .spawn((
                                Node {
                                    display: Display::Flex,
                                    flex_direction: FlexDirection::Row,
                                    column_gap: Val::Px(16.0),
                                    margin: UiRect::top(Val::Px(24.0)),
                                    ..Default::default()
                                },
                                BackgroundColor(Color::NONE),
                            ))
                            .with_children(|parent| {
                                // 新建世界
                                parent
                                    .spawn((
                                        Button,
                                        AkashaTheme::primary_button_style(),
                                        AkashaTheme::primary_button_background(),
                                        
                                    ))
                                    .with_children(|parent| {
                                        parent.spawn((
                                            Text::new("新建世界 · 步入虚空"),
                                            TextFont {
                                                font_size: FontSize::Px(
                                                    AkashaTheme::button_font_size(),
                                                ),
                                                weight: FontWeight::BOLD,
                                                font: FontSource::Handle(chinese_font.0.clone()),
                                ..Default::default()
                                            },
                                            AkashaTheme::primary_button_text(),
                                        ));
                                    });

                                // 导入世界
                                parent
                                    .spawn((
                                        Button,
                                        AkashaTheme::secondary_button_style(),
                                        AkashaTheme::secondary_button_background(),
                                        AkashaTheme::secondary_button_border(),
                                        
                                    ))
                                    .with_children(|parent| {
                                        parent.spawn((
                                            Text::new("导入世界 · 接引既有纪元"),
                                            TextFont {
                                                font_size: FontSize::Px(
                                                    AkashaTheme::button_font_size(),
                                                ),
                                                weight: FontWeight::BOLD,
                                                font: FontSource::Handle(chinese_font.0.clone()),
                                ..Default::default()
                                            },
                                            AkashaTheme::secondary_button_text(),
                                        ));
                                    });
                            });

                        // 底部提示
                        parent.spawn((
                            Text::new("Phase 1 占位 UI · 后续接入世界观创建与导入流程"),
                            TextFont {
                                font_size: FontSize::Px(12.0),
                                font: FontSource::Handle(chinese_font.0.clone()),
                                ..Default::default()
                            },
                            TextColor(theme.line_strong),
                            
                        ));
                    })
                    .id(),
            );
        });

    ui.container_entity = container_id;
}

/// 退出 `WorldManagement` 时销毁界面。
pub fn despawn_world_management_ui(
    mut commands: Commands,
    mut ui: ResMut<WorldManagementUI>,
) {
    clear_world_management_ui(&mut commands, &mut ui);
}

fn clear_world_management_ui(commands: &mut Commands, ui: &mut WorldManagementUI) {
    if let Some(container) = ui.container_entity.take() {
        commands.entity(container).despawn();
    }
    ui.form_entity = None;
    ui.list_entity = None;
}
