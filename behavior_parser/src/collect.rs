//! Walks a manifest root looking for `content.toml` files and parses each
//! into a [`crate::PuzzleBehavior`] and a [`crate::scope::ScopeResources`],
//! ignoring every field neither of them reads (they belong to
//! `content_parser`), the way `toml::from_str` always ignores unknown fields.
//!
//! This is the shared logic behind the crate's CLI (`src/main.rs`), which
//! runs it during CI to produce the single `behavior.toml` `hut-core` reads
//! at startup — kept as a library function so it's directly testable without
//! spawning the binary.

use std::path::Path;

use crate::scope::ScopeResources;
use crate::{BehaviorManifest, PuzzleBehavior};

/// Recursively finds every `content.toml` under `base` and collects them into
/// a `BehaviorManifest`, each list sorted by `id` so the output is
/// deterministic regardless of filesystem iteration order, since this
/// feeds a generated file that's diffed/reviewed in CI.
pub fn collect_manifest(base: &Path) -> BehaviorManifest {
    let mut out = BehaviorManifest {
        puzzle: Vec::new(),
        scope: Vec::new(),
    };
    walk(base, &mut out);
    out.puzzle.sort_by_key(|behavior| behavior.id);
    out.scope.sort_by_key(|scope| scope.id);
    out
}

fn walk(dir: &Path, out: &mut BehaviorManifest) {
    let entries =
        std::fs::read_dir(dir).unwrap_or_else(|e| panic!("failed to read dir {dir:?}: {e}"));
    for entry in entries {
        let path = entry
            .unwrap_or_else(|e| panic!("failed to read dir entry under {dir:?}: {e}"))
            .path();
        if path.is_dir() {
            walk(&path, out);
        } else if path.file_name().and_then(|f| f.to_str()) == Some("content.toml") {
            let raw = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("failed to read {path:?}: {e}"));
            let behavior: PuzzleBehavior =
                toml::from_str(&raw).unwrap_or_else(|e| panic!("failed to parse {path:?}: {e}"));
            let scope = ScopeResources::from_content_toml(&raw)
                .unwrap_or_else(|e| panic!("failed to parse {path:?}: {e}"));
            out.puzzle.push(behavior);
            out.scope.push(scope);
        }
    }
}
