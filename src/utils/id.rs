//! EntityId — 实体 ID 工具

use bevy::prelude::*;

/// 实体 ID 包装器（提供更多元数据和序列化能力）
///
/// 注意：`Entity` 本身没有实现 `Default`，因此这里也不给 `EntityId` 派生
/// `Default`。需要占位值时使用 `EntityId(Entity::PLACEHOLDER)`。
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect)]
pub struct EntityId(pub Entity);

impl Default for EntityId {
    fn default() -> Self {
        Self(Entity::PLACEHOLDER)
    }
}

impl EntityId {
    pub fn new(entity: Entity) -> Self {
        Self(entity)
    }

    pub fn inner(&self) -> Entity {
        self.0
    }

    pub fn is_placeholder(&self) -> bool {
        self.0 == Entity::PLACEHOLDER
    }
}

impl From<Entity> for EntityId {
    fn from(entity: Entity) -> Self {
        Self(entity)
    }
}

impl From<EntityId> for Entity {
    fn from(id: EntityId) -> Self {
        id.0
    }
}
