//! Resolve backend-provided icon references for WebSocket UI clients.
//!
//! The browser/WebView renderer cannot load arbitrary files from the user's
//! icon theme, so the local service resolves the XDG reference once and sends
//! a small data URL in the snapshot. This is presentation cache data only;
//! routing identity continues to use `Node::icon_name` and `NodeIdentity`.

use base64::Engine;
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const MAX_ICON_BYTES: u64 = 256 * 1024;

struct IconIndex {
    files: HashMap<String, Vec<PathBuf>>,
}

static ICON_INDEX: OnceLock<IconIndex> = OnceLock::new();
static ICON_DATA_CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();

pub fn icon_data_url_with_parent(
    icon_name: Option<&str>,
    process_id: Option<u32>,
) -> Option<String> {
    icon_data_url(icon_name).or_else(|| {
        process_id
            .and_then(parent_process_binary)
            .and_then(|parent| icon_data_url(Some(&parent)))
    })
}

pub fn icon_data_url(icon_name: Option<&str>) -> Option<String> {
    let icon_name = icon_name?.trim();
    if icon_name.is_empty() {
        return None;
    }
    let cache = ICON_DATA_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(cached) = cache.lock().unwrap().get(icon_name) {
        return cached.clone();
    }
    let data_url = resolve_icon_path(icon_name).and_then(|path| encode_icon_file(&path));
    cache
        .lock()
        .unwrap()
        .insert(icon_name.to_owned(), data_url.clone());
    data_url
}

#[cfg(target_os = "linux")]
fn parent_process_binary(process_id: u32) -> Option<String> {
    let status = fs::read_to_string(format!("/proc/{process_id}/status")).ok()?;
    let parent_id = status.lines().find_map(|line| {
        line.strip_prefix("PPid:")
            .and_then(|value| value.trim().parse::<u32>().ok())
    })?;
    if parent_id <= 1 {
        return None;
    }
    if let Ok(exe) = fs::read_link(format!("/proc/{parent_id}/exe")) {
        if let Some(stem) = exe.file_stem().and_then(|stem| stem.to_str()) {
            let stem = stem.trim_end_matches(" (deleted)").trim();
            if !stem.is_empty() {
                return Some(stem.to_owned());
            }
        }
    }
    let comm = fs::read_to_string(format!("/proc/{parent_id}/comm")).ok()?;
    let comm = comm.trim();
    (!comm.is_empty()).then(|| comm.to_owned())
}

#[cfg(not(target_os = "linux"))]
fn parent_process_binary(_process_id: u32) -> Option<String> {
    None
}

fn encode_icon_file(path: &Path) -> Option<String> {
    let metadata = fs::metadata(path).ok()?;
    if metadata.len() > MAX_ICON_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let mime = match path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("svg") => "image/svg+xml",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        _ => "image/png",
    };
    Some(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

fn resolve_icon_path(icon_name: &str) -> Option<PathBuf> {
    let direct = Path::new(icon_name);
    if direct.is_file() && supported_icon_extension(direct) {
        return Some(direct.to_owned());
    }

    let index = ICON_INDEX.get_or_init(build_icon_index);
    let key = icon_name
        .rsplit_once('/')
        .map_or(icon_name, |(_, name)| name);
    let key = Path::new(key)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(key)
        .to_ascii_lowercase();
    let mut key = key;
    loop {
        if let Some(path) = index
            .files
            .get(&key)
            .and_then(|paths| paths.first())
            .or_else(|| {
                index
                    .files
                    .get(&format!("{key}-symbolic"))
                    .and_then(|paths| paths.first())
            })
        {
            return Some(path.clone());
        }
        let separator = key.rfind('-')?;
        key.truncate(separator);
    }
}

fn build_icon_index() -> IconIndex {
    let mut files = HashMap::<String, Vec<PathBuf>>::new();
    for root in icon_roots() {
        index_icon_directory(&root, 0, &mut files);
    }
    let preferred_theme = current_icon_theme();
    for paths in files.values_mut() {
        paths.sort_by_key(|path| icon_path_score(path, preferred_theme.as_deref()));
        paths.dedup();
    }
    IconIndex { files }
}

fn icon_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let data_home = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    if let Some(data_home) = data_home {
        roots.push(data_home.join("icons"));
        roots.push(data_home.join("pixmaps"));
    }

    let data_dirs = env::var_os("XDG_DATA_DIRS")
        .map(|dirs| env::split_paths(&dirs).collect::<Vec<_>>())
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| {
            vec![
                PathBuf::from("/usr/local/share"),
                PathBuf::from("/usr/share"),
            ]
        });
    for data_dir in data_dirs {
        roots.push(data_dir.join("icons"));
        roots.push(data_dir.join("pixmaps"));
    }
    if let Some(home) = env::var_os("HOME") {
        roots.push(PathBuf::from(home).join(".icons"));
    }
    roots.push(PathBuf::from("/usr/share/pixmaps"));
    roots
}

