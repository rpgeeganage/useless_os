use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Origin {
    Direct,
    OwnerChat,
    Guest,
    A2A,
    Acp,
    A2c,
    System,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Actor {
    Operator,
    Named(String),
    Development,
    Guest(String),
    System,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestContext {
    pub origin: Origin,
    pub actor: Actor,
    pub request_id: String,
    pub task_id: Option<String>,
    pub session_id: Option<String>,
    #[serde(default)]
    pub parent_request_id: Option<String>,
}

impl RequestContext {
    pub fn new(origin: Origin, actor: Actor) -> Self {
        Self {
            origin,
            actor,
            request_id: format!("req-{}", hex::encode(rand::random::<[u8; 8]>())),
            task_id: None,
            session_id: None,
            parent_request_id: None,
        }
    }

    pub fn with_parent(mut self, parent: impl Into<String>) -> Self {
        self.parent_request_id = Some(parent.into());
        self
    }

    pub fn direct() -> Self {
        Self::new(Origin::Direct, Actor::Operator)
    }

    pub fn with_ids(mut self, task_id: Option<String>, session_id: Option<String>) -> Self {
        self.task_id = task_id;
        self.session_id = session_id;
        self
    }

    pub fn remote_mind(&self) -> bool {
        matches!(self.origin, Origin::A2A | Origin::Acp)
    }

    pub fn remote_body(&self) -> bool {
        matches!(self.origin, Origin::A2c)
    }
}

impl Default for RequestContext {
    fn default() -> Self {
        Self::direct()
    }
}

pub fn parse_origin(raw: &str) -> Result<Origin, String> {
    match raw {
        "" | "direct" => Ok(Origin::Direct),
        "owner" | "owner_chat" | "chat" => Ok(Origin::OwnerChat),
        "guest" => Ok(Origin::Guest),
        "a2a" => Ok(Origin::A2A),
        "acp" => Ok(Origin::Acp),
        "a2c" => Ok(Origin::A2c),
        "system" => Ok(Origin::System),
        other => Err(format!("unknown origin {other}")),
    }
}
