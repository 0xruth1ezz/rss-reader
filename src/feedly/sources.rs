//! Personal Feedly sources. The timeline stores one copy of a story even when
//! its publisher belongs to several collections. Write targets use server IDs.
use crate::local::web_url;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

#[derive(Default, Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Catalog {
    pub groups: Vec<Group>,
    pub details: BTreeMap<String, Details>,
    pub favorites: Vec<String>,
    pub order: Vec<String>,
    #[serde(default)]
    pub show_empty: bool,
}
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub keys: Vec<String>,
    pub collapsed: bool,
}
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Details {
    pub website: String,
    pub updated: i64,
    pub velocity: Option<f64>,
    pub state: String,
    pub reads: Option<u64>,
}
impl Catalog {
    pub fn parse(folders: &[Value]) -> Result<Self> {
        let mut catalog = Self::default();
        let mut seen = HashSet::new();
        for f in folders {
            let id = f["id"].as_str().context("文件夹缺少 ID")?;
            ensure!(seen.insert(id), "重复的文件夹 ID");
            let name = f["label"].as_str().unwrap_or_default();
            let mut keys = vec![];
            for feed in f["feeds"].as_array().context("文件夹内容不完整")? {
                let key = feed["id"].as_str().context("缺少订阅源 ID")?;
                if !key.starts_with("feed/") {
                    continue;
                }
                keys.push(key.to_owned());
                catalog
                    .details
                    .entry(key.to_owned())
                    .or_insert_with(|| Details {
                        website: feed["website"]
                            .as_str()
                            .and_then(|s| web_url(s).ok())
                            .map(Into::into)
                            .unwrap_or_default(),
                        updated: feed["updated"].as_i64().unwrap_or_default(),
                        velocity: feed["velocity"].as_f64(),
                        state: feed["state"].as_str().unwrap_or_default().to_owned(),
                        reads: feed["numReadEntriesPastMonth"].as_u64(),
                    });
            }
            catalog.groups.push(Group {
                id: id.into(),
                name: if name.trim().is_empty() {
                    "未命名文件夹"
                } else {
                    name
                }
                .into(),
                keys,
                collapsed: false,
            });
        }
        Ok(catalog)
    }
    pub fn apply_order(&mut self, prefs: &Ordering) {
        self.order = prefs.order.clone();
        self.show_empty = prefs.show_empty;
        self.favorites = prefs
            .favorites
            .iter()
            .filter(|id| self.details.contains_key(*id) || self.groups.iter().any(|g| g.id == **id))
            .cloned()
            .collect();
        self.groups.sort_by_cached_key(|g| {
            (
                self.order
                    .iter()
                    .position(|id| id == &g.id)
                    .unwrap_or(usize::MAX),
                g.name.to_lowercase(),
            )
        });
    }
}

