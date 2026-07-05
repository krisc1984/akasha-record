//! 叙事场景 UI — Phase 1 最小闭环
//!
//! 负责在 `AppState::ActivePlay` 下渲染叙事面板、选择面板与呼吸光效状态点。
//! 叙事文本与选择项目前使用内置 mock 数据，后续接入 `NarrativeNode` /
//! `ChoicePresentation` 组件。

use bevy::prelude::*;
use bevy::text::{Justify, LineBreak};

use super::animation::{BreathingPulse, FadeUp};
use super::choice_panel::{ChoiceButton, ChoiceButtonStyle};
use super::theme::AkashaTheme;
use super::UiRoot;

/// 叙事场景 Resource（管理叙事 UI 元素）。
#[derive(Resource, Debug, Default, Reflect)]
pub struct NarrativeScene {
    pub root_entity: Option<Entity>,
    pub panel_entity: Option<Entity>,
    pub text_entity: Option<Entity>,
    pub background_entity: Option<Entity>,
    pub choice_container_entity: Option<Entity>,
}

/// Mock 叙事文本：三段，用于错峰淡入。
const MOCK_NARRATIVE: &[&str] = &[
    "图书馆的铜钟敲了十三下，每一声都像落在水面上的墨滴。你站在螺旋梯的第七级，手里握着那张从旧世界带来的借书证。",
    "空气里有纸页与蜡混合的气味。远处，某个身影在书架尽头停住，似乎正等着你开口。",
    "一只银色的飞蛾落在你的袖口，翅尖写着一行只有你能看见的小字：'先选一盏灯，再选一条路。'",
];

/// Mock 选择项。
const MOCK_CHOICES: &[(ChoiceButtonStyle, &str)] = &[
    (ChoiceButtonStyle::Primary, "走向书架尽头的身影"),
    (ChoiceButtonStyle::Secondary, "先点燃袖口的银蛾"),
    (ChoiceButtonStyle::Secondary, "在原地等待钟声结束"),
];

