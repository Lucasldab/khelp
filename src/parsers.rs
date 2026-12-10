use crate::registry::Tool;

#[derive(Debug, Clone)]
pub struct Bind {
    pub section: String,
    pub key: String,
    pub action: String,
}

pub fn parse(tool: &Tool) -> Vec<Bind> {
    let path = tool.expanded_path();
    let raw = std::fs::read_to_string(&path).unwrap_or_default();
    let section = tool_section(tool);
    let mut out = match tool.parser.as_str() {
        "hypr_bind" => parse_hypr(&raw),
        "ncmpcpp" => parse_ncmpcpp(&raw),
        "imv_ini" => parse_ini(&raw, "binds"),
        "aerc" => parse_aerc(&raw),
        "kitty" => parse_kitty(&raw),
        "mpv_input" => parse_mpv(&raw, &section),
        "nvim_lua" => parse_nvim(&raw),
        "yazi_toml" => parse_yazi(&raw),
        "hyprctl" => parse_hyprctl(&hyprctl_binds(), &section),
        "tmux_conf" => parse_tmux(&raw, &section),
        "qute_py" => parse_qute(&raw, &section),
        "zsh" => parse_zsh(&raw, &section),
        "rmpc_ron" => parse_rmpc(&raw),
        "usage_comment" => {
            let name = path.file_stem().and_then(|n| n.to_str()).unwrap_or("");
            parse_usage_comment(&raw, name, &section)
        }
        _ => vec![],
    };
    // Every parser can be topped up by hand: static_binds cover what the file
    // cannot say (built-in keys, notes), and are the whole list for `static`.
    out.extend(parse_static(tool));
    out
}

fn strip(s: &str) -> String {
    s.trim().to_string()
}

fn parse_hypr(raw: &str) -> Vec<Bind> {
    let mut out = vec![];
    let mut section = String::from("binds");
    let mut desc: Option<String> = None;
    for line in raw.lines() {
        let t = line.trim();
        if t.starts_with("###") {
            let cleaned = t.trim_matches('#').trim();
            if !cleaned.is_empty() {
                section = cleaned.to_lowercase();
            }
            desc = None;
            continue;
        }
        if t.starts_with('#') {
            desc = Some(t.trim_start_matches('#').trim().to_string());
            continue;
        }
        if t.is_empty() {
            desc = None;
            continue;
        }
        if !(t.starts_with("bind") && t.contains('=')) {
            continue;
        }
        let body = t.split_once('=').map_or("", |(_, v)| v).trim();
        let parts: Vec<&str> = body.splitn(4, ',').map(|s| s.trim()).collect();
        if parts.len() < 3 {
            continue;
        }
        let mods = parts[0].replace("$mainMod", "Super").replace(' ', "+");
        let mut key = parts[1].to_string();
        if key == "mouse:272" {
            key = "LMB".into();
        } else if key == "mouse:273" {
            key = "RMB".into();
        }
        let action = parts[2];
        let arg = parts.get(3).copied().unwrap_or("");
        let chord = if mods.is_empty() {
            key.clone()
        } else {
            format!("{mods}+{key}")
        };
        let label = desc.clone().unwrap_or_else(|| match action {
            "workspace" => format!("workspace {arg}"),
            "movetoworkspace" | "movetoworkspacesilent" => format!("send→ws {arg}"),
            "togglespecialworkspace" => format!("scratch ({arg})"),
            "movefocus" => format!("focus {}", dir(arg)),
            "movewindow" if matches!(arg, "l" | "r" | "u" | "d") => {
                format!("move win {}", dir(arg))
            }
            _ => {
                if arg.is_empty() {
                    action.into()
                } else {
                    format!("{action} {arg}")
                }
            }
        });
        out.push(Bind {
            section: section.clone(),
            key: chord,
            action: label.replace("exec ", ""),
        });
        desc = None;
    }
    out
}

fn dir(d: &str) -> &'static str {
    match d {
        "l" => "left",
        "r" => "right",
        "u" => "up",
        _ => "down",
    }
}

