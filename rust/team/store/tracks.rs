//! Each branch has its own consecutive public revision numbers. The journal
//! stores immutable snapshots once in global append order. This also keeps
//! checkpoint references, backups and the storage quota independent of which
//! branch a user has open. A fork starts with one reference to the parent
//! revision and never rewrites that parent.
use super::*;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Track {
    info: Branch,
    snapshots: Vec<u64>,
}
impl Index {
    pub(super) fn validate_tracks(&self) -> Result<()> {
        if self.tracks.is_empty() {
            ensure!(self.format < BRANCH_VERSION, Problem::Corrupt);
            return Ok(());
        }
        ensure!(
            self.format >= BRANCH_VERSION && self.tracks.len() <= MAX_BRANCHES,
            Problem::Corrupt
        );
        let mut used = vec![false; self.revisions.len()];
        for (i, t) in self.tracks.iter().enumerate() {
            let b = &t.info;
            ensure!(
                b.valid()
                    && b.id == i as u64
                    && b.head == t.snapshots.len() as u64
                    && t.snapshots.windows(2).all(|p| p[0] < p[1]),
                Problem::Corrupt
            );
            if let Some(parent) = b.parent {
                let p = self.track(parent)?;
                ensure!(
                    p.snapshots.get(slot(b.origin)?) == t.snapshots.first(),
                    Problem::Corrupt
                );
            } else {
                ensure!(t.snapshots.first() == Some(&1), Problem::Corrupt);
            }
            for &n in t.snapshots.iter().skip(usize::from(i > 0)) {
                let seen = used.get_mut(slot(n)?).context(Problem::Corrupt)?;
                ensure!(!*seen, Problem::Corrupt);
                *seen = true;
            }
        }
        ensure!(used.iter().all(|v| *v), Problem::Corrupt);
        Ok(())
    }

    fn root(&self) -> Branch {
        let first = &self.revisions[0];
        Branch {
            id: 0,
            parent: None,
            origin: 0,
            reason: "Основной проект".to_owned(),
            created: first.time,
            author: first.author.clone(),
            head: self.revisions.len() as u64,
            generation: 1,
        }
    }
    fn enable_tracks(&mut self) {
        if self.tracks.is_empty() {
            self.compact = Some(self.compact());
            self.last_group.get_or_insert(self.groups.len() as u64);
            self.format = BRANCH_VERSION;
            self.tracks.push(Track {
                info: self.root(),
                snapshots: (1..=self.revisions.len() as u64).collect(),
            });
        }
    }
    fn track(&self, id: u64) -> Result<&Track> {
        self.tracks
            .get(usize::try_from(id)?)
            .context(Problem::NotFound)
    }
    pub(super) fn latest(&self, id: u64) -> Result<u64> {
        if self.tracks.is_empty() && id == 0 {
            Ok(self.revisions.len() as u64)
        } else {
            Ok(self.track(id)?.info.head)
        }
    }
    pub(super) fn at(&self, id: u64, local: u64) -> Result<&Revision> {
        let global = if id == 0 && self.tracks.is_empty() {
            local
        } else {
            *self
                .track(id)?
                .snapshots
                .get(slot(local)?)
                .context(Problem::NotFound)?
        };
        self.revisions.get(slot(global)?).context(Problem::NotFound)
    }
    pub(super) fn public(&self, id: u64, number: u64) -> Result<Revision> {
        let mut r = self.at(id, number)?.clone();
        r.number = number;
        Ok(r)
    }
    pub(super) fn append(&mut self, id: u64, r: Revision) -> Result<Revision> {
        let n = self.latest(id)? + 1;
        ensure!(
            r.number == self.revisions.len() as u64 + 1,
            Problem::Corrupt
        );
        if !self.tracks.is_empty() {
            let tree = self
                .tracks
                .get_mut(usize::try_from(id)?)
                .context(Problem::NotFound)?;
            tree.snapshots.push(r.number);
            tree.info.head = n;
        }
        self.revisions.push(r);
        self.public(id, n)
    }
    pub(super) fn writer(&self, key: &Key, branch: u64, base: u64) -> Result<&Member> {
        let actor = self.authorize(key, true)?;
        // Groups are defined against the main model. A number allocated on an
        // independent branch could denote a different model or classifier.
        ensure!(branch == 0 || actor.groups.is_empty(), Problem::Scope);
        ensure!(self.latest(branch)? == base, Problem::Conflict);
        Ok(actor)
    }
}

impl Repository {
    pub fn branches(&self, key: &Key) -> Result<Vec<Branch>> {
        let (_guard, idx) = self.acquire()?;
        idx.authorize(key, false)?;
        Ok(if idx.tracks.is_empty() {
            vec![idx.root()]
        } else {
            idx.tracks.into_iter().map(|t| t.info).collect()
        })
    }
    /// Only a whole-project editor may create or annotate a branch.
    /// The caller's selected parent must still have the reviewed head.
    pub fn create_branch(&self, key: &Key, parent: u64, base: u64, reason: &str) -> Result<Branch> {
        self.edit_branch(
            key,
            EditBranch::Child {
                parent,
                base,
                reason: reason.into(),
            },
        )
    }
    pub fn edit_branch_comment(&self, key: &Key, branch: &Branch, reason: &str) -> Result<Branch> {
        self.edit_branch(
            key,
            EditBranch::Comment {
                id: branch.id,
                generation: branch.generation,
                reason: reason.into(),
            },
        )
    }
    pub(in crate::team) fn edit_branch(&self, key: &Key, action: EditBranch) -> Result<Branch> {
        let (_guard, mut idx) = self.acquire()?;
        let member = idx.authorize(key, true)?;
        ensure!(member.groups.is_empty(), Problem::Scope);
        let author = member.name.clone();
        idx.enable_tracks();
        let about = |s: &str| comment(s).map(str::to_owned).map_err(|_| Problem::Invalid);
        let result = match action {
            EditBranch::Child {
                parent,
                base,
                reason,
            } => {
                let reason = about(&reason)?;
                ensure!(idx.tracks.len() < MAX_BRANCHES, Problem::Quota);
                ensure!(idx.latest(parent)? == base, Problem::Conflict);
                let first = idx.at(parent, base)?.number;
                let b = Branch {
                    id: idx.tracks.len() as u64,
                    parent: Some(parent),
                    origin: base,
                    author,
                    created: chrono::Utc::now(),
                    head: 1,
                    generation: 1,
                    reason,
                };
                idx.tracks.push(Track {
                    info: b.clone(),
                    snapshots: vec![first],
                });
                b
            }
            EditBranch::Comment {
                id,
                generation,
                reason,
            } => {
                let info = &mut idx
                    .tracks
                    .get_mut(usize::try_from(id)?)
                    .context(Problem::NotFound)?
                    .info;
                ensure!(generation == info.generation, Problem::Conflict);
                info.reason = about(&reason)?;
                info.generation = info.generation.checked_add(1).context(Problem::Quota)?;
                info.clone()
            }
        };
        self.write(&idx)?;
        Ok(result)
    }
}
