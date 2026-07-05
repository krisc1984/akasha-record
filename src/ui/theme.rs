//! 暗金主题 — 色彩系统

use bevy::color::{Alpha, Mix};
use bevy::prelude::*;

/// 暗金主题色板（对应 HTML 设计稿的 CSS 变量）
#[derive(Resource, Clone, Debug, Reflect)]
pub struct AkashaTheme {
    pub bg: Color,
    pub bg_soft: Color,
    pub panel: Color,
    pub paper: Color,
    pub paper_soft: Color,
    pub ink: Color,
    pub muted: Color,
    pub line: Color,
    pub line_strong: Color,
    pub accent: Color,
    pub accent_2: Color,
}

impl Default for AkashaTheme {
    fn default() -> Self {
        Self {
            bg: Color::srgb(0.027, 0.067, 0.125),
            bg_soft: Color::srgb(0.051, 0.102, 0.173),
            panel: Color::srgb(0.035, 0.071, 0.141).with_alpha(0.84),
            paper: Color::srgb(0.937, 0.886, 0.749),
            paper_soft: Color::srgb(0.863, 0.780, 0.616),
            ink: Color::srgb(0.965, 0.925, 0.855),
            muted: Color::srgb(0.765, 0.804, 0.867),
            line: Color::srgb(0.816, 0.722, 0.549).with_alpha(0.26),
            line_strong: Color::srgb(0.863, 0.769, 0.604).with_alpha(0.56),
            accent: Color::srgb(0.843, 0.733, 0.525),
            accent_2: Color::srgb(0.478, 0.631, 0.851),
        }
    }
}

impl AkashaTheme {
    /// 全屏根节点：使用像素尺寸匹配窗口，避免百分比在顶层无父级尺寸时解析为 0。
    pub fn root_style() -> Node {
        Node {
            width: Val::Px(1280.0),
            height: Val::Px(720.0),
            display: Display::Flex,
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..Default::default()
        }
    }

    /// 外框 hero-stage：30px 圆角、暖金半透明边框、深色渐变填充
    pub fn hero_style() -> Node {
        Node {
            width: Val::Percent(92.0),
            height: Val::Percent(88.0),
            padding: UiRect::all(Val::Px(16.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::new(
                Val::Px(30.0),
                Val::Px(30.0),
                Val::Px(30.0),
                Val::Px(30.0),
            ),
            display: Display::Flex,
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(14.0),
            ..Default::default()
        }
    }

    pub fn hero_background() -> BackgroundColor {
        BackgroundColor(
            Color::srgb(0.059, 0.110, 0.192)
                .mix(&Color::srgb(0.024, 0.051, 0.094), 0.5)
                .with_alpha(0.96),
        )
    }

    pub fn hero_border() -> BorderColor {
        BorderColor::all(Color::srgb(0.835, 0.745, 0.588).with_alpha(0.32))
    }

    /// 内框（模拟 hero-stage::before 的双层描边）
    pub fn inner_frame_style() -> Node {
        Node {
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            padding: UiRect::all(Val::Px(16.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::new(
                Val::Px(24.0),
                Val::Px(24.0),
                Val::Px(24.0),
                Val::Px(24.0),
            ),
            display: Display::Flex,
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(14.0),
            ..Default::default()
        }
    }

    pub fn inner_frame_border() -> BorderColor {
        BorderColor::all(Color::srgb(0.851, 0.749, 0.549).with_alpha(0.20))
    }

    /// 标准面板：22px 圆角、半透明深蓝填充、暖金 hairline
    pub fn panel_style() -> Node {
        Node {
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            padding: UiRect::all(Val::Px(18.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::new(
                Val::Px(22.0),
                Val::Px(22.0),
                Val::Px(22.0),
                Val::Px(22.0),
            ),
            display: Display::Flex,
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(10.0),
            ..Default::default()
        }
    }

    pub fn panel_background() -> BackgroundColor {
        BackgroundColor(Self::default().panel)
    }

    pub fn panel_border() -> BorderColor {
        BorderColor::all(Self::default().line)
    }

    /// 小胶囊标签（eyebrow / stage-status）
    pub fn pill_style() -> Node {
        Node {
            padding: UiRect::px(14.0, 14.0, 10.0, 10.0),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::MAX,
            display: Display::Flex,
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: Val::Px(8.0),
            ..Default::default()
        }
    }

    pub fn pill_background() -> BackgroundColor {
        BackgroundColor(Color::srgb(0.031, 0.071, 0.125).with_alpha(0.70))
    }

    pub fn pill_border() -> BorderColor {
        BorderColor::all(Color::srgb(0.847, 0.765, 0.604).with_alpha(0.20))
    }

    /// 主按钮样式（.btn-primary）：深色文字 + 金渐变
    pub fn primary_button_style() -> Node {
        Node {
            padding: UiRect::axes(Val::Px(22.0), Val::Px(14.0)),
            border_radius: BorderRadius::MAX,
            display: Display::Flex,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..Default::default()
        }
    }

    pub fn primary_button_background() -> BackgroundColor {
        BackgroundColor(Color::srgb(0.941, 0.875, 0.761))
    }

    pub fn primary_button_text() -> TextColor {
        TextColor(Color::srgb(0.051, 0.090, 0.153))
    }

    /// 次按钮样式（.btn-secondary）：透明底 + 暖金边框
    pub fn secondary_button_style() -> Node {
        Node {
            padding: UiRect::axes(Val::Px(22.0), Val::Px(14.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::MAX,
            display: Display::Flex,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..Default::default()
        }
    }

    pub fn secondary_button_background() -> BackgroundColor {
        BackgroundColor(Color::srgb(0.059, 0.102, 0.173).with_alpha(0.80))
    }

    pub fn secondary_button_border() -> BorderColor {
        BorderColor::all(Self::default().line_strong)
    }

    pub fn secondary_button_text() -> TextColor {
        TextColor(Self::default().ink)
    }

    pub fn ink_text() -> TextColor {
        TextColor(Self::default().ink)
    }

    pub fn muted_text() -> TextColor {
        TextColor(Self::default().muted)
    }

    pub fn paper_text() -> TextColor {
        TextColor(Self::default().paper)
    }

    pub fn heading_font_size() -> f32 {
        36.0
    }

    pub fn body_font_size() -> f32 {
        16.0
    }

    pub fn eyebrow_font_size() -> f32 {
        12.0
    }

    pub fn button_font_size() -> f32 {
        14.0
    }
}
