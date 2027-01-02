//! The `limit + when + effects` rule model: what a `[[rule]]`, an
//! `[[answer.rule]]` and an answer's `rewards` are made of. This is only the
//! grammar; `hut-core` (`src/rules.rs`) gives it its meaning. See the README
//! § Rules for how to write one.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::PuzzleBehavior;

/// How often something may happen for one team.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Limit {
    /// Once in each Team Version: a restart makes it available again.
    PerVersion,
    /// Once, ever. A restart does not reset it.
    Once,
    /// Every time.
    Repeatable,
}

/// The game currencies a reward can be paid in. `hut-core` maps each to one
/// of its registered currencies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Currency {
    Silver,
    Gold,
    WrongAnswerChance,
}

/// One entry of an answer's `rewards`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reward {
    pub currency: Currency,
    pub amount: i64,
    pub limit: Limit,
}

/// Which attempts of a team a per-team counter spans.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CounterScope {
    /// Reads as 0 again after a restart.
    PerVersion,
    /// Keeps its value across restarts.
    CrossVersion,
}

/// A `[[counter]]` entry: declares one per-team counter. Ids are global, so
/// any puzzle's rules can use it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CounterDef {
    pub id: i32,
    pub scope: CounterScope,
}

/// Reads a per-team counter. Every test given must hold; at least one is
/// required.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CounterTest {
    pub id: i32,
    pub at_least: Option<i64>,
    pub at_most: Option<i64>,
    /// Holds on every n-th value. Never on 0, which every counter starts at.
    pub multiple_of: Option<i64>,
}