#[derive(Default, Clone)]
pub struct Ordering {
    show_empty: bool,
    favorites: Vec<String>,
    order: Vec<String>,
}
impl Ordering {
    pub fn parse(data: &Value) -> Self {
        let ids = |name: &str| -> Vec<String> {
            let raw = &data[name];
            let parsed = raw
                .as_str()
                .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
                .or_else(|| serde_json::from_value(raw.clone()).ok())
                .unwrap_or_default();
            parsed
                .into_iter()
                .filter(|s| s.starts_with("feed/") || s.contains("/category/"))
                .collect()
        };
        Self {
            show_empty: data["emptyCategories"] == "show",
            favorites: ids("favoritesOrderingId"),
            order: ids("categoriesOrderingId"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub enum Operation {
    Search {
        query: String,
    },
    Create {
        label: String,
    },
    RenameFolder {
        id: String,
        label: String,
    },
    DeleteFolder {
        id: String,
    },
    Rename {
        key: String,
        title: String,
    },
    Assign {
        keys: Vec<String>,
        from: Option<String>,
        to: Vec<String>,
    },
    Organize {
        keys: Vec<String>,
        to: Vec<String>,
    },
    Unfollow {
        keys: Vec<String>,
    },
    Favorite {
        id: String,
        enabled: bool,
    },
    Reorder {
        id: String,
        down: bool,
        favorites: bool,
    },
    RefreshCatalog,
    Alphabetize,
    ShowEmpty {
        enabled: bool,
    },
    LoadStream {
        id: String,
    },
    ReadStream {
        id: String,
        days: u8,
        #[serde(default)]
        as_of: i64,
    },
    Import {
        groups: Vec<ImportGroup>,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportGroup {
    pub label: String,
    pub feeds: Vec<ImportFeed>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportFeed {
    pub id: String,
    pub title: String,
}

impl Operation {
    pub fn valid(&self, user: &str) -> bool {
        let name = |s: &str| !s.trim().is_empty() && s.len() <= 512 && !s.contains('\0');
        let source =
            |s: &str| s.starts_with("feed/") && s.len() > 5 && s.len() <= 4096 && !s.contains('\0');
        let folder = |s: &str| {
            s.strip_prefix(&format!("user/{user}/category/"))
                .is_some_and(|v| name(v) && !v.starts_with("global."))
        };
        let keys_ok = |keys: &[String]| {
            !keys.is_empty() && keys.len() <= 1000 && keys.iter().all(|k| source(k))
        };
        match self {
            Self::Search { query } => name(query) && query.chars().count() >= 2,
            Self::Create { label } => name(label),
            Self::RenameFolder { id, label } => folder(id) && name(label),
            Self::DeleteFolder { id } => folder(id),
            Self::Rename { key, title } => source(key) && name(title),
            Self::Assign { keys, from, to } => {
                keys_ok(keys)
                    && (from.is_some() || !to.is_empty())
                    && from.as_ref().is_none_or(|f| folder(f) && !to.contains(f))
                    && to.iter().all(|f| folder(f))
            }
            Self::Organize { keys, to } => {
                keys_ok(keys) && !to.is_empty() && to.iter().all(|f| folder(f))
            }
            Self::Unfollow { keys } => keys_ok(keys),
            Self::Favorite { id, .. } | Self::Reorder { id, .. } => source(id) || folder(id),
            Self::RefreshCatalog | Self::Alphabetize | Self::ShowEmpty { .. } => true,
            Self::LoadStream { id } => source(id) || folder(id),
            Self::ReadStream { id, days, .. } => {
                (source(id) || folder(id)) && matches!(days, 0 | 1 | 7 | 30)
            }
            Self::Import { groups } => {
                !groups.is_empty()
                    && groups.iter().all(|g| {
                        name(&g.label)
                            && !g.feeds.is_empty()
                            && g.feeds.iter().all(|f| {
                                f.id.strip_prefix("feed/")
                                    .is_some_and(|s| web_url(s).is_ok())
                            })
                    })
            }
        }
    }
    pub fn prompt(&self) -> Option<String> {
        Some(match self {
            Self::Organize { keys, to } => format!(
                "将这 {} 个订阅源统一放入所选的 {} 个个人文件夹，并从其余个人文件夹移除？",
                keys.len(),
                to.len()
            ),
            Self::Unfollow { keys } => {
                format!("从全部个人文件夹取消关注这 {} 个订阅源？", keys.len())
            }
            Self::Assign {
                from: Some(_),
                to,
                keys,
            } if to.is_empty() => format!(
                "从所选文件夹移除 {} 个订阅源？没有其他文件夹的来源会取消关注。",
                keys.len()
            ),
            Self::DeleteFolder { .. } => {
                "删除这个 Feedly 文件夹？仅属于此文件夹的来源会取消关注。".into()
            }
            Self::ReadStream { days, .. } => format!(
                "将 Feedly 服务器上此来源或文件夹的{}文章标为已读？包括尚未下载的文章。",
                if *days == 0 {
                    "全部".to_owned()
                } else {
                    format!("{days} 天前的")
                }
            ),
            Self::Import { groups } => format!(
                "将 {} 个文件夹中的 {} 项订阅导入当前 Feedly 账户？",
                groups.len(),
                groups.iter().map(|g| g.feeds.len()).sum::<usize>()
            ),
            _ => return None,
        })
    }
}

#[derive(Deserialize, Serialize, Clone, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Hit {
    pub key: String,
    pub title: String,
    pub website: String,
}
impl Hit {
    pub fn valid(&self) -> bool {
        self.key.starts_with("feed/")
            && self.key.len() <= 4096
            && self.title.len() <= 1024
            && (self.website.is_empty() || web_url(&self.website).is_ok())
    }
}

// The native host owns the route table. Neither a feed URL nor UI input
// becomes an arbitrary navigation target.
pub fn page(route: &str) -> Option<String> {
    let mut url = url::Url::parse("https://feedly.com/i/").ok()?;
    let suffix = match route {
        "discover" => "discover",
        "organize" => "organize/me",
        "team" => "organize/team",
        "newsletters" => "discover/newsletters",
        "reddit" => "discover/redditFeeds",
        "social" => "discover/twitterFeeds",
        "alerts" => "discover/keywordAlerts",
        "rss" => "rssBuilder",
        "filters" => "filters",
        "opml" => "cortex",
        "ai" => "aiFeeds",
        _ => {
            let (view, id) = route.split_once(':')?;
            if id.len() > 4096 || id.contains('\0') {
                return None;
            }
            if id.starts_with("user/") && id.contains("/category/") {
                match view {
                    "folder" => {
                        url.path_segments_mut().ok()?.pop_if_empty().extend([
                            "collection",
                            "content",
                            id,
                        ]);
                    }
                    // The organizer's "feed" parameter identifies a folder.
                    "organize" => {
                        url.set_path("/i/organize/me");
                        url.query_pairs_mut().append_pair("feed", id);
                    }
                    _ => return None,
                }
            } else if id.starts_with("feed/") && id.len() > 5 {
                match view {
                    "source" => {
                        url.path_segments_mut().ok()?.pop_if_empty().extend([
                            "subscription",
                            "content",
                            id,
                        ]);
                    }
                    "similar" => {
                        url.set_path("/i/discover");
                        url.query_pairs_mut()
                            .append_pair("query", &format!("leo/{id}"));
                    }
                    _ => return None,
                }
            } else {
                return None;
            }
            return Some(url.to_string());
        }
    };
    url.join(suffix).ok().map(Into::into)
}
