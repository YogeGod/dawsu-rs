use crate::Composer;
use dawsu_hitsounding::choke::Rules;

impl Composer {
    /// Replace the difficulty's rules as one undoable edit, including removal.
    pub fn set_choke_rules(&mut self, rules: Rules) -> bool {
        if self.hitsounds().choke_rules() == &rules {
            return false;
        }
        self.apply("Change sample stop rules", |hits| hits.set_choke_rules(rules));
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::tests::empty_composer;
    use dawsu_foundation::SampleIdentity;
    use dawsu_hitsounding::choke::{Rule, Rules};

    #[test]
    fn missing_sources_remain_editable_across_save_undo_redo_and_jumps() {
        let mut composer = empty_composer();
        let rule = Rule { digest: "cd".repeat(32), triggers: [SampleIdentity::File("pedal.wav".into())].into() };
        let rules = Rules::from([("open.wav".into(), rule)]);
        assert!(composer.set_choke_rules(rules.clone()));
        assert!(composer.dirty());
        composer.mark_saved();
        assert!(composer.set_choke_rules(Rules::new()));
        composer.undo();
        assert!(!composer.dirty());
        let version = composer.history.version();
        assert!(!composer.set_choke_rules(rules.clone()));
        assert_eq!(composer.history.version(), version);
        composer.redo();
        assert!(composer.hitsounds().choke_rules().is_empty());
        assert!(composer.dirty());
        composer.history.go_to(0);
        assert!(composer.hitsounds().choke_rules().is_empty());
        composer.history.go_to(1);
        assert_eq!(composer.hitsounds().choke_rules(), &rules);
        assert!(!composer.dirty());
    }
}
