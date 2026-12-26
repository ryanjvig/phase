//! CR 118.6 + CR 202.1b + CR 601.2h: a card with no mana cost has an unpayable cost, so neither a
//! permission to cast it from a graveyard nor a granted alternative cost "equal to its mana cost"
//! casts it. A printed {0} (Black Lotus) is payable, and so is an alternative cost of another
//! kind (CR 118.6a).

use crate::support::shared_card_db;
use engine::ai_support::legal_actions;
use engine::game::combat::AttackTarget;
use engine::game::keywords::effective_keyword_instances;
use engine::game::object_reads::Reader;
use engine::game::printed_cards::rehydrate_game_from_card_db;
use engine::game::scenario::{GameRunner, GameScenario, P0, P1};
use engine::game::scenario_db::GameScenarioDbExt;
use engine::types::ability::TargetRef;
use engine::types::actions::GameAction;
use engine::types::counter::CounterType;
use engine::types::game_state::{CastPaymentMode, WaitingFor};
use engine::types::identifiers::ObjectId;
use engine::types::keywords::{FlashbackCost, Keyword, KeywordKind};
use engine::types::mana::{ManaCost, ManaType, ManaUnit};
use engine::types::phase::Phase;
use engine::types::player::PlayerId;
use engine::types::zones::Zone;

const BLOOM: &str = "Lotus Bloom";
const VISION: &str = "Ancestral Vision";
const LOTUS: &str = "Black Lotus";
const DIVINATION: &str = "Divination";
const ASMOR: &str = "Asmoranomardicadaistinaculdacar";

/// P0's precombat main phase with the named real cards added, each player with
/// a five-card library below them, and no mana in the pools.
fn board(cards: &[(PlayerId, &str, Zone)]) -> (GameRunner, Vec<ObjectId>) {
    let db = shared_card_db().expect("the integration card database");
    let mut s = GameScenario::new();
    s.at_phase(Phase::PreCombatMain);
    let ids = cards
        .iter()
        .map(|&(player, name, zone)| s.add_real_card(player, name, zone, db))
        .collect();
    for player in [P0, P1] {
        for _ in 0..5 {
            s.add_real_card(player, "Ornithopter", Zone::Library, db);
        }
    }
    let mut r = s.build();
    r.state_mut().all_creature_types = db.creature_type_vocabulary().to_vec();
    rehydrate_game_from_card_db(r.state_mut(), db);
    (r, ids)
}

fn fund(r: &mut GameRunner, mana: &str) {
    for symbol in mana.chars() {
        let mana = match symbol {
            'W' => ManaType::White,
            'U' => ManaType::Blue,
            'B' => ManaType::Black,
            'R' => ManaType::Red,
            'G' => ManaType::Green,
            _ => ManaType::Colorless,
        };
        let unit = ManaUnit::new(mana, ObjectId(0), false, vec![]);
        r.state_mut().players[0].mana_pool.add(unit);
    }
}

fn pool(r: &GameRunner) -> usize {
    r.state().players[0].mana_pool.total()
}

fn offered(r: &GameRunner, card: ObjectId) -> bool {
    legal_actions(r.state()).iter().any(|action| {
        matches!(
            action,
            GameAction::CastSpell { object_id, .. } | GameAction::CastSpellForFree { object_id, .. }
                if *object_id == card
        )
    })
}

fn cast(r: &mut GameRunner, card: ObjectId) -> Result<(), String> {
    let card_id = r.state().objects[&card].card_id;
    r.act(GameAction::CastSpell {
        object_id: card,
        card_id,
        targets: vec![],
        payment_mode: CastPaymentMode::Auto,
    })
    .map(|_| ())
    .map_err(|error| format!("{error:?}"))
}

/// `card` is in a graveyard, isn't offered, and a cast of it changes nothing.
fn assert_refused(r: &mut GameRunner, card: ObjectId) {
    let object = &r.state().objects[&card];
    let name = object.name.clone();
    assert_eq!(object.zone, Zone::Graveyard, "{name}");
    assert_eq!(object.mana_cost, ManaCost::NoCost, "{name}");
    let before = pool(r);
    assert!(!offered(r, card), "{name} is offered");
    assert!(cast(r, card).is_err(), "{name} is cast");
    assert_eq!(r.state().objects[&card].zone, Zone::Graveyard, "{name}");
    assert_eq!(pool(r), before, "{name}");
    assert!(matches!(r.state().waiting_for, WaitingFor::Priority { .. }));
}

/// The control beside a refused card, cast on a copy of the board.
fn assert_control(r: &GameRunner, card: ObjectId) -> GameRunner {
    let mut copy = GameRunner::from_state(r.state().clone());
    assert_castable(&mut copy, card);
    copy
}