fn index_icon_directory(directory: &Path, depth: usize, files: &mut HashMap<String, Vec<PathBuf>>) {
    if depth > 5 {
        return;
    }
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            index_icon_directory(&path, depth + 1, files);
            continue;
        }
        if !file_type.is_file() || !supported_icon_extension(&path) {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        files
            .entry(stem.to_ascii_lowercase())
            .or_default()
            .push(path);
    }
}

fn supported_icon_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "svg" | "png" | "jpg" | "jpeg"
            )
        })
}

fn current_icon_theme() -> Option<String> {
    if let Some(theme) = env::var_os("XDG_ICON_THEME").and_then(|theme| theme.into_string().ok()) {
        let theme = theme.trim().to_owned();
        if !theme.is_empty() {
            return Some(theme);
        }
    }

    let home = env::var_os("HOME").map(PathBuf::from)?;
    let settings = [
        home.join(".config/gtk-4.0/settings.ini"),
        home.join(".config/gtk-3.0/settings.ini"),
        home.join(".config/kdeglobals"),
    ];
    for path in settings {
        let Ok(contents) = fs::read_to_string(path) else {
            continue;
        };
        let mut in_icons_section = false;
        for line in contents.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                in_icons_section = line.eq_ignore_ascii_case("[icons]");
            }
            let key = if in_icons_section {
                "Name"
            } else {
                "gtk-icon-theme-name"
            };
            let Some((candidate_key, value)) = line.split_once('=') else {
                continue;
            };
            if candidate_key.trim().eq_ignore_ascii_case(key) {
                let value = value.trim().trim_matches('"');
                if !value.is_empty() {
                    return Some(value.to_owned());
                }
            }
        }
    }
    None
}

fn icon_path_score(path: &Path, preferred_theme: Option<&str>) -> (u8, u8, u32, u8, String) {
    let theme_rank = path
        .components()
        .collect::<Vec<_>>()
        .windows(2)
        .find_map(|components| {
            (components[0].as_os_str() == "icons")
                .then(|| components[1].as_os_str().to_string_lossy().into_owned())
        })
        .map_or(2, |theme| {
            if preferred_theme == Some(theme.as_str()) {
                0
            } else if theme == "hicolor" {
                1
            } else {
                2
            }
        });
    let size_rank = path
        .components()
        .find_map(|component| parse_icon_size(component.as_os_str().to_string_lossy().as_ref()));
    let (scalable_rank, size_distance, size) = match size_rank {
        Some(0) => (0, 0, 0),
        Some(size) => (1, size.abs_diff(32), size),
        None => (2, u32::MAX, u32::MAX),
    };
    let format_rank = match path.extension().and_then(|extension| extension.to_str()) {
        Some(extension) if extension.eq_ignore_ascii_case("svg") => 0,
        Some(extension) if extension.eq_ignore_ascii_case("png") => 1,
        _ => 2,
    };
    (
        theme_rank,
        scalable_rank,
        size_distance.min(size),
        format_rank,
        path.to_string_lossy().into_owned(),
    )
}

fn parse_icon_size(component: &str) -> Option<u32> {
    if component.eq_ignore_ascii_case("scalable") {
        return Some(0);
    }
    let (width, height) = component.split_once('x')?;
    let width = width.parse::<u32>().ok()?;
    let height = height.parse::<u32>().ok()?;
    (width == height).then_some(width)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_image_file_becomes_a_data_url() {
        let directory =
            std::env::temp_dir().join(format!("qpwgraph-icon-test-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("test.png");
        std::fs::write(&path, [1_u8, 2, 3]).unwrap();
        let encoded = icon_data_url(path.to_str()).unwrap();
        assert!(encoded.starts_with("data:image/png;base64,"));
        let _ = std::fs::remove_dir_all(directory);
    }
}
