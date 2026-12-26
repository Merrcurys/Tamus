//! Reader and writer for Ramus project directories (schema 4).
//! The same database backs both representations. External files are data,
//! never templates to execute or paths to follow outside the project.
mod codec;
mod ids;
mod read;
mod update;
mod write;
pub(crate) use update::{Snapshot, digest, save_changes, snapshot};
mod yaml;
use serde_yaml_ng::{Mapping, Value as Y};