/// Like [`CounterTest`], for a counter shared by all teams (`hut_ledger`'s
/// `CounterKey`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GlobalCounterTest {
    pub id: i32,
    pub sub: i32,
    pub at_least: Option<i64>,
    pub at_most: Option<i64>,
    pub multiple_of: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Solved {
    pub of: Vec<i32>,
    /// How many of them; all when omitted.
    pub at_least: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Condition {
    All(Vec<Condition>),
    Any(Vec<Condition>),
    Not(Box<Condition>),
    /// Puzzles solved in the current Team Version.
    Solved(Solved),
    Counter(CounterTest),
    GlobalCounter(GlobalCounterTest),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Store {
    pub counter: i32,
    pub value: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplyDelta {
    pub counter: i32,
    pub delta: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Solve(i32),
    Unlock(i32),
    Grant(i32),
    /// A patch of the puzzle whose `content.toml` this is in.
    Patch(i32),
    /// Replaces the response's message; the last one wins.
    Message(String),
    Reward(Currency, i64),
    Store(Store),
    ApplyDelta(ApplyDelta),
}

/// A `[[rule]]` (considered whenever something its `when` reads was written)
/// or an `[[answer.rule]]` (considered whenever that answer is submitted).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// Unique across the manifest. Required unless `limit` is `repeatable`,
    /// and for every `[[rule]]`. Changing it makes a used-up limit available
    /// again.
    pub id: Option<i32>,
    pub limit: Limit,
    /// Required for a `[[rule]]`; an `[[answer.rule]]` may leave it out.
    pub when: Option<Condition>,
    pub effects: Vec<Effect>,
}

/// Everything wrong with the rules, counters and rewards of a whole
/// manifest, as `(puzzle id, message)`. Used by both `manifest_check` and
/// `hut-core` at startup, so what passes CI also starts. Resource ids are
/// left to those two, since this doesn't see the content half.
pub fn problems<'a>(puzzles: impl IntoIterator<Item = &'a PuzzleBehavior>) -> Vec<(i32, String)> {
    let puzzles: Vec<&PuzzleBehavior> = puzzles.into_iter().collect();
    let mut problems = Vec::new();

    let mut counters = BTreeSet::new();
    for p in &puzzles {
        for counter in &p.counter {
            if !counters.insert(counter.id) {
                problems.push((p.id, format!("counter {} is declared twice", counter.id)));
            }
        }
    }
    let known = Known {
        counters,
        puzzles: puzzles.iter().map(|p| p.id).collect(),
    };

    let mut rule_ids: BTreeMap<i32, i32> = BTreeMap::new();
    for p in &puzzles {
        let mut report = |message: String| problems.push((p.id, message));
        let mut check_rule = |name: String, rule: &Rule, top_level: bool| {
            match rule.id {
                Some(id) => {
                    if let Some(first) = rule_ids.insert(id, p.id) {
                        report(format!(
                            "{name}: rule id {id} is already used in puzzle {first}"
                        ));
                    }
                }
                None if top_level => report(format!("{name} needs an `id`")),
                None if rule.limit != Limit::Repeatable => {
                    report(format!("{name} needs an `id` to keep track of its `limit`"))
                }
                None => {}
            }
            match &rule.when {
                Some(when) => {
                    for message in known.check_condition(when) {
                        report(format!("{name} {message}"));
                    }
                }
                None if top_level => report(format!("{name} needs a `when`")),
                None => {}
            }
            for effect in &rule.effects {
                if let Some(message) = known.check_effect(effect, p) {
                    report(format!("{name} {message}"));
                }
            }
        };
        for (index, rule) in p.rule.iter().enumerate() {
            check_rule(format!("rule #{}", index + 1), rule, true);
        }
        for (answer_index, answer) in p.answer.iter().enumerate() {
            for (index, rule) in answer.rule.iter().enumerate() {
                let name = format!("answer #{} rule #{}", answer_index + 1, index + 1);
                check_rule(name, rule, false);
            }
        }

        for (index, answer) in p.answer.iter().enumerate() {
            let name = format!("answer #{}", index + 1);
            if answer.rewards.iter().any(|r| r.amount <= 0) {
                report(format!("{name} has a reward that isn't positive"));
            }
            if answer.idempotency.is_none()
                && answer.rewards.iter().any(|r| r.limit != Limit::Repeatable)
            {
                report(format!(
                    "{name} needs an `idempotency` id to keep track of its rewards' `limit`"
                ));
            }
        }
    }
    problems
}

/// What the whole manifest defines.
struct Known {
    counters: BTreeSet<i32>,
    puzzles: BTreeSet<i32>,
}

impl Known {
    fn counter(&self, id: i32) -> Option<String> {
        (!self.counters.contains(&id))
            .then(|| format!("uses counter {id}, which no `[[counter]]` declares"))
    }

    fn puzzle(&self, id: i32) -> Option<String> {
        (!self.puzzles.contains(&id)).then(|| format!("refers to puzzle {id}, which doesn't exist"))
    }

    fn check_condition(&self, condition: &Condition) -> Vec<String> {
        let check_test = |at_least: Option<i64>, at_most: Option<i64>, multiple_of: Option<i64>| {
            if at_least.is_none() && at_most.is_none() && multiple_of.is_none() {
                Some("has a counter condition that tests nothing".to_string())
            } else if multiple_of.is_some_and(|n| n <= 0) {
                Some("has a `multiple_of` that isn't positive".to_string())
            } else {
                None
            }
        };
        match condition {
            Condition::All(of) | Condition::Any(of) => {
                let empty = of
                    .is_empty()
                    .then(|| "has an empty `all`/`any`".to_string());
                empty
                    .into_iter()
                    .chain(of.iter().flat_map(|c| self.check_condition(c)))
                    .collect()
            }
            Condition::Not(inner) => self.check_condition(inner),
            Condition::Solved(solved) => {
                let distinct: BTreeSet<_> = solved.of.iter().collect();
                let needed = solved.at_least.unwrap_or(distinct.len());
                let impossible =
                    (needed == 0 || needed > distinct.len() || distinct.len() != solved.of.len())
                        .then(|| {
                            format!(
                                "asks for {needed} solved out of {} distinct puzzle(s), {} listed",
                                distinct.len(),
                                solved.of.len()
                            )
                        });
                solved
                    .of
                    .iter()
                    .filter_map(|&id| self.puzzle(id))
                    .chain(impossible)
                    .collect()
            }
            Condition::Counter(t) => self
                .counter(t.id)
                .into_iter()
                .chain(check_test(t.at_least, t.at_most, t.multiple_of))
                .collect(),
            Condition::GlobalCounter(t) => check_test(t.at_least, t.at_most, t.multiple_of)
                .into_iter()
                .collect(),
        }
    }

    fn check_effect(&self, effect: &Effect, puzzle: &PuzzleBehavior) -> Option<String> {
        match effect {
            Effect::Solve(id) | Effect::Unlock(id) => self.puzzle(*id),
            Effect::Patch(id) => (!puzzle.patch.iter().any(|p| p.patch_id == *id)).then(|| {
                format!(
                    "applies patch {id}, which puzzle {} doesn't define",
                    puzzle.id
                )
            }),
            Effect::Store(Store { counter, .. })
            | Effect::ApplyDelta(ApplyDelta { counter, .. }) => self.counter(*counter),
            Effect::Reward(_, amount) => {
                (*amount <= 0).then(|| "has a reward that isn't positive".to_string())
            }
            Effect::Grant(_) | Effect::Message(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn puzzle(rules: &str) -> PuzzleBehavior {
        toml::from_str(&format!(
            "id = 1\ntitle = \"One\"\nbase_resource = 100\n{rules}"
        ))
        .unwrap()
    }

    fn messages(rules: &str) -> Vec<String> {
        problems([&puzzle(rules)])
            .into_iter()
            .map(|(_, message)| message)
            .collect()
    }

    const VALID: &str = r#"
[[patch]]
patch_id = 5

[[counter]]
id = 1
scope = "cross_version"

[[rule]]
id = 10
limit = "once"
when = { any = [
    { solved = { of = [1] } },
    { not = { counter = { id = 1, at_least = 3, multiple_of = 2 } } },
    { all = [{ global_counter = { id = 5000, sub = 1, at_most = 9 } }] },
] }
effects = [
    { solve = 1 }, { unlock = 1 }, { grant = 100 }, { patch = 5 },
    { message = "hi" }, { reward = ["GOLD", 5] },
    { store = { counter = 1, value = 0 } },
    { apply_delta = { counter = 1, delta = -1 } },
]

[[answer]]
answer = "x"
idempotency = 1
rewards = [
    { currency = "SILVER", amount = 10, limit = "per_version" },
    { currency = "GOLD", amount = 5, limit = "once" },
]
[[answer.rule]]
limit = "repeatable"
effects = [{ apply_delta = { counter = 1, delta = 1 } }]
"#;

    #[test]
    fn every_construct_parses_and_survives_the_generated_file() {
        let parsed = puzzle(VALID);
        assert_eq!(problems([&parsed]), []);
        let rendered = toml::to_string_pretty(&parsed).unwrap();
        let reparsed: PuzzleBehavior = toml::from_str(&rendered).unwrap();
        assert_eq!(format!("{reparsed:?}"), format!("{parsed:?}"));
    }

    #[test]
    fn reports_rules_that_cannot_work() {
        assert_eq!(
            messages(&VALID.replace("of = [1]", "of = [1, 2], at_least = 3")),
            [
                "rule #1 refers to puzzle 2, which doesn't exist",
                "rule #1 asks for 3 solved out of 2 distinct puzzle(s), 2 listed"
            ]
        );
        assert_eq!(
            messages(&VALID.replace("{ patch = 5 }", "{ patch = 6 }")),
            ["rule #1 applies patch 6, which puzzle 1 doesn't define"]
        );
        assert_eq!(
            messages(&VALID.replace("counter = 1, delta = 1", "counter = 2, delta = 1")),
            ["answer #1 rule #1 uses counter 2, which no `[[counter]]` declares"]
        );
        assert_eq!(
            messages(&VALID.replace("limit = \"repeatable\"", "limit = \"once\"")),
            ["answer #1 rule #1 needs an `id` to keep track of its `limit`"]
        );
        assert_eq!(
            messages(&VALID.replace("limit = \"repeatable\"", "id = 10\nlimit = \"once\"")),
            ["answer #1 rule #1: rule id 10 is already used in puzzle 1"]
        );
        assert_eq!(
            messages(&VALID.replace("idempotency = 1\n", "")),
            ["answer #1 needs an `idempotency` id to keep track of its rewards' `limit`"]
        );
        assert_eq!(
            messages(&VALID.replace("sub = 1, at_most = 9", "sub = 1")),
            ["rule #1 has a counter condition that tests nothing"]
        );
    }

    #[test]
    fn rejects_unknown_currencies_and_keys() {
        for broken in [
            VALID.replace("\"GOLD\", 5", "\"gold\", 5"),
            VALID.replace("at_least = 3", "atleast = 3"),
        ] {
            let raw = format!("id = 1\ntitle = \"One\"\nbase_resource = 100\n{broken}");
            assert!(toml::from_str::<PuzzleBehavior>(&raw).is_err());
        }
    }
}