/// 进入 `ActivePlay` 时 spawn 叙事场景。
pub fn spawn_narrative_scene(
    mut commands: Commands,
    theme: Res<AkashaTheme>,
    ui_root: Res<UiRoot>,
    mut scene: ResMut<NarrativeScene>,
    chinese_font: Res<crate::ui::ChineseFont>,
) {
    // 清理旧数据（理论上 OnEnter 不会重复，但防御性处理）
    clear_narrative_scene(&mut commands, &mut scene);

    let mut root_id = None;
    commands
        .entity(ui_root.entity)
        .with_children(|parent| {
            root_id = Some(
                parent
                    .spawn((
                        AkashaTheme::hero_style(),
                        AkashaTheme::hero_background(),
                        AkashaTheme::hero_border(),
                        FadeUp::new(0.6),
                    ))
                    .with_children(|parent| {
                        // 内框：模拟 hero-stage::before 的双层描边
                        parent
                            .spawn((
                                AkashaTheme::inner_frame_style(),
                                BackgroundColor(Color::NONE),
                                AkashaTheme::inner_frame_border(),
                            ))
                            .with_children(|parent| {
                                // ===== stage-top =====
                                parent
                                    .spawn((
                                        Node {
                                            width: Val::Percent(100.0),
                                            height: Val::Auto,
                                            display: Display::Flex,
                                            flex_direction: FlexDirection::Row,
                                            justify_content: JustifyContent::SpaceBetween,
                                            align_items: AlignItems::Center,
                                            padding: UiRect::bottom(Val::Px(12.0)),
                                            border: UiRect::bottom(Val::Px(1.0)),
                                            ..Default::default()
                                        },
                                        BorderColor::all(
                                            Color::srgb(0.847, 0.757, 0.569).with_alpha(0.18),
                                        ),
                                    ))
                                    .with_children(|parent| {
                                        // 左侧 eyebrow
                                        parent
                                            .spawn((
                                                AkashaTheme::pill_style(),
                                                AkashaTheme::pill_background(),
                                                AkashaTheme::pill_border(),
                                                FadeUp::new(0.6),
                                            ))
                                            .with_children(|parent| {
                                                // 发光小点
                                                parent.spawn((
                                                    Node {
                                                        width: Val::Px(8.0),
                                                        height: Val::Px(8.0),
                                                        border_radius: BorderRadius::MAX,
                                ..Default::default()
                                                    },
                                                    BackgroundColor(theme.paper),
                                                ));
                                                parent.spawn((
                                                    Text::new("AKASHA RECORD"),
                                                    TextFont {
                                                        font_size: FontSize::Px(
                                                            AkashaTheme::eyebrow_font_size(),
                                                        ),
                                                        font: FontSource::Handle(chinese_font.0.clone()),
                                ..Default::default()
                                                    },
                                                    TextColor(theme.paper),
                                                ));
                                            });

                                        // 右侧 status pill
                                        parent
                                            .spawn((
                                                AkashaTheme::pill_style(),
                                                AkashaTheme::pill_background(),
                                                AkashaTheme::pill_border(),
                                                FadeUp::new(0.6),
                                            ))
                                            .with_children(|parent| {
                                                // 呼吸状态点
                                                parent.spawn((
                                                    Node {
                                                        width: Val::Px(10.0),
                                                        height: Val::Px(10.0),
                                                        border_radius: BorderRadius::MAX,
                                ..Default::default()
                                                    },
                                                    BackgroundColor(theme.accent),
                                                    BreathingPulse::default(),
                                                    FadeUp::new(0.6),
                                                ));
                                                parent.spawn((
                                                    Text::new("记录正在共鸣"),
                                                    TextFont {
                                                        font_size: FontSize::Px(13.0),
                                                        font: FontSource::Handle(chinese_font.0.clone()),
                                ..Default::default()
                                                    },
                                                    TextColor(theme.paper_soft),
                                                ));
                                            });
                                    });

                                // ===== stage-foot：叙事面板 + 选择面板 =====
                                parent
                                    .spawn((
                                        Node {
                                            width: Val::Percent(100.0),
                                            height: Val::Percent(100.0),
                                            display: Display::Grid,
                                            grid_template_columns: vec![
                                                GridTrack::fr(1.18),
                                                GridTrack::fr(0.82),
                                            ],
                                            column_gap: Val::Px(14.0),
                                            ..Default::default()
                                        },
                                        BackgroundColor(Color::NONE),
                                    ))
                                    .with_children(|parent| {
                                        // ---- 叙事面板 ----
                                        parent
                                            .spawn((
                                                AkashaTheme::panel_style(),
                                                AkashaTheme::panel_background(),
                                                AkashaTheme::panel_border(),
                                                FadeUp::new(0.7),
                                            ))
                                            .with_children(|parent| {
                                                parent.spawn((
                                                    Text::new("显影"),
                                                    TextFont {
                                                        font_size: FontSize::Px(19.0),
                                                        weight: FontWeight::BOLD,
                                                        font: FontSource::Handle(chinese_font.0.clone()),
                                ..Default::default()
                                                    },
                                                    TextColor(theme.paper),
                                                    FadeUp::new(0.6),
                                                ));

                                                for (i, paragraph) in
                                                    MOCK_NARRATIVE.iter().enumerate()
                                                {
                                                    let mut fade = FadeUp::new(0.8);
                                                    fade.elapsed = -0.25 * i as f32; // 错峰出场
                                                    parent.spawn((
                                                        Text::new(*paragraph),
                                                        TextFont {
                                                            font_size: FontSize::Px(
                                                                AkashaTheme::body_font_size(),
                                                            ),
                                                            font: FontSource::Handle(chinese_font.0.clone()),
                                ..Default::default()
                                                        },
                                                        TextColor(theme.muted),
                                                        TextLayout::new(
                                                            Justify::Left,
                                                            LineBreak::WordBoundary,
                                                        ),
                                                        fade,
                                                    ));
                                                }
                                            });

                                        // ---- 选择面板 ----
                                        parent
                                            .spawn((
                                                AkashaTheme::panel_style(),
                                                AkashaTheme::panel_background(),
                                                AkashaTheme::panel_border(),
                                                FadeUp::new(0.7),
                                            ))
                                            .with_children(|parent| {
                                                parent.spawn((
                                                    Text::new("选择"),
                                                    TextFont {
                                                        font_size: FontSize::Px(19.0),
                                                        weight: FontWeight::BOLD,
                                                        font: FontSource::Handle(chinese_font.0.clone()),
                                ..Default::default()
                                                    },
                                                    TextColor(theme.paper),
                                                    FadeUp::new(0.6),
                                                ));

                                                for (i, (style, label)) in
                                                    MOCK_CHOICES.iter().enumerate()
                                                {
                                                    let (node, bg, border, text_color) = match *style
                                                    {
                                                        ChoiceButtonStyle::Primary => (
                                                            AkashaTheme::primary_button_style(),
                                                            AkashaTheme::primary_button_background(
                                                            ),
                                                            None,
                                                            AkashaTheme::primary_button_text(),
                                                        ),
                                                        ChoiceButtonStyle::Secondary => (
                                                            AkashaTheme::secondary_button_style(),
                                                            AkashaTheme::secondary_button_background(
                                                            ),
                                                            Some(
                                                                AkashaTheme::secondary_button_border(
                                                                ),
                                                            ),
                                                            AkashaTheme::secondary_button_text(),
                                                        ),
                                                    };

                                                    let mut entity = parent.spawn((
                                                        Button,
                                                        node,
                                                        bg,
                                                        text_color,
                                                        ChoiceButton { option_index: i },
                                                        FadeUp::new(0.6),
                                                    ));

                                                    if let Some(border) = border {
                                                        entity.insert(border);
                                                    }

                                                    entity.with_children(|parent| {
                                                        parent.spawn((
                                                            Text::new(*label),
                                                            TextFont {
                                                                font_size: FontSize::Px(
                                                                    AkashaTheme::button_font_size(
                                                                    ),
                                                                ),
                                                                weight: FontWeight::BOLD,
                                                                font: FontSource::Handle(chinese_font.0.clone()),
                                ..Default::default()
                                                            },
                                                            TextColor(text_color.0),
                                                        ));
                                                    });
                                                }
                                            });
                                    });
                            });
                    })
                    .id(),
            );
        });

    scene.root_entity = root_id;
}

/// 退出 `ActivePlay` 时销毁叙事场景。
pub fn despawn_narrative_scene(
    mut commands: Commands,
    mut scene: ResMut<NarrativeScene>,
) {
    clear_narrative_scene(&mut commands, &mut scene);
}

fn clear_narrative_scene(commands: &mut Commands, scene: &mut NarrativeScene) {
    if let Some(root) = scene.root_entity.take() {
        commands.entity(root).despawn();
    }
    scene.panel_entity = None;
    scene.text_entity = None;
    scene.background_entity = None;
    scene.choice_container_entity = None;
}