/// `card` is in a graveyard, is offered, and P0 begins to cast it: it is on the stack.
fn assert_castable(r: &mut GameRunner, card: ObjectId) {
    let object = &r.state().objects[&card];
    let name = object.name.clone();
    assert_eq!(object.zone, Zone::Graveyard, "{name}");
    assert!(offered(r, card), "{name} isn't offered");
    cast(r, card).unwrap_or_else(|error| panic!("{name}: {error}"));
    let mut stack = r.state().stack.iter();
    assert!(
        stack.any(|entry| entry.id == card && entry.controller == P0),
        "{name} isn't on the stack"
    );
}

/// Passes priority until the stack is empty, taking each optional effect and
/// answering each target prompt with `target`; any other prompt fails.
fn settle(r: &mut GameRunner, target: Option<TargetRef>) {
    for _ in 0..40 {
        let action = match &r.state().waiting_for {
            WaitingFor::Priority { .. } if r.state().stack.is_empty() => return,
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            WaitingFor::OptionalEffectChoice { .. } => {
                GameAction::DecideOptionalEffect { accept: true }
            }
            WaitingFor::TargetSelection { .. } | WaitingFor::TriggerTargetSelection { .. } => {
                assert!(target.is_some(), "an unexpected target prompt");
                GameAction::ChooseTarget {
                    target: target.clone(),
                }
            }
            other => panic!("unexpected prompt {other:?}"),
        };
        r.act(action).expect("the answer is accepted");
    }
    panic!("the stack didn't empty");
}

/// Careful Study is cast and `cards` are discarded to it.
fn discard_to_careful_study(r: &mut GameRunner, study: ObjectId, cards: &[ObjectId]) {
    fund(r, "U");
    cast(r, study).expect("Careful Study is cast");
    while matches!(r.state().waiting_for, WaitingFor::Priority { .. }) {
        r.act(GameAction::PassPriority).expect("priority passes");
    }
    assert!(matches!(
        r.state().waiting_for,
        WaitingFor::DiscardChoice { player: P0, .. }
    ));
    let cards = cards.to_vec();
    r.act(GameAction::SelectCards { cards })
        .expect("the cards are discarded");
    settle(r, None);
}

/// P0 has `source` on the battlefield, a land in hand, and `refused`,
/// `control` and three Ornithopters in the graveyard: `control` is castable
/// and each `refused` is refused.
fn assert_static(source: &str, refused: &[&str], control: &str) {
    let mut cards = vec![
        (P0, source, Zone::Battlefield),
        (P0, "Forest", Zone::Hand),
        (P0, control, Zone::Graveyard),
    ];
    cards.extend(["Ornithopter"; 3].map(|name| (P0, name, Zone::Graveyard)));
    cards.extend(refused.iter().map(|&name| (P0, name, Zone::Graveyard)));
    let (mut r, ids) = board(&cards);
    fund(&mut r, "WUBRGCC");
    assert_control(&r, ids[2]);
    for &card in &ids[6..] {
        assert_refused(&mut r, card);
    }
}

#[test]
fn yawgmoths_will_does_not_cast_a_card_with_no_mana_cost() {
    let (mut r, ids) = board(&[
        (P0, "Yawgmoth's Will", Zone::Hand),
        (P0, BLOOM, Zone::Graveyard),
        (P0, LOTUS, Zone::Graveyard),
    ]);
    fund(&mut r, "BCCUU");
    cast(&mut r, ids[0]).expect("Yawgmoth's Will is cast");
    settle(&mut r, None);
    let mut control = assert_control(&r, ids[2]);
    settle(&mut control, None);
    assert_eq!(control.state().objects[&ids[2]].zone, Zone::Battlefield);
    assert_refused(&mut r, ids[1]);
}

#[test]
fn lurrus_does_not_cast_a_card_with_no_mana_cost() {
    assert_static("Lurrus of the Dream-Den", &[BLOOM], LOTUS);
}

#[test]
fn kess_does_not_cast_a_card_with_no_mana_cost() {
    assert_static("Kess, Dissident Mage", &[VISION], DIVINATION);
}

/// CR 702.81a: retrace adds a discard to the mana cost and doesn't replace it.
#[test]
fn six_does_not_retrace_a_card_with_no_mana_cost() {
    assert_static("Six", &[BLOOM], LOTUS);
}

/// CR 702.138a: the granted escape cost includes the card's mana cost.
#[test]
fn underworld_breach_does_not_escape_a_card_with_no_mana_cost() {
    assert_static("Underworld Breach", &[BLOOM, VISION], LOTUS);
}

