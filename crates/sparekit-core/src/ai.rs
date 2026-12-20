//! What local AI tools and coding agents keep on disk.
//!
//! - Downloaded models (Hugging Face, LM Studio, Whisper): one item per model, moved to the
//!   Trash, and kept while a process has one of its files open or it was used recently.
//! - Conversations and app data of agents, and Ollama's store: shown, never removed. Nothing
//!   brings a conversation back, and Ollama shares files between models, so its own command
//!   has to remove them.
//!
//! Source: the tools' own folders. Hugging Face's hub (`HF_HUB_CACHE` or `HF_HOME` when set),
//!   LM Studio's models, Whisper's; the data folders each agent's holder declares, with
//!   AnythingLLM's storage and Ollama's model store. Which process has a model file open
//!   comes from the system (`lsof`, or `/proc` on Linux).
//! Source absent: a folder that isn't there gives nothing, and the scan names it as not on
//!   this machine.
//! Source unreadable: a folder there that can't be listed gives nothing, and the scan still
//!   says it was read. When open files can't be listed, the scan says so and every model
//!   is kept by an unknown holding.
//! Doesn't see: models other tools keep elsewhere; in Whisper's folder, files not ending in
//!   `.pt`; in the hub, folders not named `models--`, `datasets--` or `spaces--`; in LM
//!   Studio, anything not two levels down. Ollama's models only as its one store, shown.
//! Tested by: tests/tools.rs a_model_goes_with_its_own_files_and_leaves_the_shared_ones,
//!   a_recent_or_open_model_is_kept_and_agent_data_is_only_shown, an_unknown_hugging_face_layout_is_kept

use crate::config::Config;
use crate::hosts::{open_files, CwdProc};
use crate::model::{Fact, Resource, Source};
use crate::util::{canon, id_for};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

fn f(code: &str) -> Fact {
    Fact::new(code, &[])
}

fn item(kind: &str, path: &Path) -> Resource {
    Resource {
        id: id_for(Path::new(&format!("{kind}:{}", path.display()))),
        kind: kind.into(),
        key: path.to_string_lossy().into_owned(),
        path: Some(path.to_path_buf()),
        ..Default::default()
    }
}


/// What this provider's facts say, in English: `{name}` is the fact's value of that name.
pub const WORDS: &[(&str, &str)] = &[
    ("ai_app_data", "the app's own data: it can hold conversations, settings and sign-ins"),
    ("ai_chats", "your conversations, which nothing brings back"),
    ("ai_hint_claude", "Claude Code deletes old conversations by itself, after the days set by `cleanupPeriodDays` in its settings"),
    ("ai_hint_ollama", "to remove one yourself: `ollama list`, then `ollama rm <model>`"),
    ("ai_report_only", "sparekit doesn't remove {tool}'s data"),
    ("cb_hf", "the next program that asks for it downloads it, or `hf download {repo}`"),
    ("cb_lms", "a download in LM Studio: {repo}"),
    ("cb_model_file", "{tool} downloads it the next time it's used"),
    ("cb_ollama", "`ollama pull <model>` (a download)"),
    ("model_from", "downloaded by {tool}"),
    ("model_setup", "a tool set up to use this model downloads it again, or fails until you do"),
    ("model_shared", "{n} of its files are used by other models too, and stay"),
];

/// Everything this module finds: (item, path to measure).
/// Models of local AI tools, and what the agents keep on disk.
pub const PROVIDER: crate::provider::Provider = crate::provider::Provider {
    id: "ai",
    kinds: &[
        // Found from: Hugging Face's hub, one per repo; LM Studio's models, one per model folder;
        //   Whisper's folder, one per `.pt` file.
        // The owner's word: none.
        // Tested by: tests/tools.rs a_model_goes_with_its_own_files_and_leaves_the_shared_ones,
        //   a_recent_or_open_model_is_kept_and_agent_data_is_only_shown;
        //   tests/safety.rs a_model_read_three_weeks_ago_is_kept_by_its_own_longer_rule
        crate::provider::Kind { id: "ai-model", name: "AI model", action: crate::provider::Action::Trash, checks: &["model_open", "recent", "model_needed"], loses: &["downloaded_only", "model_setup"], comes_back: &["cb_hf", "cb_lms", "cb_model_file"], gone: &["gone_nothing"] },
        // Found from: the data folders each agent's holder declares, AnythingLLM's storage and
        //   Ollama's model store, one item per folder that is there.
        // The owner's word: none.
        // Tested by: tests/tools.rs a_recent_or_open_model_is_kept_and_agent_data_is_only_shown
        crate::provider::Kind { id: "ai-data", name: "agent data", action: crate::provider::Action::Show, checks: &[], loses: &["ai_chats", "downloaded_only", "ai_app_data"], comes_back: &["cb_none", "cb_ollama"], gone: &["gone_chats"] },
    ],
    words: WORDS,
    needs: &[],
    on: |cfg| cfg.ai,
    discover: |look| {
        let found = discover(look.cfg, look.now, &mut look.sources);
        if look.sources.iter().any(|s| s.code == "s_openFilesFail") {
            look.notes.push("Couldn't check which files are open, so no AI model is marked removable.".into());
        }
        found
    },
    find: |cfg, old| discover(cfg, crate::util::now_secs(), &mut vec![]).into_iter().map(|(i, _)| i).find(|i| i.id == old.id),
};

