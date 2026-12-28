//! Public descriptions deliberately omit the object list and storage paths.
//! The client chooses its own active branch. It cannot change a different
//! user's working version by switching.
use super::*;

pub(super) const MAX_BRANCHES: usize = 2048;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Branch {
    pub id: u64,
    pub parent: Option<u64>,
    pub origin: u64,
    pub reason: String,
    pub created: chrono::DateTime<chrono::Utc>,
    pub author: String,
    pub head: u64,
    pub generation: u64,
}
impl Branch {
    pub(super) fn valid(&self) -> bool {
        self.id < MAX_BRANCHES as u64
            && self.head > 0
            && self.head < u64::MAX
            && self.generation > 0
            && line(&self.reason, MAX_MESSAGE)
            && line(&self.author, 96)
            && if self.id == 0 {
                self.parent.is_none() && self.origin == 0
            } else {
                self.parent.is_some_and(|p| p < self.id) && self.origin > 0
            }
    }
    pub fn label(&self) -> String {
        if self.id == 0 {
            format!("Главная  ·  {}", self.reason)
        } else {
            format!("Ветка №{}  ·  {}", self.id, self.reason)
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum EditBranch {
    Child {
        parent: u64,
        base: u64,
        reason: String,
    },
    Comment {
        id: u64,
        generation: u64,
        reason: String,
    },
}