/// CR 702.138a + CR 118.9a: escape casts the card only for the escape cost, here
/// an unpayable one, and World War Hulk's free cast can't replace that cost.
#[test]
fn underworld_breach_opens_no_free_cast_from_the_graveyard() {
    let (mut r, ids) = board(&[
        (P0, "Underworld Breach", Zone::Battlefield),
        (P0, "World War Hulk", Zone::Hand),
        (P0, ASMOR, Zone::Graveyard),
        (P0, "Grizzly Bears", Zone::Hand),
        (P0, "Ornithopter", Zone::Graveyard),
        (P0, "Ornithopter", Zone::Graveyard),
        (P0, "Ornithopter", Zone::Graveyard),
    ]);
    fund(&mut r, "GGCCC");
    cast(&mut r, ids[1]).expect("World War Hulk is cast");
    settle(&mut r, None);
    assert_eq!(pool(&r), 0);
    assert_refused(&mut r, ids[2]);
    cast(&mut r, ids[3]).expect("Grizzly Bears is the free creature spell");
    settle(&mut r, None);
    assert_eq!(r.state().objects[&ids[3]].zone, Zone::Battlefield);
}

/// CR 118.6a + CR 118.9a: a permission or retrace leaves the mana cost in place,
/// so World War Hulk's free cast replaces it.
#[test]
fn world_war_hulk_casts_a_card_with_no_mana_cost_for_free() {
    for permission in ["Lurrus of the Dream-Den", "Six"] {
        let (mut r, ids) = board(&[
            (P0, permission, Zone::Battlefield),
            (P0, "World War Hulk", Zone::Hand),
            (P0, ASMOR, Zone::Graveyard),
            (P0, "Forest", Zone::Hand),
        ]);
        assert_refused(&mut r, ids[2]);
        fund(&mut r, "GGCCC");
        cast(&mut r, ids[1]).expect("World War Hulk is cast");
        settle(&mut r, None);
        assert_eq!(pool(&r), 0);
        assert_castable(&mut r, ids[2]);
        let forest_zone = match permission {
            "Six" => Zone::Graveyard,
            _ => Zone::Hand,
        };
        assert_eq!(r.state().objects[&ids[3]].zone, forest_zone, "{permission}");
        settle(&mut r, None);
        assert_eq!(r.state().objects[&ids[2]].zone, Zone::Battlefield);
    }
}

/// CR 118.6a: As Foretold's {0} or Fires of Invention's free cast may be paid
/// instead, so this cast is legal.
#[test]
fn a_free_alternative_cost_keeps_the_graveyard_cast() {
    for other in ["As Foretold", "Fires of Invention"] {
        let (mut r, ids) = board(&[
            (P0, "Lurrus of the Dream-Den", Zone::Battlefield),
            (P0, other, Zone::Battlefield),
            (P0, BLOOM, Zone::Graveyard),
        ]);
        assert_castable(&mut r, ids[2]);
        settle(&mut r, None);
        assert_eq!(
            r.state().objects[&ids[2]].zone,
            Zone::Battlefield,
            "{other}"
        );
    }
}

/// CR 118.9a: As Foretold's cost can't replace an unpayable escape, flashback or
/// harmonize cost.
#[test]
fn as_foretold_replaces_no_unpayable_alternative_cost() {
    const OTHER: &str = "As Foretold";
    for (granter, card) in [
        ("Underworld Breach", BLOOM),
        ("Lier, Disciple of the Drowned", VISION),
    ] {
        let mut cards = vec![
            (P0, granter, Zone::Battlefield),
            (P0, OTHER, Zone::Battlefield),
            (P0, card, Zone::Graveyard),
        ];
        cards.extend(["Ornithopter"; 3].map(|name| (P0, name, Zone::Graveyard)));
        let (mut r, ids) = board(&cards);
        assert_refused(&mut r, ids[2]);
    }
    granted_by_mage(
        "Snapcaster Mage",
        "UC",
        OTHER,
        VISION,
        KeywordKind::Flashback,
    );
    granted_by_mage(
        "Songcrafter Mage",
        "GUR",
        OTHER,
        VISION,
        KeywordKind::Harmonize,
    );
}

/// CR 202.3a + CR 118.6a: Kentaro lets {X} be paid for a Samurai spell, where X is
/// its mana value: 0 for a card with no mana cost. Only Maskwood Nexus makes this
/// one a Samurai.
#[test]
fn kentaro_keeps_the_graveyard_cast_of_a_samurai() {
    for samurai in [true, false] {
        let other = if samurai {
            "Maskwood Nexus"
        } else {
            "Ornithopter"
        };
        let (mut r, ids) = board(&[
            (P0, "Lurrus of the Dream-Den", Zone::Battlefield),
            (P0, "Kentaro, the Smiling Cat", Zone::Battlefield),
            (P0, other, Zone::Battlefield),
            (P0, ASMOR, Zone::Graveyard),
        ]);
        if samurai {
            assert_castable(&mut r, ids[3]);
            settle(&mut r, None);
            assert_eq!(r.state().objects[&ids[3]].zone, Zone::Battlefield);
        } else {
            assert_refused(&mut r, ids[3]);
        }
    }
}

