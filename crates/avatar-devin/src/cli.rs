use std::path::PathBuf;
use std::process::Command;

#[derive(Clone, Debug)]
pub struct DevinCli {
    path: PathBuf,
    version: Option<String>,
}

impl DevinCli {
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    pub fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }
}

pub fn discover() -> Result<DevinCli, String> {
    let mut candidates = path_candidates();
    candidates.extend(install_candidates());
    candidates.dedup();

    for path in candidates {
        if !path.exists() {
            continue;
        }
        let version = avatar_core::proc::silent(&mut Command::new(&path))
            .arg("--version")
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
            .filter(|version| !version.is_empty());
        return Ok(DevinCli { path, version });
    }

    Err("Devin CLI не найден: установите Devin CLI и войдите в аккаунт".to_string())
}

fn path_candidates() -> Vec<PathBuf> {
    let locator = if cfg!(windows) { "where" } else { "which" };
    let output = match avatar_core::proc::silent(&mut Command::new(locator))
        .arg("devin")
        .output()
    {
        Ok(output) if output.status.success() => output,
        _ => return Vec::new(),
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect()
}

fn install_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        candidates.push(PathBuf::from(&local).join(r"devin\cli\bin\devin.exe"));
        candidates.push(PathBuf::from(&local).join(r"Programs\Devin\devin.exe"));
    }
    if let Ok(home) = std::env::var("HOME") {
        candidates.push(PathBuf::from(&home).join(".local/bin/devin"));
        candidates.push(PathBuf::from(&home).join(".local/share/devin/cli/bin/devin"));
    }
    candidates
}

pub fn authenticated() -> bool {
    std::env::var("APPDATA")
        .map(|appdata| {
            PathBuf::from(appdata)
                .join("devin")
                .join("credentials.toml")
                .exists()
        })
        .unwrap_or(false)
}
