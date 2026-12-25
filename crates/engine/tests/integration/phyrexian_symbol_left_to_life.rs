//! A Phyrexian symbol can be paid with 2 life (CR 107.4f). Where auto-tap finds no mana
//! for every symbol, but pays the rest of the cost without a sacrifice, the symbol is
//! left to life. Payments that auto-tap doesn't find for the rest are still not offered.
//!
//! Auto-tap looked for mana for every such symbol first. Beside a source with
//! "{1}, {T}: Add one mana of any color." it spent mana on the activation cost to
//! make the symbol's color, came up short, and the spell was not offered. Phyrexian
//! Metamorph ({3}{U/P}) with Mana Crypt and Talon Gates of Madara is the smallest
//! case: three colorless mana and 2 life pay for it.

use engine::ai_support::legal_actions;
use engine::game::mana_sources::activatable_mana_actions_for_player;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::types::actions::GameAction;
use engine::types::game_state::{CastPaymentMode, ShardChoice, ShardOptions, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::mana::{ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::zones::Zone;
use engine::types::{PlayerId, TargetRef};

use crate::support::shared_card_db;

use ShardChoice::{PayLife, PayMana};

struct Board {
    runner: GameRunner,
    spell: ObjectId,
    creature: ObjectId,
}

/// P0's main phase with `permanents` untapped and `spell` in hand; P1 has a
/// Grizzly Bears to target.
fn board(spell: &str, permanents: &[&str], life: i32) -> Board {
    board_with(spell, permanents, &[], life)
}

/// As [`board`], with `others`: further cards of either player.
fn board_with(
    spell: &str,
    permanents: &[&str],
    others: &[(PlayerId, &str, Zone)],
    life: i32,
) -> Board {
    let db = shared_card_db().expect("the card fixture is committed");
    let mut scenario = GameScenario::new();
    scenario.at_phase(Phase::PreCombatMain).with_life(P0, life);
    for name in permanents {
        scenario.add_real_card(P0, name, Zone::Battlefield, db);
    }
    for &(player, name, zone) in others {
        scenario.add_real_card(player, name, zone, db);
    }
    let creature = scenario.add_real_card(P1, "Grizzly Bears", Zone::Battlefield, db);
    let spell = scenario.add_real_card(P0, spell, Zone::Hand, db);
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
        self.least_life_with(|_| true)
    }

    /// `least_life` over the answers that `allowed` lets through.
    fn least_life_with(&self, allowed: impl Fn(&GameAction) -> bool) -> Option<i32> {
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
                        .filter(&allowed)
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
        // No filter source: offered before as well.
        &["Mana Crypt", "Wastes"],
    ] {
        let mut board = board("Phyrexian Metamorph", permanents, 20);
        assert_eq!(board.cast(&[PayLife]), 2, "{permanents:?}");
    }
}

#[test]
fn a_symbol_the_sources_can_pay_costs_no_life() {
    // Mana Crypt and Sol Ring make four: one through the Gates for {U}, three for {3}.
    let mut board = board(
        "Phyrexian Metamorph",
        &["Mana Crypt", "Sol Ring", "Talon Gates of Madara"],
        20,
    );
    assert_eq!(board.cast(&[PayMana]), 0);
}

#[test]
fn dismember_leaves_only_as_many_symbols_to_life_as_needed() {
    // {1}{B/P}{B/P}: Prismatic Lens alone pays {1}; a Swamp beside it pays one {B/P}.
    for (permanents, choices, life) in [
        (&["Prismatic Lens"][..], [PayLife, PayLife], 4),
        (&["Prismatic Lens", "Swamp"], [PayMana, PayLife], 2),
        (&["Prismatic Lens", "Swamp"], [PayLife, PayLife], 4),
        (&["Unknown Shores", "Swamp"], [PayMana, PayLife], 2),
        // One mana of the Ring goes through the Lens, the other pays {1}.
        (&["Sol Ring", "Prismatic Lens"], [PayMana, PayLife], 2),
    ] {
        let mut board = board("Dismember", permanents, 20);
        assert_eq!(board.cast(&choices), life, "{permanents:?}");
    }
}

#[test]
fn krrik_lets_life_pay_black_symbols_beside_a_filter_source() {
    // K'rrik, Son of Yawgmoth: "For each {B} in a cost, you may pay 2 life rather
    // than pay that mana." Phyrexian Arena is {1}{B}{B}.
    let mut board = board(
        "Phyrexian Arena",
        &["K'rrik, Son of Yawgmoth", "Unknown Shores"],
        20,
    );
    assert_eq!(board.cast(&[PayLife, PayLife]), 4);
    // The Ring pays {1} and, through Unknown Shores, one {B}.
    let mut board = self::board(
        "Phyrexian Arena",
        &["K'rrik, Son of Yawgmoth", "Sol Ring", "Unknown Shores"],
        20,
    );
    assert_eq!(board.cast(&[PayMana, PayLife]), 2);
}

#[test]
fn life_that_cannot_be_paid_does_not_make_the_spell_payable() {
    let sources = ["Mana Crypt", "Talon Gates of Madara"];
    // CR 119.4: 2 life can be paid only with 2 or more.
    assert!(board("Phyrexian Metamorph", &sources, 1).offer().is_none());
    assert!(board("Phyrexian Metamorph", &sources, 3).offer().is_some());
    // Yasharn, Implacable Earth: "Players can't pay life or sacrifice nonland
    // permanents to cast spells or activate abilities."
    let with_yasharn = [sources[0], sources[1], "Yasharn, Implacable Earth"];
    assert!(board("Phyrexian Metamorph", &with_yasharn, 20)
        .offer()
        .is_none());
    // Two mana are not three, whatever life pays.
    assert!(board("Phyrexian Metamorph", &["Mana Crypt"], 20)
        .offer()
        .is_none());
    // Two life payments need 4 life (CR 119.4 for each).
    assert!(board("Dismember", &["Prismatic Lens"], 3).offer().is_none());
}

#[test]
fn life_the_source_costs_does_not_pay_for_symbols() {
    // Ancient Tomb deals 2 damage. At 5 life, 3 are left: enough for one {B/P},
    // so the other needs the Lens, and Tomb's second mana pays {1}.
    let mut board = board("Dismember", &["Ancient Tomb", "Prismatic Lens"], 5);
    assert_eq!(board.cast(&[PayMana, PayLife]), 4);
}

#[test]
fn floating_mana_goes_through_the_filter_source() {
    let mut board = board("Dismember", &["Prismatic Lens"], 20);
    let source = board.creature;
    let colorless = ManaUnit::new(ManaType::Colorless, source, false, vec![]);
    let pool = &mut board.runner.state_mut().players[0].mana_pool;
    pool.add(colorless.clone());
    pool.add(colorless);
    assert_eq!(board.cast(&[PayMana, PayLife]), 2);
}

#[test]
fn a_payment_that_stops_at_a_replacement_choice_keeps_its_plan() {
    // Lotus Petal pays {U/P}, but two effects would exile it and P0 orders them
    // (CR 616.1). The mana is only missing until the answer: no life is needed.
    let mut board = board_with(
        "Phyrexian Metamorph",
        &["Wastes", "Wastes", "Wastes", "Lotus Petal"],
        &[
            (P1, "Rest in Peace", Zone::Battlefield),
            (P1, "Leyline of the Void", Zone::Battlefield),
        ],
        20,
    );
    let cast = GameAction::CastSpell {
        object_id: board.spell,
        card_id: board.runner.state().objects[&board.spell].card_id,
        targets: vec![],
        payment_mode: CastPaymentMode::Auto,
    };
    let waiting = board.runner.act(cast).expect("payable").waiting_for;
    assert!(
        matches!(waiting, WaitingFor::ReplacementChoice { player: P0, .. }),
        "the Petal's sacrifice asks first: {waiting:?}"
    );
    let waiting = board
        .runner
        .act(GameAction::ChooseReplacement { index: 0 })
        .expect("either order")
        .waiting_for;
    assert!(
        matches!(waiting, WaitingFor::PhyrexianPayment { player: P0, .. }),
        "{waiting:?}"
    );
    let waiting = board
        .runner
        .act(GameAction::SubmitPhyrexianChoices {
            choices: vec![PayMana],
        })
        .expect("the Petal's mana is there")
        .waiting_for;
    assert!(
        matches!(waiting, WaitingFor::Priority { .. }),
        "{waiting:?}"
    );
    assert_eq!(board.runner.state().objects[&board.spell].zone, Zone::Stack);
    assert_eq!(board.runner.life(P0), 20);
}

#[test]
fn mana_that_high_tide_adds_after_the_taps_counts() {
    // High Tide: "Until end of turn, whenever a player taps an Island for mana,
    // that player adds an additional {U}." Two Islands make {U}{U}{U}{U}; one {U}
    // through Unknown Shores is Birthing Pod's {G}. {3}{G/P} needs no life.
    let mut board = board_with(
        "Birthing Pod",
        &["Island", "Island", "Island", "Unknown Shores"],
        &[(P0, "High Tide", Zone::Hand)],
        20,
    );
    let high_tide = legal_actions(board.runner.state())
        .into_iter()
        .find(|action| {
            matches!(action, GameAction::CastSpell { object_id, .. } if *object_id != board.spell)
        })
        .expect("an Island pays for High Tide");
    board.runner.act(high_tide).expect("cast High Tide");
    for _ in 0..2 {
        board
            .runner
            .act(GameAction::PassPriority)
            .expect("both players pass");
    }
    let state = board.runner.state();
    assert!(state.stack.is_empty(), "High Tide resolved");
    let tapped = state
        .battlefield
        .iter()
        .filter(|id| state.objects[id].tapped);
    assert_eq!(tapped.count(), 1, "one Island paid for it");
    assert_eq!(board.cast(&[PayMana]), 0);
}

#[test]
fn a_manual_or_sacrificial_payment_keeps_its_smaller_life_cost() {
    // Birds of Paradise makes the {U} and the Wastes the {3}; Krark-Clan Ironworks
    // ("Sacrifice an artifact: Add {C}{C}.") makes mana for the filter source.
    // Both need the player, so the payment may not settle for life by itself.
    for (spell, permanents, life) in [
        (
            "Phyrexian Metamorph",
            &[
                "Wastes",
                "Wastes",
                "Wastes",
                "Birds of Paradise",
                "Celestial Prism",
            ][..],
            0,
        ),
        (
            "Phyrexian Metamorph",
            &[
                "Mana Crypt",
                "Talon Gates of Madara",
                "Krark-Clan Ironworks",
            ],
            0,
        ),
        ("Dismember", &["Prismatic Lens", "Krark-Clan Ironworks"], 2),
    ] {
        let board = board(spell, permanents, 20);
        assert_eq!(board.least_life(), Some(life), "{spell}: {permanents:?}");
    }
}

#[test]
fn offers_beside_several_filter_sources_can_be_completed() {
    // One colored symbol is left to life while the sources make another, or while a
    // sacrificial source is needed. `None`: no offer.
    for (spell, permanents, life) in [
        (
            "Act of Aggression",
            &[
                "Talon Gates of Madara",
                "Unknown Shores",
                "Dimir Aqueduct",
                "Celestial Prism",
            ][..],
            None,
        ),
        (
            "Norn's Annex",
            &[
                "Celestial Prism",
                "Wastes",
                "Unknown Shores",
                "Izzet Signet",
                "Izzet Signet",
            ],
            Some(4),
        ),
        (
            "Tamiyo, Compleated Sage",
            &["Forest", "Wastes", "Unknown Shores", "Lotus Petal"],
            None,
        ),
        (
            "Tamiyo, Compleated Sage",
            &["Forest", "Island", "Wastes", "Unknown Shores"],
            Some(2),
        ),
    ] {
        let board = board(spell, permanents, 20);
        let paid = board
            .offer()
            .map(|_| board.least_life().expect("an offer can be completed"));
        assert_eq!(paid, life, "{spell}: {permanents:?}");
    }
}

#[test]
fn a_chosen_x_keeps_the_manual_route_with_less_life() {
    // Exsanguinate is {X}{B}{B}, and K'rrik lets life pay each {B}. Two boards make one
    // {B} for 2 life, not 4: a Sol Ring through Celestial Prism ("{2}, {T}"), or
    // Springleaf Drum, which taps K'rrik and is never tapped automatically. On the third
    // no life is needed: Lazotep Quarry sacrifices K'rrik for {G}, and Verdant Eidolon
    // turns it into {B}{B}{B}. The payment step opens after X is chosen, so that the
    // player can pay by hand.
    let krrik = "K'rrik, Son of Yawgmoth";
    for (permanents, x) in [
        (&[krrik, "Celestial Prism", "Sol Ring", "Sol Ring"][..], 2),
        (
            &[
                krrik,
                "Plains",
                "Prismatic Lens",
                "Springleaf Drum",
                "Wastes",
            ],
            3,
        ),
        (&[krrik, "Lazotep Quarry", "Verdant Eidolon"], 1),
    ] {
        let mut board = board("Exsanguinate", permanents, 20);
        let offer = board.offer().expect("the spell is offered");
        let waiting = board.runner.act(offer).expect("legal").waiting_for;
        assert!(
            matches!(waiting, WaitingFor::ChooseXValue { .. }),
            "{waiting:?}"
        );
        let waiting = board
            .runner
            .act(GameAction::ChooseX { value: x })
            .expect("payable")
            .waiting_for;
        assert!(
            matches!(waiting, WaitingFor::ManaPayment { player: P0, .. }),
            "{permanents:?}: {waiting:?}"
        );
    }
}

#[test]
fn an_ability_is_activated_with_life_beside_a_filter_source() {
    // Pyretic Prankster, "{3}{B/P}: Transform this creature.": {3} from the colorless
    // mana, 2 life for {B/P}. CR 119.4: not at 1 life.
    for sources in [
        ["Mana Crypt", "Talon Gates of Madara"],
        ["Sol Ring", "Unknown Shores"],
    ] {
        let permanents = ["Pyretic Prankster", sources[0], sources[1]];
        for life in [20, 1] {
            let mut board = board("Murder", &permanents, life);
            let state = board.runner.state();
            let prankster = state
                .battlefield
                .iter()
                .copied()
                .find(|id| state.objects[id].name == "Pyretic Prankster")
                .expect("on the battlefield");
            let offer = legal_actions(state).into_iter().find(|action| {
                matches!(action, GameAction::ActivateAbility { source_id, .. } if *source_id == prankster)
            });
            if life == 1 {
                assert!(offer.is_none(), "{sources:?}");
                continue;
            }
            let offer = offer.expect("the ability is offered");
            let waiting = board.runner.act(offer).expect("legal").waiting_for;
            assert!(
                matches!(&waiting, WaitingFor::PhyrexianPayment { player: P0, shards, .. }
                    if shards.len() == 1),
                "{waiting:?}"
            );
            let choices = vec![PayLife];
            board
                .runner
                .act(GameAction::SubmitPhyrexianChoices { choices })
                .expect("payable");
            assert_eq!(board.runner.life(P0), 18, "{sources:?}");
            assert_eq!(board.runner.state().stack.len(), 1, "{sources:?}");
            board.runner.advance_until_stack_empty();
            assert!(board.runner.state().objects[&prankster].transformed);
        }
    }
}

#[test]
fn a_chosen_x_of_an_ability_keeps_the_manual_route_with_less_life() {
    // Krumar Initiate's ability costs {X}{B}, {T} and X life. The board is the third one
    // of `a_chosen_x_keeps_the_manual_route_with_less_life`: mana can pay the {B}.
    let mut board = board(
        "Murder",
        &[
            "K'rrik, Son of Yawgmoth",
            "Lazotep Quarry",
            "Verdant Eidolon",
            "Krumar Initiate",
        ],
        20,
    );
    let state = board.runner.state();
    let initiate = state
        .battlefield
        .iter()
        .copied()
        .find(|id| state.objects[id].name == "Krumar Initiate")
        .expect("on the battlefield");
    let offer = legal_actions(state)
        .into_iter()
        .find(|action| {
            matches!(action, GameAction::ActivateAbility { source_id, .. } if *source_id == initiate)
        })
        .expect("the ability is offered");
    let waiting = board.runner.act(offer).expect("legal").waiting_for;
    assert!(
        matches!(waiting, WaitingFor::ChooseXValue { .. }),
        "{waiting:?}"
    );
    let waiting = board
        .runner
        .act(GameAction::ChooseX { value: 1 })
        .expect("payable")
        .waiting_for;
    assert!(
        matches!(waiting, WaitingFor::ManaPayment { player: P0, .. }),
        "{waiting:?}"
    );
}

#[test]
fn an_ability_payable_by_hand_with_mana_is_not_offered_for_life() {
    // Pyretic Prankster, "{3}{B/P}: Transform this creature.": The Great Henge adds {G}{G}
    // and the Swamps {B}{B}{B}, but automatic payment spends two of them in Celestial Prism.
    // The Henge also gains 2 life, so the ability is offered with manual payment.
    for life in [20, 2] {
        let board = board(
            "Murder",
            &[
                "Pyretic Prankster",
                "Celestial Prism",
                "The Great Henge",
                "Swamp",
                "Swamp",
                "Swamp",
            ],
            life,
        );
        let state = board.runner.state();
        let modes: Vec<_> = legal_actions(state)
            .into_iter()
            .filter_map(|action| match action {
                GameAction::ActivateAbility {
                    source_id,
                    payment_mode,
                    ..
                } if state.objects[&source_id].name == "Pyretic Prankster" => Some(payment_mode),
                _ => None,
            })
            .collect();
        assert_eq!(modes, [CastPaymentMode::Manual], "at {life} life");
    }
}

/// The offered suspend of `board`'s card.
fn suspend_offer(board: &Board) -> GameAction {
    legal_actions(board.runner.state())
        .into_iter()
        .find(|action| {
            matches!(action, GameAction::ActivateAbility { source_id, .. } if *source_id == board.spell)
        })
        .expect("the suspend is offered")
}

#[test]
fn a_suspend_payable_by_hand_with_less_life_opens_the_payment_step() {
    // CR 116.2f + CR 702.62a: mana that only pays by hand, as in
    // `a_chosen_x_keeps_the_manual_route_with_less_life`: Lazotep Quarry makes {G}, and
    // Verdant Eidolon turns it into {B}{B}{B}.
    let krrik = "K'rrik, Son of Yawgmoth";
    // Living End, "Suspend 3—{2}{B}{B}": automatic payment would take 4 life.
    let living_end = board(
        "Living End",
        &[krrik, "Lazotep Quarry", "Verdant Eidolon", "Wastes"],
        20,
    );
    let offer = suspend_offer(&living_end);
    assert!(
        matches!(
            offer,
            GameAction::ActivateAbility {
                payment_mode: CastPaymentMode::Manual,
                ..
            }
        ),
        "{offer:?}"
    );
    // Roiling Horror, "Suspend X—{X}{B}{B}{B}".
    let mut horror = board(
        "Roiling Horror",
        &[
            krrik,
            "Grizzly Bears",
            "Lazotep Quarry",
            "Verdant Eidolon",
            "Wastes",
            "Wastes",
        ],
        20,
    );
    let offer = suspend_offer(&horror);
    let waiting = horror.runner.act(offer).expect("legal").waiting_for;
    assert!(
        matches!(waiting, WaitingFor::ChooseXValue { .. }),
        "{waiting:?}"
    );
    let waiting = horror
        .runner
        .act(GameAction::ChooseX { value: 3 })
        .expect("payable")
        .waiting_for;
    assert!(
        matches!(waiting, WaitingFor::ManaPayment { player: P0, .. }),
        "{waiting:?}"
    );
}

#[test]
fn confirming_a_suspend_without_the_mana_takes_no_life() {
    // Roiling Horror, "Suspend X—{X}{B}{B}{B}": with X = 3 the Lens and the Wastes make
    // only {3}. The payment step opens, and confirming it as it is must be refused.
    let mut board = board(
        "Roiling Horror",
        &[
            "K'rrik, Son of Yawgmoth",
            "Prismatic Lens",
            "Wastes",
            "Wastes",
        ],
        20,
    );
    let offer = suspend_offer(&board);
    board.runner.act(offer).expect("legal");
    let waiting = board
        .runner
        .act(GameAction::ChooseX { value: 3 })
        .expect("within the limit of the sources")
        .waiting_for;
    assert!(
        matches!(waiting, WaitingFor::ManaPayment { player: P0, .. }),
        "{waiting:?}"
    );
    assert!(board.runner.act(GameAction::PassPriority).is_err());
    assert_eq!(board.runner.life(P0), 20);
    assert!(matches!(
        board.runner.state().waiting_for,
        WaitingFor::ManaPayment { player: P0, .. }
    ));
}

#[test]
fn a_manual_suspend_offers_only_the_mana_in_the_pool() {
    // Suspended Sentence, "Suspend 3—{1}{B}". The player taps the Wastes and confirms.
    // A manual suspend taps nothing more, so the untapped Swamp can't pay the {B}.
    let mut board = board(
        "Suspended Sentence",
        &["K'rrik, Son of Yawgmoth", "Wastes", "Swamp"],
        20,
    );
    let mut offer = suspend_offer(&board);
    if let GameAction::ActivateAbility { payment_mode, .. } = &mut offer {
        *payment_mode = CastPaymentMode::Manual;
    }
    let waiting = board.runner.act(offer).expect("legal").waiting_for;
    assert!(
        matches!(waiting, WaitingFor::ManaPayment { player: P0, .. }),
        "{waiting:?}"
    );
    let state = board.runner.state();
    let tap = activatable_mana_actions_for_player(state, P0)
        .into_iter()
        .find(|action| match action {
            GameAction::TapLandForMana { selection, .. }
            | GameAction::ActivateManaSource { selection } => {
                state.objects[&selection.source.object_id].name == "Wastes"
            }
            _ => false,
        })
        .expect("the Wastes can be tapped");
    board.runner.act(tap).expect("the Wastes add {C}");
    let waiting = board
        .runner
        .act(GameAction::PassPriority)
        .expect("life pays the rest")
        .waiting_for;
    let WaitingFor::PhyrexianPayment { shards, .. } = waiting else {
        panic!("{waiting:?}");
    };
    assert_eq!(shards.len(), 1);
    assert_eq!(shards[0].options, ShardOptions::LifeOnly);
    board
        .runner
        .act(GameAction::SubmitPhyrexianChoices {
            choices: vec![PayLife],
        })
        .expect("2 life for {B}");
    assert_eq!(board.runner.life(P0), 18);
    assert_eq!(board.runner.state().objects[&board.spell].zone, Zone::Exile);
}

#[test]
fn a_modal_spell_beside_a_filter_source_can_choose_its_modes() {
    // Abrade is {1}{R}: one Wastes pays Unknown Shores for {R}, the other pays {1}.
    // Its two single-target modes are legal, so both must be payable once announced.
    let mut board = board_with(
        "Abrade",
        &["Wastes", "Wastes", "Unknown Shores"],
        &[(P1, "Sol Ring", Zone::Battlefield)],
        20,
    );
    let offer = board.offer().expect("the spell is offered");
    let waiting = board.runner.act(offer).expect("legal").waiting_for;
    assert!(
        matches!(waiting, WaitingFor::ModeChoice { .. }),
        "{waiting:?}"
    );
    let modes = legal_actions(board.runner.state())
        .into_iter()
        .filter(|action| matches!(action, GameAction::SelectModes { .. }));
    assert_eq!(modes.count(), 2);
}

#[test]
fn the_sacrificial_source_is_chosen_before_symbols_are_left_to_life() {
    // Norn's Annex is {3}{W/P}{W/P}. The Petal pays one {W/P} and the other three
    // sources {3}: 2 life. The choice of the Petal comes first, with nothing spent.
    let permanents = [
        "Cascading Cataracts",
        "Izzet Signet",
        "Lotus Petal",
        "Unknown Shores",
    ];
    let mut board = board("Norn's Annex", &permanents, 20);
    let offer = board.offer().expect("the spell is offered");
    let waiting = board.runner.act(offer).expect("legal").waiting_for;
    assert!(
        matches!(waiting, WaitingFor::ManaSourceSelection { player: P0, .. }),
        "{waiting:?}"
    );
    let state = board.runner.state();
    let untapped = state.battlefield.iter().filter(|id| {
        let object = &state.objects[id];
        permanents.contains(&object.name.as_str()) && !object.tapped
    });
    assert_eq!(untapped.count(), permanents.len());
}

#[test]
fn a_mana_source_that_costs_black_itself_ends_the_search() {
    // K'rrik lets life pay the {U/B} of Sunken Ruins and the {B} of Blood Celebrant too.
    // Where neither mana nor life pays it, the source is no source, and the search for
    // symbols to leave to life must not start again from its own cost.
    let krrik = "K'rrik, Son of Yawgmoth";
    let yasharn = [(P1, "Yasharn, Implacable Earth", Zone::Battlefield)];
    for (spell, source, others, life) in [
        ("Murder", "Sunken Ruins", &[][..], 1),
        ("Murder", "Blood Celebrant", &[], 1),
        ("Murder", "Sunken Ruins", &yasharn, 20),
    ] {
        let board = board_with(spell, &[krrik, source, "Wastes"], others, life);
        assert!(board.offer().is_none(), "{source} at {life} life");
    }
    // Dismember: {1} from the Wastes and 4 life. The search runs again at 1 life.
    let board = board("Dismember", &[krrik, "Blood Celebrant", "Wastes"], 5);
    assert_eq!(board.least_life(), Some(4));
}

#[test]
fn a_choice_of_life_leaves_the_altar_out_of_the_payment() {
    // Phyrexian Arena is {1}{B}{B}: {1} from the Mountain and 4 life for K'rrik. Transmogrant
    // Altar ("{B}, {T}, Sacrifice a creature: Add {C}{C}{C}.") must not be taken for the {1}
    // once the life is chosen.
    let krrik = "K'rrik, Son of Yawgmoth";
    let permanents = [krrik, "Transmogrant Altar", "Mountain"];
    let arena = board("Phyrexian Arena", &permanents, 20);
    assert_eq!(arena.least_life(), Some(4));
    // Murder is {1}{B}{B}: 2 life for the {U/B} of Sunken Ruins, whose {B}{B} pays {1}{B},
    // and 2 life for the other {B}. The {B} chosen to be paid with mana needs mana.
    let murder = board("Murder", &[krrik, "Sunken Ruins", "Transmogrant Altar"], 5);
    assert_eq!(murder.least_life(), Some(4));
    // Sheoldred's Edict is {1}{B}. At 3 life the Altar's own {B} would take the life for {B}.
    let edict = board(
        "Sheoldred's Edict",
        &[krrik, "Sunken Ruins", "Transmogrant Altar"],
        3,
    );
    assert_eq!(edict.least_life(), Some(2));
    // The same as Phyrexian Arena for Exsanguinate ({X}{B}{B}) with X = 1.
    let exsanguinate = board("Exsanguinate", &permanents, 20);
    let x_is_one = |action: &GameAction| match action {
        GameAction::ChooseX { value } => *value == 1,
        _ => true,
    };
    assert_eq!(exsanguinate.least_life_with(x_is_one), Some(4));
}