/// CR 601.2a + CR 112.2: the player who casts another player's card controls the
/// spell, so that player's Maskwood Nexus makes it a Samurai spell. In the graveyard
/// the card is none.
#[test]
fn kentaro_keeps_the_cast_from_an_opponents_graveyard() {
    for samurai in [true, false] {
        let other = if samurai {
            "Maskwood Nexus"
        } else {
            "Ornithopter"
        };
        let (mut r, ids) = board(&[
            (P0, "Kentaro, the Smiling Cat", Zone::Battlefield),
            (P0, "Whispersteel Dagger", Zone::Battlefield),
            (P0, other, Zone::Battlefield),
            (P1, ASMOR, Zone::Graveyard),
            (P1, "Grizzly Bears", Zone::Graveyard),
        ]);
        let [kentaro, dagger, _, asmor, bears] = ids[..] else {
            unreachable!()
        };
        fund(&mut r, "CCC");
        r.activate(dagger, 0).target_object(kentaro).resolve();
        attack(&mut r, kentaro, asmor);
        assert_eq!(r.state().players[1].life, 16, "Kentaro and the Dagger hit");
        let subtypes = &r.state().objects[&asmor].card_types.subtypes;
        assert!(!subtypes.iter().any(|subtype| subtype == "Samurai"));
        fund(&mut r, "CC");
        assert_control(&r, bears);
        if samurai {
            assert_castable(&mut r, asmor);
            settle(&mut r, None);
            let object = &r.state().objects[&asmor];
            assert_eq!((object.zone, object.controller), (Zone::Battlefield, P0));
            assert_eq!(pool(&r), 2, "the cast is free");
        } else {
            assert_refused(&mut r, asmor);
        }
    }
}

/// CR 118.6a: an alternative cost with something to pay, for a cast from the
/// hand, or for another player's cast doesn't make this cast free.
#[test]
fn another_alternative_cost_makes_no_graveyard_cast_free() {
    for (player, other) in [
        (P0, "Fist of Suns"),
        (P0, "Omniscience"),
        (P1, "As Foretold"),
        (P1, "Fires of Invention"),
    ] {
        let (mut r, ids) = board(&[
            (P0, "Lurrus of the Dream-Den", Zone::Battlefield),
            (player, other, Zone::Battlefield),
            (P0, BLOOM, Zone::Graveyard),
        ]);
        assert_refused(&mut r, ids[2]);
    }
}

/// CR 118.6: As Foretold says "Once each turn", so after that use the missing mana
/// cost is unpayable again.
#[test]
fn as_foretold_used_this_turn_changes_nothing() {
    let (mut r, ids) = board(&[
        (P0, "Lurrus of the Dream-Den", Zone::Battlefield),
        (P0, "As Foretold", Zone::Battlefield),
        (P0, BLOOM, Zone::Graveyard),
        (P0, VISION, Zone::Hand),
    ]);
    assert_control(&r, ids[2]);
    cast(&mut r, ids[3]).expect("As Foretold pays for Ancestral Vision");
    settle(&mut r, Some(TargetRef::Player(P0)));
    assert_eq!(r.state().objects[&ids[3]].zone, Zone::Graveyard);
    assert_refused(&mut r, ids[2]);
}

/// CR 118.9a + CR 601.2b: a completed graveyard cast is As Foretold's one use of the
/// turn, a canceled one is not, and a second As Foretold has its own.
#[test]
fn a_graveyard_cast_uses_as_foretold_up() {
    for copies in [1, 2] {
        let mut cards = vec![
            (P0, "Yawgmoth's Will", Zone::Hand),
            (P0, VISION, Zone::Graveyard),
            (P0, BLOOM, Zone::Graveyard),
            (P0, BLOOM, Zone::Graveyard),
            (P0, VISION, Zone::Hand),
        ];
        cards.extend(vec![(P0, "As Foretold", Zone::Battlefield); copies]);
        let (mut r, ids) = board(&cards);
        fund(&mut r, "BCC");
        cast(&mut r, ids[0]).expect("Yawgmoth's Will is cast");
        settle(&mut r, None);

        assert_castable(&mut r, ids[1]);
        r.act(GameAction::CancelCast).expect("the cast is canceled");
        assert!(r.state().stack.is_empty());
        assert_castable(&mut r, ids[1]);
        settle(&mut r, Some(TargetRef::Player(P0)));
        assert_eq!(r.state().objects[&ids[1]].zone, Zone::Exile);
        if copies == 2 {
            assert_castable(&mut r, ids[2]);
            settle(&mut r, None);
            assert_eq!(r.state().objects[&ids[2]].zone, Zone::Battlefield);
        }
        assert_refused(&mut r, ids[3]);
        assert!(
            !offered(&r, ids[4]),
            "the use is spent for the hand as well"
        );
    }
}