pub fn discover(cfg: &Config, now: u64, sources: &mut Vec<Source>) -> Vec<(Resource, Option<PathBuf>)> {
    let mut models: Vec<Resource> = Vec::new();
    let look = |sources: &mut Vec<Source>, name: &str, kind: &str, dir: &Path| {
        sources.push(dir_source("ai", kind, name, dir));
        dir.is_dir()
    };
    for (tool, dir) in &cfg.model_dirs {
        if !look(sources, tool, "ai-model", dir) {
            continue;
        }
        match tool.as_str() {
            "Hugging Face" => models.extend(hugging_face(dir)),
            "LM Studio" => models.extend(lm_studio(dir)),
            _ => models.extend(model_files(tool, dir)),
        }
    }
    let mut out = Vec::new();
    if !models.is_empty() {
        let open = if cfg.check_processes { open_files() } else { Ok(vec![]) };
        sources.push(match open {
            Ok(_) => Source::new("ai", "ai-model", "s_openFiles", &[], format!("Model files open in a program ({}): checked", crate::platform::LISTS_OPEN)),
            Err(_) => Source::new("ai", "ai-model", "s_openFilesFail", &[], format!("Model files open in a program ({}): couldn't run", crate::platform::LISTS_OPEN)),
        });
        for mut it in models {
            judge(cfg, now, &open, &mut it);
            let p = it.path.clone();
            out.push((it, p));
        }
    }
    for (name, dir, what) in &cfg.ai_data {
        if look(sources, name, "ai-data", dir) {
            out.push((shown(name, dir, what), Some(dir.clone())));
        }
    }
    out
}

/// A folder of models or of an agent's data, looked in.
pub(crate) fn dir_source(by: &str, kind: &str, name: &str, dir: &Path) -> Source {
    let (code, state) = if dir.is_dir() { ("s_aiModels", "read") } else { ("s_aiMissing", "not on this machine") };
    Source::new(by, kind, code, &[("name", name.into()), ("path", crate::util::tilde(dir))], format!("{name} models or data ({}): {state}", crate::util::tilde(dir)))
}

fn judge(cfg: &Config, now: u64, open: &Result<Vec<CwdProc>, String>, it: &mut Resource) {
    let paths: Vec<PathBuf> = it.path.iter().chain(&it.extra_paths).cloned().collect();
    match open {
        Ok(list) => {
            if let Some(p) = paths.iter().find_map(|p| crate::hosts::using(list, p)) {
                it.holdings.push(Fact::new(
                    "model_open",
                    &[("command", p.command.clone()), ("pid", p.pid.to_string())],
                ));
            }
        }
        Err(_) => it.holdings.push(f("open_unknown")),
    }
    it.last_used = paths.iter().filter_map(|p| last_used(p, 6)).max();
    it.holdings.extend(crate::caches::recent(now, it.last_used, cfg.model_idle_days.max(cfg.tool_days), "model_recent"));
    it.looked_at(&["model_open", "recent"]);
    it.fingerprint = format!("{:?}|{}", it.last_used, paths.len());
    it.loses.push(f("downloaded_only"));
    it.loses.push(f("model_setup"));
    crate::caches::trash(cfg, it);
}

/// The newest read or write of any file under `p`. The system records reads only roughly,
/// so a recent one keeps the model, and an old one proves nothing: hence the Trash.
fn last_used(p: &Path, depth: u32) -> Option<u64> {
    let m = fs::symlink_metadata(p).ok()?;
    if m.is_symlink() {
        return None;
    }
    if !m.is_dir() {
        let at = crate::platform::meta(&m);
        return at.read.max(at.modified);
    }
    if depth == 0 {
        return None;
    }
    fs::read_dir(p).ok()?.flatten().filter_map(|e| last_used(&e.path(), depth - 1)).max()
}

fn subdirs(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut v: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .filter(|(n, _)| !n.starts_with('.'))
        .collect();
    v.sort();
    v
}

/// The marker Hugging Face leaves in a blob store shared by several models.
const SHARED_MARK: &str = ".huggingface-shared-blobs";

