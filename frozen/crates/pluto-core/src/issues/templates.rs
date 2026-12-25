//! What a repository offers to start a new issue from (`IssueTemplateList`). Whoever wrote them is
//! a stranger: their texts are typed for the reader, who reads them before anything is sent.
//!
//! The server makes one text of a form of GitHub's. A template that only the tracker's site can
//! fill leads there.

use serde_json::Value;

use super::UNREADABLE;
use crate::forge::{filled, line_of};

/// One that is written here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    pub key: String,
    pub name: String,
    pub about: String,
    /// As they were written.
    pub title: String,
    pub body: String,
    /// By the names that the tracker knows them by.
    pub labels: Vec<String>,
    pub assignees: Vec<String>,
}

/// One that is filled on the tracker's site.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct External {
    pub name: String,
    /// `None` when it is no address that a browser opens.
    pub url: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Templates {
    pub own: Vec<Template>,
    pub external: Vec<External>,
    /// An issue may be written from nothing.
    pub blank: bool,
}

impl Templates {
    pub(super) fn read(value: &Value) -> Result<Self, String> {
        let own = value["templates"].as_array().ok_or(UNREADABLE)?;
        let external = value["externalTemplates"].as_array().into_iter().flatten();
        // A field has one character at the end of a line, as a browser's.
        let text = |value: &Value| {
            let text = value.as_str().unwrap_or_default();
            text.replace("\r\n", "\n")
        };
        let names = |value: &Value| {
            let names = value.as_array().into_iter().flatten();
            names.filter_map(filled).collect()
        };
        Ok(Self {
            own: own
                .iter()
                .filter_map(|one| {
                    Some(Template {
                        key: filled(&one["key"])?,
                        name: Some(line_of(&one["name"])).filter(|name| !name.is_empty())?,
                        about: line_of(&one["about"]),
                        // Its last space is kept: the reader writes on after "[Bug] ".
                        title: text(&one["title"]).replace('\n', " "),
                        body: text(&one["body"]),
                        labels: names(&one["labels"]),
                        assignees: names(&one["assignees"]),
                    })
                })
                .collect(),
            external: external
                .filter_map(|one| {
                    Some(External {
                        name: Some(line_of(&one["name"])).filter(|name| !name.is_empty())?,
                        url: filled(&one["url"]).filter(|url| {
                            let url = url.to_ascii_lowercase();
                            url.starts_with("https://") || url.starts_with("http://")
                        }),
                    })
                })
                .collect(),
            blank: value["blankIssuesEnabled"] != false,
        })
    }

    /// Whether there is nothing to choose.
    pub fn is_empty(&self) -> bool {
        self.own.is_empty() && self.external.is_empty()
    }
}