/// CR 118.9a: a graveyard cast that pays a printed {0}, or that Memory Plunder makes
/// free, doesn't pay As Foretold's {0}, which still pays for a spell from the hand.
#[test]
fn other_graveyard_casts_keep_as_foretolds_use() {
    for plunder in [false, true] {
        let (owner, card) = if plunder {
            (P1, VISION)
        } else {
            (P0, "Ornithopter")
        };
        let (mut r, ids) = board(&[
            (P0, "Lurrus of the Dream-Den", Zone::Battlefield),
            (P0, "As Foretold", Zone::Battlefield),
            (owner, card, Zone::Graveyard),
            (P0, "Memory Plunder", Zone::Hand),
            (P0, VISION, Zone::Hand),
        ]);
        if plunder {
            fund(&mut r, "UUUU");
            cast(&mut r, ids[3]).expect("Memory Plunder is cast");
            settle(&mut r, Some(TargetRef::Player(P0)));
            assert_eq!(r.state().players[0].hand.len(), 4, "Vision resolved");
        } else {
            assert_castable(&mut r, ids[2]);
            settle(&mut r, None);
            assert_eq!(r.state().objects[&ids[2]].zone, Zone::Battlefield);
        }
        assert_eq!(pool(&r), 0);
        assert!(offered(&r, ids[4]), "As Foretold pays for Vision");
        cast(&mut r, ids[4]).expect("Ancestral Vision is cast");
        settle(&mut r, Some(TargetRef::Player(P1)));
        assert_eq!(r.state().players[1].hand.len(), 3);
    }
}

/// CR 118.9a: of two As Foretolds, the graveyard cast uses the later one, so the one
/// with more time counters still pays for a more expensive spell.
#[test]
fn a_graveyard_cast_keeps_the_older_as_foretold() {
    let (mut r, ids) = board(&[
        (P0, "Lurrus of the Dream-Den", Zone::Battlefield),
        (P0, "As Foretold", Zone::Battlefield),
        (P0, "As Foretold", Zone::Battlefield),
        (P0, VISION, Zone::Hand),
        (P0, ASMOR, Zone::Graveyard),
        (P0, "Grizzly Bears", Zone::Hand),
    ]);
    let older = r.state_mut().objects.get_mut(&ids[1]).expect("As Foretold");
    older
        .counters_mut(Reader::Outside)
        .insert(CounterType::Time, 2);
    assert_castable(&mut r, ids[4]);
    settle(&mut r, None);
    assert_eq!(r.state().objects[&ids[4]].zone, Zone::Battlefield);
    assert_eq!(pool(&r), 0);
    cast(&mut r, ids[5]).expect("Grizzly Bears is cast");
    assert!(matches!(
        r.state().waiting_for,
        WaitingFor::OptionalCostChoice { player: P0, .. }
    ));
    r.act(GameAction::DecideOptionalCost { index: 0 })
        .expect("the older As Foretold pays");
    settle(&mut r, None);
    assert_eq!(r.state().objects[&ids[5]].zone, Zone::Battlefield);
    assert!(!offered(&r, ids[3]), "both uses are spent");
}

/// CR 118.6a + CR 601.2b: the emblem of Chandra, Pride of Avishkar casts one spell each
/// turn for free, from the graveyard or from the hand. As Foretold, which can pay for
/// less, is used before it.
#[test]
fn a_graveyard_cast_uses_chandras_emblem_up() {
    for foretold in [false, true] {
        let mut cards = vec![
            (P0, "Chandra, Pride of Avishkar", Zone::Battlefield),
            (P0, "Yawgmoth's Will", Zone::Hand),
            (P0, "Grizzly Bears", Zone::Hand),
            (P0, BLOOM, Zone::Graveyard),
            (P0, VISION, Zone::Graveyard),
        ];
        if foretold {
            cards.push((P0, VISION, Zone::Graveyard));
            cards.push((P0, "As Foretold", Zone::Battlefield));
        }
        let (mut r, ids) = board(&cards);
        let chandra = r.state_mut().objects.get_mut(&ids[0]).expect("Chandra");
        chandra.set_loyalty(Some(7));
        chandra
            .counters_mut(Reader::Outside)
            .insert(CounterType::Loyalty, 7);
        r.activate(ids[0], 3).resolve();
        settle(&mut r, None);
        assert_eq!(r.state().command_zone.len(), 1, "the emblem");
        fund(&mut r, "BCC");
        cast(&mut r, ids[1]).expect("Yawgmoth's Will is cast");
        settle(&mut r, None);
        assert_eq!(pool(&r), 0);

        for (&vision, target) in ids[4..]
            .iter()
            .zip([P0, P1])
            .take(1 + usize::from(foretold))
        {
            assert!(offered(&r, ids[2]), "the emblem pays for Grizzly Bears");
            assert_castable(&mut r, vision);
            settle(&mut r, Some(TargetRef::Player(target)));
            assert_eq!(r.state().objects[&vision].zone, Zone::Exile);
        }
        assert_refused(&mut r, ids[3]);
        assert!(
            !offered(&r, ids[2]),
            "the use is spent for the hand as well"
        );
    }
}

