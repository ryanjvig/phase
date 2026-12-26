//! A Phyrexian symbol can be paid with 2 life (CR 107.4f). As a last resort, auto-tap
//! leaves such symbols of a spell to life and taps for the rest of its cost.
//!
//! Before, auto-tap looked for mana for every such symbol first. Beside a source with
//! "{1}, {T}: Add one mana of any color." it spent mana on the activation cost to
//! make the symbol's color, came up short, and the spell was not offered: Phyrexian
//! Metamorph ({3}{U/P}) with Mana Crypt and Talon Gates of Madara, although three
//! colorless mana and 2 life pay for it.

use engine::ai_support::legal_actions;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::types::actions::GameAction;
use engine::types::game_state::{ShardChoice, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::phase::Phase;
use engine::types::zones::Zone;
use engine::types::TargetRef;

use crate::support::shared_card_db;

use ShardChoice::{PayLife, PayMana};

struct Board {
    runner: GameRunner,
    spell: ObjectId,
    creature: ObjectId,
}

/// P0's main phase with `permanents` untapped and `spell` in hand; P1 has two
/// Grizzly Bears, so that a target is asked for before the payment.
fn board(spell: &str, permanents: &[&str], life: i32) -> Board {
    board_with_spell_in(Zone::Hand, spell, permanents, life)
}

/// As [`board`], with `spell` in `zone` and three Islands in P0's graveyard.
fn board_with_spell_in(zone: Zone, spell: &str, permanents: &[&str], life: i32) -> Board {
    let db = shared_card_db().expect("the card fixture is committed");
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain).with_life(P0, life);
    for name in permanents {
        scenario.add_real_card(P0, name, Zone::Battlefield, db);
    }
    let creature = scenario.add_real_card(P1, "Grizzly Bears", Zone::Battlefield, db);
    scenario.add_real_card(P1, "Grizzly Bears", Zone::Battlefield, db);
    for _ in 0..3 {
        scenario.add_real_card(P0, "Island", Zone::Graveyard, db);
    }
    let spell = scenario.add_real_card(P0, spell, zone, db);
    let runner = scenario.build();
    assert!(runner.state().stack.is_empty());
    assert!(matches!(
        runner.state().waiting_for,
        WaitingFor::Priority { player } if player == P0
    ));
    Board {
        runner,
        spell,
        creature,
    }
}

impl Board {
    fn offer(&self) -> Option<GameAction> {
        legal_actions(self.runner.state()).into_iter().find(
            |action| matches!(action, GameAction::CastSpell { object_id, .. } if *object_id == self.spell),
        )
    }

    /// Casts the offered spell with automatic payment, paying its life-payable
    /// symbols as `choices` says. The prompt for them must come exactly once.
    /// Returns the life paid.
    fn cast(&mut self, choices: &[ShardChoice]) -> i32 {
        let before = self.runner.life(P0);
        let offer = self.offer().expect("the spell is offered");
        let mut waiting = self
            .runner
            .act(offer)
            .expect("the offer is legal")
            .waiting_for;
        let mut prompts = 0;
        for _ in 0..4 {
            let answer = match &waiting {
                WaitingFor::Priority { .. } => break,
                WaitingFor::TargetSelection { player: P0, .. } => GameAction::ChooseTarget {
                    target: Some(TargetRef::Object(self.creature)),
                },
                WaitingFor::PhyrexianPayment {
                    player: P0, shards, ..
                } => {
                    prompts += 1;
                    assert_eq!(shards.len(), choices.len(), "{shards:?}");
                    GameAction::SubmitPhyrexianChoices {
                        choices: choices.to_vec(),
                    }
                }
                other => panic!("unexpected prompt while casting: {other:?}"),
            };
            assert!(
                legal_actions(self.runner.state()).contains(&answer),
                "{answer:?} is offered at {waiting:?}"
            );
            waiting = self
                .runner
                .act(answer)
                .expect("the answer is legal")
                .waiting_for;
        }
        assert!(
            matches!(waiting, WaitingFor::Priority { .. }),
            "{waiting:?}"
        );
        assert_eq!(prompts, 1, "one prompt for the life-payable symbols");
        assert_eq!(
            self.runner.state().objects[&self.spell].zone,
            Zone::Stack,
            "the spell is cast"
        );
        before - self.runner.life(P0)
    }

