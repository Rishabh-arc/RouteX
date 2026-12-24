//! App path identity, matching internal/apppath.

use crate::jsvalue;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rules {
    Windows,
    Linux,
}

fn is_version(text: &str) -> bool {
    let mut parts = text.split('.');
    let Some(first) = parts.next() else {
        return false;
    };
    if first.is_empty() || !first.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let mut groups = 0;
    for part in parts {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        groups += 1;
    }
    groups > 0
}

fn version_folder(segment: &str, rules: Rules) -> Option<(String, String)> {
    if let Some(prefix) = segment
        .get(0..4)
        .filter(|prefix| prefix.eq_ignore_ascii_case("app-"))
        && is_version(&segment[4..])
    {
        return Some((prefix.to_string(), String::new()));
    }
    if segment.len() >= 2
        && matches!(segment.as_bytes()[0], b'v' | b'V')
        && is_version(&segment[1..])
    {
        return Some((segment[..1].to_string(), String::new()));
    }
    if is_version(segment) {
        return Some((String::new(), String::new()));
    }
    if rules != Rules::Windows {
        return None;
    }
    let underscore = segment.find('_')?;
    if underscore == 0 {
        return None;
    }
    let (name, rest) = segment.split_at(underscore);
    let after = &rest[1..];
    let mut end = 0usize;
    for b in after.bytes() {
        if b.is_ascii_digit() || b == b'.' {
            end += 1;
        } else {
            break;
        }
    }
    let version = &after[..end];
    if !is_version(version) {
        return None;
    }
    let suffix = &after[end..];
    let tail = suffix.strip_prefix('_')?;
    let split = tail.find("__")?;
    let arch = &tail[..split];
    let publisher = &tail[split + 2..];
    if publisher.is_empty() || publisher.contains('_') {
        return None;
    }
    if !["x64", "x86", "arm64", "arm", "neutral"]
        .iter()
        .any(|a| arch.eq_ignore_ascii_case(a))
    {
        return None;
    }
    Some((format!("{name}_"), suffix.to_string()))
}

pub fn normalize(path: &str, rules: Rules) -> String {
    let separator = match rules {
        Rules::Windows => '\\',
        Rules::Linux => '/',
    };
    let segments: Vec<&str> = path.split(separator).collect();
    let mut out = Vec::with_capacity(segments.len());
    for (i, segment) in segments.iter().enumerate() {
        let variable = i + 1 < segments.len();
        if variable && let Some((before, after)) = version_folder(segment, rules) {
            out.push(format!("{before}*{after}"));
            continue;
        }
        out.push((*segment).to_string());
    }
    let joined = out.join(&separator.to_string());
    match rules {
        Rules::Windows => jsvalue::lower(&joined),
        Rules::Linux => joined,
    }
}

pub fn app_key_with(path: &str, rules: Rules) -> String {
    if path.is_empty() {
        return "unknown".to_string();
    }
    normalize(path, rules)
}

pub fn app_key(path: &str) -> String {
    app_key_with(path, Rules::Windows)
}

/// Case-insensitive, version-folder-normalized path equality on Windows.
pub fn same_app_path(a: &str, b: &str) -> bool {
    normalize(a, Rules::Windows) == normalize(b, Rules::Windows)
}