/// CR 118.9a: only one alternative cost is applied to a spell, so a creature spell that
/// is free through World War Hulk or Kentaro leaves As Foretold's use of the turn for
/// the next one.
#[test]
fn another_free_cast_keeps_as_foretolds_use() {
    for (other, other_zone) in [
        ("World War Hulk", Zone::Hand),
        ("Kentaro, the Smiling Cat", Zone::Battlefield),
    ] {
        let (mut r, ids) = board(&[
            (P0, "Yawgmoth's Will", Zone::Hand),
            (P0, "Maskwood Nexus", Zone::Battlefield),
            (P0, other, other_zone),
            (P0, "As Foretold", Zone::Battlefield),
            (P0, ASMOR, Zone::Graveyard),
            (P0, BLOOM, Zone::Graveyard),
            (P0, BLOOM, Zone::Graveyard),
        ]);
        fund(&mut r, "BCC");
        cast(&mut r, ids[0]).expect("Yawgmoth's Will is cast");
        settle(&mut r, None);
        if other_zone == Zone::Hand {
            fund(&mut r, "GGCCC");
            cast(&mut r, ids[2]).expect("World War Hulk is cast");
            settle(&mut r, None);
        }
        for card in [ids[4], ids[5]] {
            assert_castable(&mut r, card);
            settle(&mut r, None);
            assert_eq!(r.state().objects[&card].zone, Zone::Battlefield, "{other}");
        }
        assert_refused(&mut r, ids[6]);
    }
}

/// CR 702.34a: the granted flashback cost is the card's mana cost.
#[test]
fn lier_does_not_flash_back_a_card_with_no_mana_cost() {
    assert_static("Lier, Disciple of the Drowned", &[VISION], DIVINATION);
}

/// `mage`, cast for `mana` beside `other`, gives its keyword to `card` in the
/// graveyard.
fn granted_by_mage(mage: &str, mana: &str, other: &str, card: &str, keyword: KeywordKind) {
    let (mut r, ids) = board(&[
        (P0, card, Zone::Graveyard),
        (P0, mage, Zone::Hand),
        (P0, other, Zone::Battlefield),
    ]);
    fund(&mut r, mana);
    cast(&mut r, ids[1]).expect("the Mage is cast");
    settle(&mut r, Some(TargetRef::Object(ids[0])));
    assert_eq!(
        effective_keyword_instances(r.state(), ids[0], keyword).len(),
        1,
        "{mage} grants its keyword to {card}"
    );
    fund(&mut r, "UCC");
    if card == VISION {
        assert_refused(&mut r, ids[0]);
    } else {
        assert_castable(&mut r, ids[0]);
    }
}

#[test]
fn snapcaster_mage_does_not_flash_back_a_card_with_no_mana_cost() {
    for card in [DIVINATION, VISION] {
        granted_by_mage(
            "Snapcaster Mage",
            "UC",
            "Forest",
            card,
            KeywordKind::Flashback,
        );
    }
}

/// CR 702.180a: the granted harmonize cost is the card's mana cost.
#[test]
fn songcrafter_mage_does_not_harmonize_a_card_with_no_mana_cost() {
    for card in [DIVINATION, VISION] {
        granted_by_mage(
            "Songcrafter Mage",
            "GUR",
            "Forest",
            card,
            KeywordKind::Harmonize,
        );
    }
}

/// CR 702.187b: the granted mayhem cost is the card's mana cost, for a card
/// discarded this turn.
#[test]
fn green_goblin_does_not_mayhem_a_card_with_no_mana_cost() {
    let (mut r, ids) = board(&[
        (P0, "Green Goblin", Zone::Battlefield),
        (P0, "Careful Study", Zone::Hand),
        (P0, BLOOM, Zone::Hand),
        (P0, LOTUS, Zone::Hand),
    ]);
    discard_to_careful_study(&mut r, ids[1], &ids[2..]);
    fund(&mut r, "CC");
    assert_control(&r, ids[3]);
    assert_refused(&mut r, ids[2]);
}

/// CR 701.17c: Ark of Hunger's permission applies to the card in the graveyard.
#[test]
fn ark_of_hunger_does_not_cast_a_milled_card_with_no_mana_cost() {
    for card in [LOTUS, BLOOM] {
        let (mut r, ids) = board(&[
            (P0, "Ark of Hunger", Zone::Battlefield),
            (P0, card, Zone::Library),
        ]);
        assert_eq!(r.state().players[0].library.front(), Some(&ids[1]));
        fund(&mut r, "UCC");
        r.activate(ids[0], 0).resolve();
        assert!(!r.state().objects[&ids[1]].casting_permissions.is_empty());
        if card == BLOOM {
            assert_refused(&mut r, ids[1]);
        } else {
            assert_castable(&mut r, ids[1]);
        }
    }
}

