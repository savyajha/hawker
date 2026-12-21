use anyhow::Context;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const RESERVED: [&str; 4] = ["kind", "path", "content", "reading_time"];
const WORDS_PER_MINUTE: usize = 238;

fn reading_time(body: &str) -> usize {
    let words: usize = body
        .split("```")
        .step_by(2)
        .map(|prose| prose.split_whitespace().count())
        .sum();
    words.div_ceil(WORDS_PER_MINUTE)
}

type Extra = BTreeMap<String, serde_json::Value>;

#[derive(Debug, serde::Deserialize, serde::Serialize)]
pub struct Meta {
    pub title: String,
    pub date: Option<jiff::civil::Date>,
    #[serde(default)]
    pub draft: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, serde::Deserialize)]
struct FrontMatter {
    slug: Option<String>,
    url: Option<String>,
    template: Option<String>,
    #[serde(flatten)]
    meta: Meta,
}

#[derive(Debug, serde::Serialize)]
pub struct Page {
    #[serde(skip)]
    pub source: Option<PathBuf>,
    #[serde(skip)]
    pub body: String,
    #[serde(skip)]
    pub body_line: usize,
    pub kind: Kind,
    pub path: String,
    pub slug: String,
    pub url: String,
    pub template: String,
    pub content: String,
    pub reading_time: usize,
    #[serde(flatten)]
    pub meta: Meta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Home,
    Leaf,
    Section,
    Taxonomy,
    Term,
    Error,
}

fn has_subdirectory(dir: &Path) -> anyhow::Result<bool> {
    Ok(std::fs::read_dir(dir)
        .with_context(|| format!("could not read {}", dir.display()))?
        .filter_map(Result::ok)
        .any(|entry| entry.path().is_dir()))
}

fn default_url(path: &str, kind: Kind) -> String {
    match kind {
        Kind::Home => "/".to_owned(),
        Kind::Error => format!("/{path}.html"),
        Kind::Leaf | Kind::Section | Kind::Taxonomy | Kind::Term => format!("/{path}/"),
    }
}

fn default_template(kind: Kind, template_names: &BTreeSet<&str>) -> Option<&'static str> {
    let template_candidates: &[&'static str] = match kind {
        Kind::Home => &["home.html", "list.html"],
        Kind::Section => &["section.html", "list.html"],
        Kind::Taxonomy => &["taxonomy.html", "list.html"],
        Kind::Term => &["term.html", "list.html"],
        Kind::Leaf => &["page.html"],
        Kind::Error => &["error.html", "page.html"],
    };
    template_candidates
        .iter()
        .copied()
        .find(|name| template_names.contains(name))
}

fn split_yaml_front_matter(text: &str) -> Option<(&str, &str)> {
    text.strip_prefix("---\n")?.split_once("\n---\n")
}

fn read_front_matter(file: &Path) -> anyhow::Result<(FrontMatter, String, usize)> {
    let text =
        std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
    let Some((yaml, body)) = split_yaml_front_matter(&text) else {
        anyhow::bail!("no front matter in {}", file.display());
    };
    let front_matter = serde_saphyr::from_str(yaml)
        .with_context(|| format!("parsing front matter in {}", file.display()))?;
    let body_line = text[..text.len() - body.len()].lines().count() + 1;
    Ok((front_matter, body.to_owned(), body_line))
}

impl Kind {
    fn leaf(path: &str) -> Self {
        let is_error_code = path.len() == 3
            && path
                .parse::<u16>()
                .is_ok_and(|code| (400..600).contains(&code));
        if is_error_code {
            Self::Error
        } else {
            Self::Leaf
        }
    }

    pub fn list(path: &str, taxonomies: &BTreeSet<String>) -> Self {
        if path.is_empty() {
            return Self::Home;
        }
        match path.split_once('/') {
            None if taxonomies.contains(path) => Self::Taxonomy,
            Some((first, rest)) if taxonomies.contains(first) && !rest.contains('/') => Self::Term,
            _ => Self::Section,
        }
    }

    pub fn classify(
        dir: &Path,
        path: &str,
        taxonomies: &BTreeSet<String>,
    ) -> anyhow::Result<Option<Self>> {
        if dir.join("index.md").is_file() {
            Ok(Some(Self::leaf(path)))
        } else if dir.join("_index.md").is_file() || has_subdirectory(dir)? {
            Ok(Some(Self::list(path, taxonomies)))
        } else {
            Ok(None)
        }
    }
}

impl FrontMatter {
    fn titled(title: String) -> Self {
        Self {
            slug: None,
            url: None,
            template: None,
            meta: Meta {
                title,
                date: None,
                draft: false,
                extra: Extra::new(),
            },
        }
    }
}

impl Page {
    pub fn parent(&self) -> Option<&str> {
        if self.path.is_empty() {
            return None;
        }
        Some(self.path.rsplit_once('/').map_or("", |(parent, _)| parent))
    }