    /// The least life with which the offered cast can be completed, over every
    /// answer to every prompt; `None` when no answers complete it.
    fn least_life(&self) -> Option<i32> {
        let mut least = None;
        let offer = self.offer().expect("the spell is offered");
        let mut open = vec![(self.runner.state().clone(), offer)];
        while let Some((state, action)) = open.pop() {
            let mut runner = GameRunner::from_state(state);
            if runner.act(action).is_err() {
                continue;
            }
            if !matches!(runner.state().waiting_for, WaitingFor::Priority { .. }) {
                open.extend(
                    legal_actions(runner.state())
                        .into_iter()
                        .filter(|action| !matches!(action, GameAction::CancelCast))
                        .map(|action| (runner.state().clone(), action)),
                );
            } else if runner.state().objects[&self.spell].zone == Zone::Stack {
                let paid = self.runner.life(P0) - runner.life(P0);
                least = Some(least.map_or(paid, |least: i32| least.min(paid)));
            }
        }
        least
    }
}

#[test]
fn metamorph_is_cast_with_life_beside_a_filter_source() {
    // CR 107.4f + CR 601.2g: {3} from the colorless mana, 2 life for {U/P}.
    for permanents in [
        &["Mana Crypt", "Talon Gates of Madara"][..],
        &["Talon Gates of Madara", "Mana Crypt"],
        &["Sol Ring", "Unknown Shores"],
        // The same ability on an artifact.
        &["Mana Crypt", "Prismatic Lens"],
        // {2} for the color: Crypt and Wastes make exactly {3}.
        &["Mana Crypt", "Wastes", "Celestial Prism"],
        // K'rrik lets life pay for {B}; the {U/P} is still a printed symbol.
        &[
            "K'rrik, Son of Yawgmoth",
            "Mana Crypt",
            "Talon Gates of Madara",
        ],
        // No filter source: offered before as well.
        &["Mana Crypt", "Wastes"],
    ] {
        let mut board = board("Phyrexian Metamorph", permanents, 20);
        assert_eq!(board.cast(&[PayLife]), 2, "{permanents:?}");
    }
}

#[test]
fn dismember_leaves_one_or_both_symbols_to_life() {
    // {1}{B/P}{B/P}: Prismatic Lens alone pays {1}. At 3 life only one {B/P} can be
    // paid with life, and the Swamp pays the other.
    for (permanents, life, choices, paid) in [
        (&["Prismatic Lens"][..], 20, [PayLife, PayLife], 4),
        (&["Prismatic Lens", "Swamp"], 3, [PayLife, PayMana], 2),
        (&["Unknown Shores", "Swamp"], 3, [PayLife, PayMana], 2),
    ] {
        let mut board = board("Dismember", permanents, life);
        assert_eq!(board.cast(&choices), paid, "{permanents:?}");
    }
}

#[test]
fn a_symbol_the_sources_can_pay_costs_no_life() {
    // Mana Crypt and Sol Ring make four: one through the Gates for {U}, three for {3}.
    let mut metamorph = board(
        "Phyrexian Metamorph",
        &["Mana Crypt", "Sol Ring", "Talon Gates of Madara"],
        20,
    );
    assert_eq!(metamorph.cast(&[PayMana]), 0);
    // Apostle's Blessing is {1}{W/P}: {1} from the Birds, {W} from the Plains.
    let blessing = board("Apostle's Blessing", &["Birds of Paradise", "Plains"], 20);
    assert_eq!(blessing.least_life(), Some(0));
}

#[test]
fn life_that_cannot_be_paid_does_not_make_the_spell_payable() {
    // {1}{B/P}{B/P}: Prismatic Lens pays {1}, and two life payments need 4 life (CR 119.4).
    assert!(board("Dismember", &["Prismatic Lens"], 3).offer().is_none());
    assert!(board("Dismember", &["Prismatic Lens"], 4).offer().is_some());
    // Yasharn, Implacable Earth: "Players can't pay life or sacrifice nonland
    // permanents to cast spells or activate abilities."
    let with_yasharn = ["Prismatic Lens", "Yasharn, Implacable Earth"];
    assert!(board("Dismember", &with_yasharn, 20).offer().is_none());
    // Two mana are not three, whatever life pays.
    assert!(board("Phyrexian Metamorph", &["Mana Crypt"], 20)
        .offer()
        .is_none());
}