/// `attacker` attacks alone and its trigger targets `card`, paying every
/// optional cost; the turn goes on to the postcombat main phase.
fn attack(r: &mut GameRunner, attacker: ObjectId, card: ObjectId) {
    r.advance_to_combat();
    r.declare_attackers(&[(attacker, AttackTarget::Player(P1))])
        .expect("the attack is declared");
    for _ in 0..40 {
        let state = r.state();
        let action = match &state.waiting_for {
            WaitingFor::Priority { .. } if state.phase == Phase::PostCombatMain => return,
            WaitingFor::Priority { .. } => GameAction::PassPriority,
            WaitingFor::OptionalEffectChoice { .. } => {
                GameAction::DecideOptionalEffect { accept: true }
            }
            WaitingFor::PayCost { choices, .. } => GameAction::SelectCards {
                cards: choices.clone(),
            },
            WaitingFor::TriggerTargetSelection { .. } => GameAction::ChooseTarget {
                target: Some(TargetRef::Object(card)),
            },
            other => panic!("unexpected prompt {other:?}"),
        };
        r.act(action).expect("the answer is accepted");
    }
    panic!("the postcombat main phase didn't begin");
}

/// CR 702.133a: jump-start adds a discard to the mana cost and doesn't replace
/// it.
#[test]
fn filigree_racer_does_not_jump_start_a_card_with_no_mana_cost() {
    for card in [DIVINATION, VISION] {
        let (mut r, ids) = board(&[
            (P0, "Filigree Racer", Zone::Battlefield),
            (P0, "Memnite", Zone::Battlefield),
            (P0, "Forest", Zone::Hand),
            (P0, card, Zone::Graveyard),
            (P0, "Lathnu Hellion", Zone::Hand),
        ]);
        fund(&mut r, "RCC");
        cast(&mut r, ids[4]).expect("Lathnu Hellion is cast");
        settle(&mut r, None);
        assert_eq!(r.state().players[0].energy, 2);
        for creature_ids in [vec![], vec![ids[1]]] {
            r.act(GameAction::CrewVehicle {
                vehicle_id: ids[0],
                creature_ids,
            })
            .expect("Memnite crews the Racer");
        }
        settle(&mut r, None);
        attack(&mut r, ids[0], ids[3]);
        assert_eq!(r.state().players[0].energy, 0);
        assert_eq!(
            effective_keyword_instances(r.state(), ids[3], KeywordKind::JumpStart).len(),
            1,
            "{card} has jump-start"
        );
        fund(&mut r, "UCC");
        if card == VISION {
            assert_refused(&mut r, ids[3]);
        } else {
            assert_castable(&mut r, ids[3]);
        }
    }
}

/// CR 113.2c + CR 118.9a: of two flashback instances, only the one with a
/// payable cost casts the card, whichever was granted last.
#[test]
fn the_fugitive_doctors_flashback_stays_payable_beside_liers() {
    let lier_grant = Keyword::Flashback(FlashbackCost::Mana(ManaCost::SelfManaCost));
    for lier_zone in [Zone::Battlefield, Zone::Hand] {
        let (mut r, ids) = board(&[
            (P0, "The Fugitive Doctor", Zone::Battlefield),
            (P0, "Lier, Disciple of the Drowned", lier_zone),
            (P0, VISION, Zone::Graveyard),
            (P0, "Thraben Inspector", Zone::Hand),
        ]);
        let [doctor, lier, vision, inspector] = ids[..] else {
            unreachable!()
        };
        fund(&mut r, "W");
        cast(&mut r, inspector).expect("Thraben Inspector is cast");
        settle(&mut r, None);
        attack(&mut r, doctor, vision);
        if lier_zone == Zone::Hand {
            fund(&mut r, "UUCCC");
            cast(&mut r, lier).expect("Lier is cast");
            settle(&mut r, None);
        }
        let instances = effective_keyword_instances(r.state(), vision, KeywordKind::Flashback);
        assert_eq!(instances.len(), 2, "{instances:?}");
        let lier_last = instances[1] == lier_grant;
        assert_eq!(lier_last, lier_zone == Zone::Hand, "{instances:?}");

        assert_eq!(pool(&r), 0);
        assert!(!offered(&r, vision), "nothing pays {{2}}{{R}}{{G}}");
        let mut unfunded = GameRunner::from_state(r.state().clone());
        cast(&mut unfunded, vision).expect("the Doctor's flashback is announced");
        let target = Some(TargetRef::Player(P0));
        let paid = unfunded.act(GameAction::ChooseTarget { target });
        assert!(paid.is_err(), "the cast is free");
        fund(&mut r, "RGCC");
        let hand = r.state().players[0].hand.len();
        assert_castable(&mut r, vision);
        settle(&mut r, Some(TargetRef::Player(P0)));
        assert_eq!(pool(&r), 0, "{{2}}{{R}}{{G}} is paid");
        assert_eq!(r.state().players[0].hand.len(), hand + 3);
        assert_eq!(r.state().objects[&vision].zone, Zone::Exile);
    }
}

