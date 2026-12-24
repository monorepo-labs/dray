/// The New task page's browser (`lib/newTaskBrowser.ts`), held with `part_mut`.
/// Its id is the one the next task sent from that page takes, so the tabs opened
/// here are the task's once it starts.
#[derive(Clone, Debug, PartialEq)]
pub struct NewTaskBrowser {
    id: String,
    /// Whether it fills the page, in place of the composer.
    pub lit: bool,
    /// The composer's project, by path, for the space its profile comes from.
    pub project: Option<String>,
}

impl Default for NewTaskBrowser {
    fn default() -> Self {
        NewTaskBrowser {
            id: crate::new_id(),
            lit: false,
            project: None,
        }
    }
}

impl NewTaskBrowser {
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Hands the id to the task being sent and readies a fresh one, so the page
    /// opens empty again behind it.
    pub fn take(&mut self) -> String {
        let project = self.project.clone();
        let fresh = NewTaskBrowser {
            project,
            ..Default::default()
        };
        std::mem::replace(self, fresh).id
    }

    /// Puts a taken id back after a send that made no task, so the tabs and the
    /// profile picked under it come back for the retry.
    pub fn give_back(&mut self, taken: String) {
        self.id = taken;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_send_takes_the_id_and_a_failed_one_gives_it_back() {
        let mut b = NewTaskBrowser {
            lit: true,
            ..Default::default()
        };
        let first = b.id().to_string();
        let taken = b.take();
        assert_eq!(taken, first);
        assert_ne!(b.id(), first);
        assert!(!b.lit);
        b.give_back(taken);
        assert_eq!(b.id(), first);
    }
}
