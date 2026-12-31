//! Which scope each resource belongs to, read from the content half of a
//! `content.toml`.
//!
//! `hut-core` needs a resource's scope to derive its key when granting it.
//! Shipping the mapping in `behavior.toml` means granting never depends on
//! the publish pipeline having registered the resource first.
//!
//! This reads the few content fields that carry resource ids on its own
//! rather than reusing `content_parser`'s config types, so `hut-core`
//! doesn't pull in that crate's rendering/encryption dependencies.
//! `manifest_check` fails if the two ever disagree about a file.

use serde::{Deserialize, Serialize};

/// Every resource id one scope's content defines, whatever its grant type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeResources {
    pub id: i32,
    pub resources: Vec<i32>,
}

#[derive(Deserialize)]
struct ScopeContent {
    id: i32,
    base_resource: i32,
    #[serde(default)]
    contents: Vec<Entry>,
    #[serde(default)]
    data: Vec<Entry>,
    #[serde(default)]
    hints: Vec<HintEntry>,
}

#[derive(Deserialize)]
struct Entry {
    grant: Grant,
}

#[derive(Deserialize)]
struct HintEntry {
    grant: Grant,
    answer: Entry,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Grant {
    Inherit(i32),
    Independent(i32),
    Purchase(i32),
}

impl Grant {
    fn resource_id(self) -> i32 {
        match self {
            Self::Inherit(id) | Self::Independent(id) | Self::Purchase(id) => id,
        }
    }
}

impl ScopeResources {
    pub fn from_content_toml(raw: &str) -> Result<Self, toml::de::Error> {
        let content: ScopeContent = toml::from_str(raw)?;
        let entries = content.contents.iter().chain(&content.data);
        let hints = content.hints.iter().flat_map(|h| [h.grant, h.answer.grant]);

        let mut resources: Vec<i32> = std::iter::once(content.base_resource)
            .chain(entries.map(|e| e.grant.resource_id()))
            .chain(hints.map(Grant::resource_id))
            .collect();
        // Sorted so the generated file diffs cleanly.
        resources.sort_unstable();

        Ok(Self {
            id: content.id,
            resources,
        })
    }
}
