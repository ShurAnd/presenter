use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub enum Screen {
    #[default]
    Background,
    Clock,
    Timer,
}