fn parse_ncmpcpp(raw: &str) -> Vec<Bind> {
    let mut out = vec![];
    let mut section = String::from("binds");
    let mut iter = raw.lines().peekable();
    while let Some(line) = iter.next() {
        let t = line.trim();
        if t.starts_with("#####") {
            section = t.trim_matches('#').trim().to_lowercase();
            continue;
        }
        if !t.starts_with("def_key") {
            continue;
        }
        let key = t.split('"').nth(1).unwrap_or("").to_string();
        let mut actions = vec![];
        while let Some(peek) = iter.peek() {
            let pt = peek.trim_start();
            if peek.starts_with(' ') || peek.starts_with('\t') {
                if !pt.is_empty() {
                    actions.push(pt.to_string());
                }
                iter.next();
            } else {
                break;
            }
        }
        if !actions.is_empty() {
            out.push(Bind {
                section: section.clone(),
                key,
                action: actions.join(", "),
            });
        }
    }
    out
}

fn parse_ini(raw: &str, want_section: &str) -> Vec<Bind> {
    let mut out = vec![];
    let mut in_sec = false;
    for line in raw.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            in_sec = &t[1..t.len() - 1] == want_section;
            continue;
        }
        if !in_sec || t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            out.push(Bind {
                section: want_section.into(),
                key: strip(k),
                action: strip(v),
            });
        }
    }
    out
}

fn parse_aerc(raw: &str) -> Vec<Bind> {
    let mut out = vec![];
    let mut section = String::from("global");
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if t.starts_with('[') && t.ends_with(']') {
            section = t[1..t.len() - 1].to_string();
            continue;
        }
        if let Some(eq) = t.find('=') {
            let key = strip(&t[..eq]);
            let rest = &t[eq + 1..];
            // aerc allows trailing "# comment" on bind lines; prefer it as the description
            let (cmd, desc) = match rest.find(" # ") {
                Some(i) => (&rest[..i], rest[i + 3..].trim()),
                None => (rest, ""),
            };
            let action = if desc.is_empty() {
                let mut act = strip(cmd);
                act = act.replace("<Enter>", "");
                if let Some(s) = act.strip_prefix(':') {
                    act = s.into();
                }
                act
            } else {
                desc.to_string()
            };
            out.push(Bind {
                section: section.clone(),
                key,
                action,
            });
        }
    }
    out
}

fn parse_kitty(raw: &str) -> Vec<Bind> {
    raw.lines()
        .filter_map(|l| {
            let t = l.trim();
            if !t.starts_with("map ") {
                return None;
            }
            let rest = &t[4..];
            let mut parts = rest.splitn(2, char::is_whitespace);
            let key = parts.next()?.to_string();
            let action = parts.next()?.trim().to_string();
            Some(Bind {
                section: "binds".into(),
                key,
                action,
            })
        })
        .collect()
}

fn parse_mpv(raw: &str, section: &str) -> Vec<Bind> {
    let mut out = vec![];
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let (head, comment) = split_comment(t);
        let mut parts = head.splitn(2, char::is_whitespace);
        let key = match parts.next() {
            Some(k) if !k.is_empty() => mpv_key(k),
            _ => continue,
        };
        let action = parts.next().unwrap_or("").trim();
        if action.is_empty() || action == "ignore" {
            continue;
        }
        out.push(Bind {
            section: section.to_string(),
            key,
            action: comment.unwrap_or(action).to_string(),
        });
    }
    out
}

/// `g-g` and `]-c` are key sequences; show them as typed (`gg`, `]c`).
fn mpv_key(k: &str) -> String {
    let parts: Vec<&str> = k.split('-').collect();
    if parts.len() > 1 && parts.iter().all(|p| p.chars().count() == 1) {
        parts.concat()
    } else {
        k.to_string()
    }
}

fn parse_nvim(raw: &str) -> Vec<Bind> {
    let mut out = vec![];
    for line in raw.lines() {
        let t = line.trim();
        if !t.starts_with("vim.keymap.set") {
            continue;
        }
        let Some(open) = t.find('(') else {
            continue;
        };
        let rest = &t[open + 1..];
        let (mode, after_mode) = take_arg(rest);
        let (lhs, after_lhs) = take_arg(after_mode);
        let (rhs, _after_rhs) = take_arg(after_lhs);
        if lhs.is_empty() {
            continue;
        }
        let m = mode
            .trim_matches(|c: char| {
                c == '"' || c == '{' || c == '}' || c == '\'' || c.is_whitespace()
            })
            .replace(['"', ' '], "");
        let m_short = m.replace(',', "/");
        let action = rhs.trim_matches('"').trim().to_string();
        let key = lhs.trim_matches('"').to_string();
        let section = if m_short.is_empty() {
            "binds".into()
        } else {
            m_short
        };
        out.push(Bind {
            section,
            key,
            action,
        });
    }
    out
}

