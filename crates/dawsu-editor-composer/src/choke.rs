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
#[path = "../../../tests/crates/dawsu-editor-composer/unit/choke.rs"]
mod tests;
