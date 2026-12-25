//! Pull requests that go into one another, and are merged together (`PullRequestStack`): each one
//! but the first has for target the branch of the one below it.
//!
//! What is merged through a stack is named to the server with the commits that were read
//! (`expectedStackHeads`): the forge refuses when one of them has moved.

use serde_json::{Value, json};

use super::Standing;
use crate::forge::{filled, line_of};

/// One pull request of a stack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layer {
    pub number: u64,
    pub title: String,
    pub branch: String,
    /// `None` when the forge did not say.
    pub sha: Option<String>,
    pub standing: Standing,
}

impl Layer {
    /// What it is called: its branch when the forge did not give its title.
    pub fn name(&self) -> &str {
        match self.title.is_empty() {
            true => &self.branch,
            false => &self.title,
        }
    }

    fn merged(&self) -> bool {
        self.standing == Standing::Merged
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stack {
    pub number: u64,
    /// The branch that all of it ends in.
    pub base: String,
    /// From the one that is merged first.
    pub layers: Vec<Layer>,
}

/// The pull requests that one write is for, with the last commit of each as it was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub stack: u64,
    pub heads: Vec<(u64, String)>,
}

impl Scope {
    /// What the server is told of them.
    pub(super) fn add_to(&self, fields: &mut Value) {
        let heads = self.heads.iter();
        let heads = heads.map(|(number, sha)| json!({"number": number, "headSha": sha}));
        fields["stackNumber"] = json!(self.stack);
        fields["expectedStackHeads"] = heads.collect();
    }

    pub fn holds(&self, number: u64) -> bool {
        self.heads.iter().any(|(one, _)| *one == number)
    }
}

impl Stack {
    /// The stack that number `own` is in. `None` when one of its pull requests cannot be read, or
    /// is not told to be this one: a merge names them all, and never leaves one out.
    pub fn read(value: &Value, own: u64) -> Option<Self> {
        let number = |value: &Value| value["number"].as_u64().filter(|number| *number > 0);
        let layers = value["layers"].as_array()?.iter().map(|layer| {
            Some(Layer {
                number: number(layer)?,
                title: line_of(&layer["title"]),
                branch: line_of(&layer["headBranch"]),
                sha: filled(&layer["headSha"]),
                // Without a word on where it stands, it is not known to be open.
                standing: layer["state"].as_str().map(|_| Standing::of(layer))?,
            })
        });
        let layers: Vec<Layer> = layers.collect::<Option<_>>()?;
        let stack = Self {
            number: number(value)?,
            base: line_of(&value["base"]),
            layers,
        };
        stack.position(own).is_some().then_some(stack)
    }

    /// How far number `own` is from the bottom, from zero.
    pub fn position(&self, own: u64) -> Option<usize> {
        self.layers.iter().position(|layer| layer.number == own)
    }

    /// What is merged when `own` is: it, and those below it that are not yet.
    pub fn merged_with(&self, own: u64) -> Vec<&Layer> {
        let end = self.position(own).map_or(0, |at| at + 1);
        let layers = self.layers[..end].iter();
        layers.filter(|layer| !layer.merged()).collect()
    }

    /// All that is not merged: what is written again on top of the base together.
    pub fn unmerged(&self) -> Vec<&Layer> {
        self.layers.iter().filter(|layer| !layer.merged()).collect()
    }

    /// The last one: a rebase of the whole is asked of it.
    pub fn top(&self) -> Option<u64> {
        self.layers.last().map(|layer| layer.number)
    }

    /// What names `layers` to the server; or the first one whose last commit is not known.
    pub fn scope(&self, layers: &[&Layer]) -> Result<Scope, u64> {
        let heads = layers.iter().map(|layer| {
            let sha = layer.sha.clone().ok_or(layer.number)?;
            Ok((layer.number, sha))
        });
        Ok(Scope {
            stack: self.number,
            heads: heads.collect::<Result<_, u64>>()?,
        })
    }
}

/// Whether both are the same commit, one of which may be written short (`isHeadSha`).
pub fn same_commit(one: &str, other: &str) -> bool {
    let (one, other) = (one.to_lowercase(), other.to_lowercase());
    let least = one.len().min(other.len());
    one == other || least >= 7 && (one.starts_with(&other) || other.starts_with(&one))
}
