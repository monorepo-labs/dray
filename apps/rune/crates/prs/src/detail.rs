//! One pull request's own words, labels and reviewers. `usePrDetail.ts`.
//!
//! Read on pick, and again only when it moved or on refresh, never on a timer:
//! the pane's other read polls, and this answer rarely changes.

use std::collections::HashMap;

use crate::types::*;

/// The pull request in the pane.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picked {
    pub cwd: String,
    pub number: u64,
    pub url: String,
    /// The freshest any read has, so one that moved is read again.
    pub updated_at: String,
}

/// What the pane draws.
#[derive(Clone, Copy, Debug, Default)]
pub struct DetailRead<'a> {
    /// The last good answer, beside the error of a refresh that failed.
    pub detail: Option<&'a PrDetail>,
    pub error: Option<&'a PrUnavailable>,
    pub loading: bool,
}

/// A `pr_detail` call to make.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ask {
    pub id: u64,
    pub picked: Picked,
}

#[derive(Default)]
pub(crate) struct Details {
    /// By url: the `updated_at` it was read at, and the answer.
    cache: HashMap<String, (String, PrDetail)>,
    picked: Option<Picked>,
    /// The url the last failure is about.
    error: Option<(String, PrUnavailable)>,
    /// The read out for what is picked now.
    out: Option<u64>,
    last_id: u64,
    asks: Vec<Ask>,
}

impl Details {
    pub fn take_asks(&mut self) -> Vec<Ask> {
        std::mem::take(&mut self.asks)
    }

    pub fn pick(&mut self, picked: Option<Picked>) {
        if self.picked != picked {
            self.picked = picked;
            self.ask(false);
        }
    }

    pub fn refresh(&mut self) {
        self.ask(true);
    }

    fn ask(&mut self, force: bool) {
        self.out = None;
        let Some(picked) = self.picked.clone() else { return };
        let held = self.cache.get(&picked.url);
        if !force && held.is_some_and(|(at, _)| *at == picked.updated_at) {
            return;
        }
        self.last_id += 1;
        self.out = Some(self.last_id);
        self.asks.push(Ask {
            id: self.last_id,
            picked,
        });
    }

    pub fn land(&mut self, ask: Ask, answer: Result<PrDetail, PrUnavailable>) {
        let ours = self.out == Some(ask.id);
        let Picked { url, updated_at, .. } = ask.picked;
        if ours {
            self.out = None;
            self.error = answer.as_ref().err().map(|e| (url.clone(), e.clone()));
        }
        if let Ok(detail) = answer {
            self.cache.insert(url, (updated_at, detail));
        }
    }

    pub fn read(&self) -> DetailRead<'_> {
        let Some(picked) = &self.picked else {
            return DetailRead::default();
        };
        let error = self.error.as_ref().filter(|(url, _)| *url == picked.url);
        DetailRead {
            detail: self.cache.get(&picked.url).map(|(_, detail)| detail),
            error: error.map(|(_, e)| e),
            loading: self.out.is_some(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picked(url: &str, at: &str) -> Option<Picked> {
        Some(Picked {
            cwd: "/a".into(),
            number: 7,
            url: url.into(),
            updated_at: at.into(),
        })
    }

    fn detail(body: &str) -> PrDetail {
        PrDetail {
            body: body.into(),
            created_at: String::new(),
            author_avatar: None,
            labels: Vec::new(),
            reviewers: Vec::new(),
        }
    }

    fn body(d: &Details) -> Option<&str> {
        d.read().detail.map(|d| d.body.as_str())
    }

    fn one(d: &mut Details) -> Ask {
        let mut asks = d.take_asks();
        assert_eq!(asks.len(), 1);
        asks.remove(0)
    }

    #[test]
    fn reads_on_a_pick_and_again_only_when_it_moved() {
        let mut d = Details::default();
        d.pick(picked("a", "1"));
        assert!(d.read().loading);
        let ask = one(&mut d);
        d.land(ask, Ok(detail("first")));
        assert_eq!(body(&d), Some("first"));
        assert!(!d.read().loading);

        d.pick(None);
        assert_eq!(body(&d), None);
        d.pick(picked("a", "1"));
        assert!(d.take_asks().is_empty() && body(&d) == Some("first"));

        d.pick(picked("a", "2"));
        assert_eq!(body(&d), Some("first"), "the old words stay up meanwhile");
        let ask = one(&mut d);
        d.land(ask, Ok(detail("second")));
        assert_eq!(body(&d), Some("second"));
        d.refresh();
        assert_eq!(one(&mut d).picked.updated_at, "2");
    }

    #[test]
    fn a_failed_refresh_keeps_the_words_beside_its_error() {
        let mut d = Details::default();
        d.pick(picked("a", "1"));
        let ask = one(&mut d);
        d.land(ask, Ok(detail("first")));
        d.refresh();
        let ask = one(&mut d);
        d.land(ask, Err(PrUnavailable::NoCli));
        assert_eq!(body(&d), Some("first"));
        assert_eq!(d.read().error, Some(&PrUnavailable::NoCli));
    }

    #[test]
    fn an_answer_for_a_pick_left_behind_is_kept_and_not_drawn() {
        let mut d = Details::default();
        d.pick(picked("a", "1"));
        let late = one(&mut d);
        d.pick(picked("b", "1"));
        d.land(late, Ok(detail("a's")));
        assert_eq!(body(&d), None);
        assert!(d.read().loading);
        d.pick(picked("a", "1"));
        assert_eq!(body(&d), Some("a's"));
        assert!(!d.read().loading);
    }
}
