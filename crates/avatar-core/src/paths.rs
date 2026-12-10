use std::path::PathBuf;

pub fn base_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        return PathBuf::from(appdata).join("devatar");
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".devatar");
    }
    PathBuf::from(".devatar")
}

pub fn mailbox_dir() -> PathBuf {
    base_dir().join("mailbox")
}

pub fn config_path() -> PathBuf {
    base_dir().join("config.json")
}

pub fn state_path() -> PathBuf {
    base_dir().join("avatar_state.json")
}