    pub fn terms(&self, taxonomy: &str) -> anyhow::Result<Vec<String>> {
        let Some(value) = self.meta.extra.get(taxonomy) else {
            return Ok(Vec::new());
        };
        let Some(entries) = value.as_array() else {
            anyhow::bail!("`{taxonomy}` in /{}/ must be a list", self.path);
        };
        entries
            .iter()
            .map(|entry| {
                let term = entry
                    .as_str()
                    .with_context(|| format!("`{taxonomy}` in /{}/ must list text", self.path))?
                    .to_lowercase();
                if term.contains('/') {
                    anyhow::bail!("`{term}` in /{}/ must not contain `/`", self.path);
                }
                Ok(term)
            })
            .collect()
    }

    pub fn new(
        kind: Kind,
        path: String,
        source: Option<PathBuf>,
        template_names: &BTreeSet<&str>,
    ) -> anyhow::Result<Self> {
        let name = path.rsplit('/').next().unwrap_or_default();
        let (front_matter, body, body_line) = match &source {
            Some(file) => read_front_matter(file)?,
            None => (FrontMatter::titled(name.to_owned()), String::new(), 1),
        };
        if let Some(key) = RESERVED
            .iter()
            .find(|key| front_matter.meta.extra.contains_key(**key))
        {
            anyhow::bail!("`{key}` in /{path}/ is set by hawker and can't be used in front matter");
        }

        let template = match front_matter.template {
            Some(template) if template_names.contains(template.as_str()) => template,
            Some(template) => anyhow::bail!("template `{template}` not found, wanted by /{path}/"),
            None => default_template(kind, template_names)
                .with_context(|| format!("no template for /{path}/, a {kind:?} page"))?
                .to_owned(),
        };
        let slug = front_matter.slug.unwrap_or_else(|| name.to_owned());
        let url = front_matter.url.unwrap_or_else(|| default_url(&path, kind));

        let reading_time = reading_time(&body);

        Ok(Self {
            source,
            body,
            body_line,
            kind,
            path,
            slug,
            url,
            template,
            content: String::new(),
            reading_time,
            meta: front_matter.meta,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_pages_are_top_level_error_codes() {
        assert_eq!(Kind::leaf("404"), Kind::Error);
        assert_eq!(Kind::leaf("502"), Kind::Error);
        assert_eq!(Kind::leaf("about"), Kind::Leaf);
        assert_eq!(Kind::leaf("2024"), Kind::Leaf);
        assert_eq!(Kind::leaf("200"), Kind::Leaf);
        assert_eq!(Kind::leaf("posts/404"), Kind::Leaf);
    }

    #[test]
    fn list_kinds_follow_the_path() {
        let taxonomies = BTreeSet::from(["tags".to_owned()]);
        assert_eq!(Kind::list("", &taxonomies), Kind::Home);
        assert_eq!(Kind::list("tags", &taxonomies), Kind::Taxonomy);
        assert_eq!(Kind::list("tags/nixos", &taxonomies), Kind::Term);
        assert_eq!(Kind::list("posts", &taxonomies), Kind::Section);
        assert_eq!(Kind::list("posts/tags", &taxonomies), Kind::Section);
        assert_eq!(Kind::list("tags/nixos/deep", &taxonomies), Kind::Section);
    }

    #[test]
    fn without_taxonomies_every_list_is_a_section() {
        let none = BTreeSet::new();
        assert_eq!(Kind::list("tags", &none), Kind::Section);
        assert_eq!(Kind::list("tags/nixos", &none), Kind::Section);
    }

    #[test]
    fn urls() {
        assert_eq!(default_url("", Kind::Home), "/");
        assert_eq!(
            default_url("posts/why-odhcpd", Kind::Leaf),
            "/posts/why-odhcpd/"
        );
        assert_eq!(default_url("404", Kind::Error), "/404.html");
    }

    #[test]
    fn templates_fall_back_to_the_general_one() {
        let names = BTreeSet::from(["list.html", "page.html", "term.html"]);
        assert_eq!(default_template(Kind::Term, &names), Some("term.html"));
        assert_eq!(default_template(Kind::Section, &names), Some("list.html"));
        assert_eq!(default_template(Kind::Error, &names), Some("page.html"));
        assert_eq!(default_template(Kind::Leaf, &BTreeSet::new()), None);
    }

    #[test]
    fn reading_time_leaves_out_code_blocks() {
        let prose = "word ".repeat(238);
        let code = "code ".repeat(500);
        assert_eq!(reading_time(&prose), 1);
        assert_eq!(
            reading_time(&format!("{prose}\n```sh\n{code}\n```\nmore")),
            2
        );
        assert_eq!(reading_time(""), 0);
    }
}