/// One item per `models--org--name` (and `datasets--`, `spaces--`). Newer versions keep the
/// big files in `hub/blobs`, shared by every repo that links to them: those only this repo
/// uses go with it, and the others stay.
fn hugging_face(hub: &Path) -> Vec<Resource> {
    let store = canon(&hub.join("blobs"));
    let known = match fs::read_to_string(store.join(SHARED_MARK)) {
        Ok(v) => v.trim() == "1",
        Err(_) => !store.is_dir(),
    };
    let repos: Vec<(String, PathBuf)> = subdirs(hub)
        .into_iter()
        .filter(|(n, _)| ["models--", "datasets--", "spaces--"].iter().any(|p| n.starts_with(p)))
        .collect();
    let mut users: BTreeMap<PathBuf, BTreeSet<usize>> = BTreeMap::new();
    for (i, (_, dir)) in repos.iter().enumerate() {
        links_into(dir, &store, 6, &mut |blob| {
            users.entry(blob).or_default().insert(i);
        });
    }
    repos
        .iter()
        .enumerate()
        .map(|(i, (n, dir))| {
            let mut it = item("ai-model", dir);
            let mut parts = n.splitn(2, "--");
            let what = parts.next().unwrap_or("models");
            let repo = parts.next().unwrap_or(n).replace("--", "/");
            it.name = repo.clone();
            it.facts.push(Fact::new("model_from", &[("tool", "Hugging Face".into())]));
            let mine = users.iter().filter(|(_, u)| u.contains(&i));
            let mut shared = 0;
            for (blob, u) in mine {
                if u.len() > 1 {
                    shared += 1;
                    continue;
                }
                it.extra_paths.push(blob.clone());
                for ext in ["refs", "lock"] {
                    let side = PathBuf::from(format!("{}.{ext}", blob.display()));
                    if side.is_file() {
                        it.extra_paths.push(side);
                    }
                }
            }
            if shared > 0 {
                it.facts.push(Fact::new("model_shared", &[("n", shared.to_string())]));
            }
            if !known {
                it.holdings.push(f("hf_layout"));
            }
            // What else needs its files: the blobs other repos link to stay.
            it.looked_at(&["model_needed"]);
            let path = if what == "models" { repo } else { format!("{what}/{repo}") };
            it.comes_back = Fact::new("cb_hf", &[("repo", path)]);
            it
        })
        .collect()
}

/// Call `found` with every file in `store` that a link under `dir` leads to.
fn links_into(dir: &Path, store: &Path, depth: u32, found: &mut impl FnMut(PathBuf)) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(t) = e.file_type() else { continue };
        if t.is_symlink() {
            if let Ok(to) = fs::canonicalize(e.path()) {
                if crate::util::inside(&to, store) && to.is_file() {
                    found(to);
                }
            }
        } else if t.is_dir() && depth > 0 {
            links_into(&e.path(), store, depth - 1, found);
        }
    }
}

/// `models/<publisher>/<model>/…`.
fn lm_studio(dir: &Path) -> Vec<Resource> {
    let mut out = Vec::new();
    for (publisher, p) in subdirs(dir) {
        for (name, m) in subdirs(&p) {
            let mut it = item("ai-model", &m);
            it.name = format!("{publisher}/{name}");
            it.facts.push(Fact::new("model_from", &[("tool", "LM Studio".into())]));
            // LM Studio keeps a model you converted or trained in the same place, and leaves
            // nothing that tells them apart.
            it.holdings.push(f("model_imported"));
            it.comes_back = Fact::new("cb_lms", &[("repo", it.name.clone())]);
            out.push(it);
        }
    }
    out
}

/// A folder with one file per model (OpenAI's Whisper: `medium.pt`).
fn model_files(tool: &str, dir: &Path) -> Vec<Resource> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "pt"))
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|p| {
            let mut it = item("ai-model", &p);
            let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            it.name = format!("{tool} {stem}");
            it.facts.push(Fact::new("model_from", &[("tool", tool.to_string())]));
            // One file the tool downloaded, which nothing else shares.
            it.looked_at(&["model_needed"]);
            it.comes_back = Fact::new("cb_model_file", &[("tool", tool.to_string())]);
            it
        })
        .collect()
}

fn shown(name: &str, dir: &Path, what: &str) -> Resource {
    let mut it = item("ai-data", dir);
    it.name = name.to_string();
    it.method = crate::model::Method::None;
    it.holdings.push(Fact::new("ai_report_only", &[("tool", name.to_string())]));
    let (loses, back) = match what {
        "chats" => ("ai_chats", "cb_none"),
        "ollama" => ("downloaded_only", "cb_ollama"),
        _ => ("ai_app_data", "cb_none"),
    };
    it.loses.push(f(loses));
    it.comes_back = f(back);
    match name {
        "Claude Code" => it.facts.push(f("ai_hint_claude")),
        "Ollama" => it.facts.push(f("ai_hint_ollama")),
        _ => {}
    }
    it
}
