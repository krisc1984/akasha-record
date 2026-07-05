//! 选择面板 UI
//!
//! Phase 1 仅定义视觉样式与按钮标记组件，真实点击事件留待后续对接。

use bevy::prelude::*;

/// 选择按钮的视觉风格。
#[derive(Clone, Copy, Debug, Default, Reflect, PartialEq, Eq)]
pub enum ChoiceButtonStyle {
    /// 主按钮：深色文字 + 金渐变
    #[default]
    Primary,
    /// 次按钮：透明底 + 暖金边框
    Secondary,
}

/// 挂接在选择按钮实体上的标记组件。
#[derive(Component, Clone, Debug, Reflect)]
pub struct ChoiceButton {
    /// 选项在 `ChoicePresentation.options` 中的索引
    pub option_index: usize,
}