// Extract the first comma-separated argument from a Lua arg list, respecting
// quoted strings and nested {}/() brackets. Returns (arg, remainder).
fn take_arg(s: &str) -> (String, &str) {
    let bytes = s.as_bytes();
    let mut depth_brace = 0i32;
    let mut depth_paren = 0i32;
    let mut in_str: Option<u8> = None;
    let mut esc = false;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if esc {
            esc = false;
            i += 1;
            continue;
        }
        match in_str {
            Some(q) => {
                if c == b'\\' {
                    esc = true;
                } else if c == q {
                    in_str = None;
                }
            }
            None => match c {
                b'"' | b'\'' => in_str = Some(c),
                b'{' => depth_brace += 1,
                b'}' => depth_brace -= 1,
                b'(' => depth_paren += 1,
                b')' => {
                    if depth_paren == 0 {
                        return (s[..i].trim().to_string(), &s[i..]);
                    }
                    depth_paren -= 1;
                }
                b',' if depth_brace == 0 && depth_paren == 0 => {
                    return (s[..i].trim().to_string(), &s[i + 1..]);
                }
                _ => {}
            },
        }
        i += 1;
    }
    (s.trim().to_string(), "")
}

fn parse_yazi(raw: &str) -> Vec<Bind> {
    let Ok(parsed) = toml::from_str::<toml::Value>(raw) else {
        return vec![];
    };
    let mut out = vec![];
    // Collect arrays-of-tables under common sections: mgr.{,prepend_,append_}keymap
    let candidates = [
        ("mgr", "keymap"),
        ("mgr", "prepend_keymap"),
        ("mgr", "append_keymap"),
        ("manager", "keymap"),
        ("manager", "prepend_keymap"),
        ("manager", "append_keymap"),
        ("input", "keymap"),
        ("input", "prepend_keymap"),
    ];
    for (top, arr) in candidates {
        let Some(t) = parsed
            .get(top)
            .and_then(|v| v.get(arr))
            .and_then(|v| v.as_array())
        else {
            continue;
        };
        for entry in t {
            let on = entry
                .get("on")
                .and_then(|v| v.as_str())
                .or_else(|| {
                    entry
                        .get("on")
                        .and_then(|v| v.as_array())
                        .and_then(|a| a.first())
                        .and_then(|v| v.as_str())
                })
                .unwrap_or("");
            if on.is_empty() {
                continue;
            }
            let desc = entry
                .get("desc")
                .and_then(|v| v.as_str())
                .unwrap_or_else(|| entry.get("run").and_then(|v| v.as_str()).unwrap_or(""));
            out.push(Bind {
                section: format!("{top}.{arr}"),
                key: on.into(),
                action: desc.into(),
            });
        }
    }
    out
}

fn parse_static(tool: &Tool) -> Vec<Bind> {
    let section = tool_section(tool);
    tool.static_binds
        .iter()
        .flatten()
        .filter(|r| r.len() >= 2)
        .map(|r| Bind {
            section: section.clone(),
            key: r[0].clone(),
            action: r[1].clone(),
        })
        .collect()
}

fn tool_section(tool: &Tool) -> String {
    tool.section.clone().unwrap_or_else(|| "binds".into())
}

