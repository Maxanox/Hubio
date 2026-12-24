//! Which pages are still alive after a content process went away: each page
//! open at that moment is asked, the ones that say nothing are closed.

#[derive(Default)]
pub struct Probe {
    round: u64,
    /// The views asked in this round that have not answered yet.
    waiting: Vec<u64>,
}

impl Probe {
    /// Starts a round: `asked` are the views open now. Its number.
    pub fn start(&mut self, asked: Vec<u64>) -> u64 {
        self.round += 1;
        self.waiting = asked;
        self.round
    }

    pub fn answered(&mut self, round: u64, view: u64) {
        if round == self.round {
            self.waiting.retain(|v| *v != view);
        }
    }

    /// The views that said nothing; none if another round has started. A view
    /// opened during the round was never asked: it is not one of them.
    pub fn silent(&mut self, round: u64) -> Vec<u64> {
        if round == self.round {
            std::mem::take(&mut self.waiting)
        } else {
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Probe;

    #[test]
    fn only_a_page_that_was_asked_and_kept_silent_is_dead() {
        let mut probe = Probe::default();
        let round = probe.start(vec![1, 2]);
        probe.answered(round, 1);
        // View 3, opened meanwhile, is not in the list.
        assert_eq!(probe.silent(round), [2]);

        let old = probe.start(vec![1]);
        let new = probe.start(vec![1]);
        assert!(probe.silent(old).is_empty());
        probe.answered(new, 1);
        assert!(probe.silent(new).is_empty());
    }
}
