//! Native Tamus engine. RSF tables are the source of truth, including plugin
//! fields which the editor does not understand.
#![forbid(unsafe_code)]

#[macro_use]
pub mod storage;

pub type Id = i64;
pub use storage::{Database, Row};
pub mod model;
pub mod navigator;
pub mod routing;
pub use model::{Arrow, Block, End, Model, Notation, Page, Point, Rect, Side};
pub mod appearance;
pub mod assistant;
pub mod build_info;
mod import;
pub mod layout;
mod legacy;
pub mod line;
pub mod merge;
mod native;
pub mod organize;
pub mod paper;
mod persist;
pub mod printing;
pub mod project;
pub use project::Project;
pub mod catalog;
pub mod chart;
pub mod compare;
pub mod compatibility;
pub mod dates;
pub mod decomposition;
pub mod description;
pub mod dfds;
pub mod directory;
pub mod editing;
mod exchange;
pub mod formula;
pub mod h2;
pub mod hierarchy;
pub mod https;
pub mod idl;
pub mod render;
pub mod report;
pub mod responsibility;
pub mod script;
pub mod search;
pub mod tabular;
pub mod team;
pub mod templates;
pub mod trace;
pub mod transfer;
pub mod validate;
pub mod versions;
pub mod web;
pub mod working;