#[test]
fn life_the_source_costs_does_not_pay_for_symbols() {
    // Act of Aggression is {3}{R/P}{R/P}. Ancient Tomb deals 2 damage: at 5 life, 3 are
    // left, enough for one symbol, and the sources have no mana for the other.
    let sources = ["Ancient Tomb", "Prismatic Lens"];
    assert!(board("Act of Aggression", &sources, 5).offer().is_none());
    let board = board("Act of Aggression", &sources, 7);
    assert_eq!(board.least_life(), Some(6));
}

#[test]
fn a_source_to_sacrifice_costs_no_more_life_than_before() {
    // The player chooses what to sacrifice, so auto-tap may not settle for life first.
    // Each source makes mana equal to the mana value of what it sacrifices: Soldevi Adnate
    // can sacrifice itself, Priest of Yawgmoth the Lens, and Red Priest of Yawgmoth itself.
    for (permanents, life) in [
        (["Soldevi Adnate", "Talon Gates of Madara"], 0),
        (["Priest of Yawgmoth", "Prismatic Lens"], 0),
        (["Red Priest of Yawgmoth", "Shimmering Grotto"], 2),
    ] {
        let board = board("Dismember", &permanents, 20);
        assert_eq!(board.least_life(), Some(life), "{permanents:?}");
    }
}

#[test]
fn an_offered_spell_can_be_completed() {
    // `None`: not offered, because no payment is found.
    for (spell, permanents, life, paid) in [
        // {3}{R/P}{R/P} at 3 life: one symbol must be paid with mana.
        (
            "Act of Aggression",
            &["Island", "Mountain", "Plains", "Prismatic Lens"][..],
            3,
            Some(2),
        ),
        // {1}{B/P}{B/P} at 3 life: only one symbol can be paid with life, and the Prism
        // needs two mana to make the other, but the Gates make only one.
        (
            "Dismember",
            &["Celestial Prism", "Talon Gates of Madara"],
            3,
            None,
        ),
        // Pristine Talisman: "{T}: Add {C}. You gain 1 life." The choice of life is checked
        // before that life is gained; at 3 life, 2 are paid and 1 is gained.
        (
            "Phyrexian Metamorph",
            &["Pristine Talisman", "Prismatic Lens", "Wastes"],
            1,
            None,
        ),
        (
            "Phyrexian Metamorph",
            &["Pristine Talisman", "Prismatic Lens", "Wastes"],
            3,
            Some(1),
        ),
        // {2}{G}{G/U/P}{U} (CR 107.4f).
        (
            "Tamiyo, Compleated Sage",
            &["Forest", "Island", "Wastes", "Unknown Shores"],
            20,
            Some(2),
        ),
        // {4}{B}{B/P}: the Petal's sacrifice would be the player's choice.
        (
            "Vraska, Betrayal's Sting",
            &[
                "Forest",
                "Lotus Petal",
                "Talon Gates of Madara",
                "Unknown Shores",
                "Unknown Shores",
            ],
            20,
            None,
        ),
    ] {
        let board = board(spell, permanents, life);
        let completed = board
            .offer()
            .map(|_| board.least_life().expect("an offer can be completed"));
        assert_eq!(completed, paid, "{spell}: {permanents:?}");
    }
}

#[test]
fn a_spell_that_escapes_is_paid_with_life_too() {
    // Underworld Breach: "The escape cost is equal to the card's mana cost plus exile three
    // other cards from your graveyard." The cards are exiled only when the mana is paid, so
    // the mana is made on another path than for a spell from the hand.
    for permanents in [
        ["Underworld Breach", "Mana Crypt", "Talon Gates of Madara"],
        ["Underworld Breach", "Mana Crypt", "Prismatic Lens"],
    ] {
        let board = board_with_spell_in(Zone::Graveyard, "Phyrexian Metamorph", &permanents, 20);
        assert_eq!(board.least_life(), Some(2), "{permanents:?}");
    }
}