/// CR 113.2c + CR 118.9a: of two escape instances, only the one with a payable
/// cost casts the card, whichever was granted last.
#[test]
fn the_grim_captains_locker_escape_stays_payable_beside_underworld_breachs() {
    let escapes =
        |r: &GameRunner, card| effective_keyword_instances(r.state(), card, KeywordKind::Escape);
    for breach_zone in [Zone::Battlefield, Zone::Hand] {
        let mut cards = vec![
            (P0, "The Grim Captain's Locker", Zone::Battlefield),
            (P0, "Underworld Breach", breach_zone),
            (P0, ASMOR, Zone::Graveyard),
        ];
        cards.extend(["Ornithopter"; 5].map(|name| (P0, name, Zone::Graveyard)));
        let (mut r, ids) = board(&cards);
        assert_refused(&mut r, ids[2]);
        let first_grant;
        if breach_zone == Zone::Battlefield {
            first_grant = escapes(&r, ids[2]);
            r.activate(ids[0], 1).resolve();
        } else {
            r.activate(ids[0], 1).resolve();
            first_grant = escapes(&r, ids[2]);
            fund(&mut r, "RC");
            cast(&mut r, ids[1]).expect("Underworld Breach is cast");
            settle(&mut r, None);
        }
        let both = escapes(&r, ids[2]);
        assert_eq!((first_grant.len(), both.len()), (1, 2), "{both:?}");
        assert_eq!(first_grant[0], both[0], "the second grant is the later one");
        assert!(!offered(&r, ids[2]), "nothing pays {{3}}{{B}}");
        fund(&mut r, "BCCC");
        assert_castable(&mut r, ids[2]);
        let WaitingFor::PayCost { choices, count, .. } = r.state().waiting_for.clone() else {
            panic!("the escape cost exiles cards: {:?}", r.state().waiting_for);
        };
        assert_eq!(count, 4, "the Locker's escape exiles four cards");
        let cards: Vec<_> = choices.into_iter().take(count).collect();
        r.act(GameAction::SelectCards {
            cards: cards.clone(),
        })
        .expect("four cards are exiled");
        settle(&mut r, None);
        assert_eq!(pool(&r), 0, "{{3}}{{B}} is paid");
        assert_eq!(r.state().objects[&ids[2]].zone, Zone::Battlefield);
        for card in &ids[3..] {
            let exiled = r.state().objects[card].zone == Zone::Exile;
            assert_eq!(exiled, cards.contains(card));
        }
    }
}

/// CR 118.6a + CR 608.2g: "without paying its mana cost" may be paid instead, and the
/// card is cast while Memory Plunder resolves.
#[test]
fn memory_plunder_casts_a_card_with_no_mana_cost() {
    let (mut r, ids) = board(&[
        (P1, VISION, Zone::Graveyard),
        (P0, "Memory Plunder", Zone::Hand),
    ]);
    let [vision, plunder] = ids[..] else {
        unreachable!()
    };
    let pass_until_a_prompt = |r: &mut GameRunner| {
        for _ in 0..2 {
            if matches!(r.state().waiting_for, WaitingFor::Priority { .. }) {
                r.act(GameAction::PassPriority).expect("priority passes");
            }
        }
    };
    fund(&mut r, "UUUU");
    cast(&mut r, plunder).expect("Memory Plunder is cast");
    if matches!(r.state().waiting_for, WaitingFor::TargetSelection { .. }) {
        let target = Some(TargetRef::Object(vision));
        r.act(GameAction::ChooseTarget { target })
            .expect("Vision is the target");
    }
    assert_eq!(pool(&r), 0);
    pass_until_a_prompt(&mut r);
    assert!(
        matches!(
            r.state().waiting_for,
            WaitingFor::OptionalEffectChoice { player: P0, .. }
        ),
        "{:?}",
        r.state().waiting_for
    );
    assert_eq!(r.state().objects[&vision].zone, Zone::Graveyard);
    let mut declined = GameRunner::from_state(r.state().clone());
    declined
        .act(GameAction::DecideOptionalEffect { accept: false })
        .expect("the cast is declined");
    settle(&mut declined, None);
    assert_eq!(declined.state().objects[&vision].zone, Zone::Graveyard);
    assert!(declined.state().players[0].hand.is_empty());

    r.act(GameAction::DecideOptionalEffect { accept: true })
        .expect("the cast is accepted");
    assert!(
        matches!(
            r.state().waiting_for,
            WaitingFor::TargetSelection { player: P0, .. }
        ),
        "{:?}",
        r.state().waiting_for
    );
    let target = Some(TargetRef::Player(P0));
    r.act(GameAction::ChooseTarget { target })
        .expect("Vision's target");
    let top = r.state().stack.back().expect("Vision is on the stack");
    assert_eq!((top.id, top.controller), (vision, P0));
    assert_eq!(r.state().objects[&vision].zone, Zone::Stack);
    assert!(r.state().players[0].hand.is_empty(), "nothing is drawn yet");
    settle(&mut r, None);
    assert_eq!(r.state().players[0].hand.len(), 3);
    assert_eq!(r.state().objects[&vision].zone, Zone::Graveyard);
}