/// Live binds from the running Hyprland. Empty outside a Hyprland session.
fn hyprctl_binds() -> String {
    std::process::Command::new("hyprctl")
        .args(["binds", "-j"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

/// Only binds that carry a `description` are listed: the description is the
/// opt-in, so families like the workspace keys can stay a single static row.
fn parse_hyprctl(json: &str, section: &str) -> Vec<Bind> {
    #[derive(serde::Deserialize)]
    struct Raw {
        modmask: u32,
        key: String,
        #[serde(default)]
        submap: String,
        #[serde(default)]
        description: String,
    }
    let Ok(raw) = serde_json::from_str::<Vec<Raw>>(json) else {
        return vec![];
    };
    raw.into_iter()
        .filter(|b| !b.description.is_empty())
        .map(|b| Bind {
            section: if b.submap.is_empty() {
                section.to_string()
            } else {
                format!("{section} ({})", b.submap)
            },
            key: hypr_chord(b.modmask, &b.key),
            action: b.description,
        })
        .collect()
}

fn hypr_chord(modmask: u32, key: &str) -> String {
    const MODS: [(u32, &str); 4] = [(64, "SUPER"), (4, "CTRL"), (8, "ALT"), (1, "SHIFT")];
    let key = match key {
        "slash" => "/",
        "mouse:272" => "LMB",
        "mouse:273" => "RMB",
        "mouse_down" => "scroll down",
        "mouse_up" => "scroll up",
        k => k,
    };
    MODS.iter()
        .filter(|(bit, _)| modmask & bit != 0)
        .map(|(_, name)| *name)
        .chain([key])
        .collect::<Vec<_>>()
        .join(" + ")
}

/// Code and trailing `# comment` of a shell/python/conf line. A `#` inside
/// quotes, or glued to the previous word (`#{pane_id}`), is not a comment.
fn split_comment(line: &str) -> (&str, Option<&str>) {
    let mut quote: Option<char> = None;
    let mut prev = ' ';
    for (i, c) in line.char_indices() {
        match quote {
            Some(q) if c == q && prev != '\\' => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '#' && prev.is_whitespace() => {
                let comment = line[i + 1..].trim();
                let comment = (!comment.is_empty()).then_some(comment);
                return (line[..i].trim_end(), comment);
            }
            None => {}
        }
        prev = c;
    }
    (line.trim_end(), None)
}

/// Shell-style words: quotes group and are removed, backslash escapes.
fn shell_words(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut started = false;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match quote {
            Some(q) if c == q => quote = None,
            Some('"') if c == '\\' => cur.extend(chars.next()),
            Some(_) => cur.push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                started = true;
            }
            None if c == '\\' => {
                cur.extend(chars.next());
                started = true;
            }
            None if c.is_whitespace() => {
                if started {
                    out.push(std::mem::take(&mut cur));
                    started = false;
                }
            }
            None => {
                cur.push(c);
                started = true;
            }
        }
    }
    if started {
        out.push(cur);
    }
    out
}

/// `bind -N "note" key ...`: the note is tmux's own description (it also
/// shows in `prefix ?`), so only noted binds are listed.
fn parse_tmux(raw: &str, section: &str) -> Vec<Bind> {
    let mut out = vec![];
    for line in raw.lines() {
        let t = line.trim();
        if !(t.starts_with("bind ") || t.starts_with("bind-key ")) {
            continue;
        }
        let words = shell_words(t);
        let mut note = None;
        let mut table = "prefix".to_string();
        let mut i = 1;
        while i < words.len() && words[i].starts_with('-') && words[i].len() > 1 {
            match words[i].as_str() {
                "-N" => {
                    note = words.get(i + 1).cloned();
                    i += 1;
                }
                "-T" => {
                    table = words.get(i + 1).cloned().unwrap_or_default();
                    i += 1;
                }
                "-n" => table = "root".into(),
                _ => {}
            }
            i += 1;
        }
        let (Some(note), Some(key)) = (note, words.get(i)) else {
            continue;
        };
        let key = match key.as_str() {
            "MouseDragEnd1Pane" => "mouse drag",
            "DoubleClick1Pane" => "double-click",
            "TripleClick1Pane" => "triple-click",
            k => k,
        };
        let key = match table.as_str() {
            "prefix" => format!("prefix + {key}"),
            "root" => key.to_string(),
            t if t.starts_with("copy-mode") => format!("{key} (copy mode)"),
            t => format!("{key} ({t})"),
        };
        out.push(Bind {
            section: section.to_string(),
            key,
            action: note,
        });
    }
    out
}

/// `config.bind("key", "command"[, mode="insert"])  # description`
fn parse_qute(raw: &str, section: &str) -> Vec<Bind> {
    let mut out = vec![];
    for line in raw.lines() {
        let t = line.trim();
        let Some(args) = t.strip_prefix("config.bind(") else {
            continue;
        };
        let (code, Some(desc)) = split_comment(args) else {
            continue;
        };
        // The string literals, in order: key, command, then mode= if given.
        let lits = string_literals(code);
        let Some(key) = lits.first() else {
            continue;
        };
        let mode = code.contains("mode=").then(|| lits.last()).flatten();
        let key = match mode {
            Some(m) if m != "normal" => format!("{key} ({m})"),
            _ => key.clone(),
        };
        out.push(Bind {
            section: section.to_string(),
            key,
            action: desc.to_string(),
        });
    }
    out
}

/// Contents of each quoted string in a line of Python, in order.
fn string_literals(code: &str) -> Vec<String> {
    let mut out = vec![];
    let mut chars = code.chars();
    while let Some(c) = chars.next() {
        if c != '"' && c != '\'' {
            continue;
        }
        let mut lit = String::new();
        while let Some(d) = chars.next() {
            match d {
                '\\' => lit.extend(chars.next()),
                d if d == c => break,
                d => lit.push(d),
            }
        }
        out.push(lit);
    }
    out
}

/// Aliases, functions and bindkeys that end in a `# comment`. For a bindkey
/// the comment names the key (`^[[1;5C` means nothing to a reader) and the
/// widget is the action.
fn parse_zsh(raw: &str, section: &str) -> Vec<Bind> {
    let mut out = vec![];
    for line in raw.lines() {
        let (code, Some(comment)) = split_comment(line.trim()) else {
            continue;
        };
        let bind = if let Some(rest) = code.strip_prefix("alias ") {
            let Some((name, _)) = rest.split_once('=') else {
                continue;
            };
            (name.trim().to_string(), comment.to_string())
        } else if let Some(rest) = code.strip_prefix("bindkey ") {
            let words = shell_words(rest);
            let Some(widget) = words.last().filter(|_| words.len() >= 2) else {
                continue;
            };
            (comment.to_string(), widget.clone())
        } else if let Some(name) = code
            .strip_suffix('{')
            .map(str::trim_end)
            .and_then(|c| c.strip_suffix("()"))
            .map(|n| n.trim_start_matches("function ").trim())
            .filter(|n| !n.is_empty() && !n.contains(char::is_whitespace))
        {
            (name.to_string(), comment.to_string())
        } else {
            continue;
        };
        out.push(Bind {
            section: section.to_string(),
            key: bind.0,
            action: bind.1,
        });
    }
    out
}

/// The usage block in a script's header comment: `#   name -x   what it does`.
/// Only lines whose first word is the script's own name count, two or more
/// spaces separate the invocation from its description.
fn parse_usage_comment(raw: &str, name: &str, section: &str) -> Vec<Bind> {
    let mut out = vec![];
    for line in raw.lines().skip_while(|l| l.starts_with("#!")) {
        let Some(body) = line.strip_prefix('#') else {
            break;
        };
        let body = body.trim();
        if body.split_whitespace().next() != Some(name) {
            continue;
        }
        let Some(gap) = body.find("  ") else {
            continue;
        };
        out.push(Bind {
            section: section.to_string(),
            key: body[..gap].trim().to_string(),
            action: body[gap..].trim().to_string(),
        });
    }
    out
}

/// rmpc's `keybinds: ( global: { "q": Quit, ... }, navigation: { ... } )`.
/// Action names are self-describing, so they are split into words:
/// `ToggleRepeat` -> "toggle repeat", `SwitchToTab("Queue")` -> "switch to tab Queue".
fn parse_rmpc(raw: &str) -> Vec<Bind> {
    let mut out = vec![];
    let mut inside = false;
    let mut section = String::new();
    for line in raw.lines() {
        let t = line.trim();
        if !inside {
            inside = t.starts_with("keybinds:");
            continue;
        }
        if t == ")," || t == ")" {
            break;
        }
        if let Some(name) = t.strip_suffix('{').and_then(|n| n.trim().strip_suffix(':')) {
            section = name.trim().to_string();
            continue;
        }
        let Some(rest) = t.strip_prefix('"') else {
            continue;
        };
        let Some((key, action)) = rest.split_once("\":") else {
            continue;
        };
        let action = action.trim().trim_end_matches(',');
        out.push(Bind {
            section: section.clone(),
            key: key.to_string(),
            action: rmpc_action(action),
        });
    }
    out
}

fn rmpc_action(action: &str) -> String {
    let (name, args) = action.split_once('(').unwrap_or((action, ""));
    let mut words = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            words.push(' ');
        }
        words.extend(c.to_lowercase());
    }
    // Only a plain string argument says something a reader needs.
    let arg = args.trim_end_matches(')');
    match arg.strip_prefix('"').and_then(|a| a.strip_suffix('"')) {
        Some(a) => format!("{words} {a}"),
        None => words,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hyprctl_keeps_described_binds_only() {
        let json = r#"[
            {"modmask":64,"key":"B","submap":"","description":"browser"},
            {"modmask":65,"key":"B","submap":"","description":"private"},
            {"modmask":64,"key":"H","submap":"","description":""},
            {"modmask":0,"key":"Print","submap":"resize","description":"shot"}
        ]"#;
        let b = parse_hyprctl(json, "core");
        let rows: Vec<_> = b
            .iter()
            .map(|b| (b.section.as_str(), b.key.as_str(), b.action.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                ("core", "SUPER + B", "browser"),
                ("core", "SUPER + SHIFT + B", "private"),
                ("core (resize)", "Print", "shot"),
            ]
        );
    }

    #[test]
    fn hyprctl_garbage_is_empty() {
        assert!(parse_hyprctl("", "core").is_empty());
        assert!(parse_hyprctl("not json", "core").is_empty());
    }

    #[test]
    fn chord_names() {
        assert_eq!(hypr_chord(64 | 4 | 1, "slash"), "SUPER + CTRL + SHIFT + /");
        assert_eq!(hypr_chord(64, "mouse:272"), "SUPER + LMB");
    }

    fn rows(b: &[Bind]) -> Vec<(&str, &str)> {
        b.iter()
            .map(|b| (b.key.as_str(), b.action.as_str()))
            .collect()
    }

    #[test]
    fn tmux_noted_binds() {
        let conf = r#"
bind -N "split right" "'" split-window -h
bind - split-window -v
bind -r -N "next window" p next-window
bind -T copy-mode-vi -N "copy to clipboard" y send-keys -X copy
bind-key -n -N "pick a word" DoubleClick1Pane select-pane
"#;
        assert_eq!(
            rows(&parse_tmux(conf, "core")),
            [
                ("prefix + '", "split right"),
                ("prefix + p", "next window"),
                ("y (copy mode)", "copy to clipboard"),
                ("double-click", "pick a word"),
            ]
        );
    }

    #[test]
    fn qute_commented_binds() {
        let py = r#"
config.bind(";m", "hint videos userscript qute-mpv")  # hint a video, queue it
config.bind(",x", "spawn foo")
config.bind("<Ctrl-Shift-p>", "spawn --userscript qute-rbw", mode="insert")  # fill login
config.bind(",d", "config-cycle -u *://{url:host}/* x ;; reload")  # dark mode off here
"#;
        assert_eq!(
            rows(&parse_qute(py, "own")),
            [
                (";m", "hint a video, queue it"),
                ("<Ctrl-Shift-p> (insert)", "fill login"),
                (",d", "dark mode off here"),
            ]
        );
    }

    #[test]
    fn zsh_commented_lines() {
        let rc = r#"
alias ls='eza --group-directories-first'  # eza
alias c='clear'
alias x="echo '#not a comment'"
bindkey "^[[1;5C" forward-word       # Ctrl + Right
sp() {  # cd into a project
bwlock() {
function spc() {  # new project
"#;
        assert_eq!(
            rows(&parse_zsh(rc, "core")),
            [
                ("ls", "eza"),
                ("Ctrl + Right", "forward-word"),
                ("sp", "cd into a project"),
                ("spc", "new project"),
            ]
        );
    }

    #[test]
    fn usage_header_only() {
        let sh = "#!/bin/sh\n# note -- a tool\n#\n#   note            today's note\n#   note -p [file]  live preview\n#   other thing     no\nset -e\n#   note -z  after the header\n";
        assert_eq!(
            rows(&parse_usage_comment(sh, "note", "core")),
            [("note", "today's note"), ("note -p [file]", "live preview")]
        );
    }

    #[test]
    fn mpv_comments_and_sequences() {
        let conf = "# header\nh seek -5  # back 5 s\ng-g seek 0 absolute\nd ignore\n]-c add chapter 1  # next chapter\n";
        assert_eq!(
            rows(&parse_mpv(conf, "binds")),
            [
                ("h", "back 5 s"),
                ("gg", "seek 0 absolute"),
                ("]c", "next chapter")
            ]
        );
    }

    #[test]
    fn rmpc_keybinds() {
        let ron = r#"(
    address: "127.0.0.1:6600",
    keybinds: (
        global: {
            "q":          Quit,
            "1":          SwitchToTab("Queue"),
            "oP":         Partition(),
        },
        navigation: {
            "<C-s>a":     Save(kind: Modal(all: true, duplicates_strategy: Ask)),
        },
    ),
    search: ( "x": Nope, ),
)"#;
        let b = parse_rmpc(ron);
        let got: Vec<_> = b
            .iter()
            .map(|b| (b.section.as_str(), b.key.as_str(), b.action.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                ("global", "q", "quit"),
                ("global", "1", "switch to tab Queue"),
                ("global", "oP", "partition"),
                ("navigation", "<C-s>a", "save"),
            ]
        );
    }
}
